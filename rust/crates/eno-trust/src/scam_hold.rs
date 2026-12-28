//! `src/lib/scam-hold.ts`; unit `area:admin-enforcement#1`, note `area-admin-enforcement-1.md`.
//!
//! The two ways out of a scam hold, both an admin's. The hold is derived from the ledger, and the nightly sync puts back whatever it derives,
//! so both write the ledger first and then derive the state again at once:
//!
//! - A release: the charge stands with its full weight, only the hold ends. Not before 14 days, not while a report is open, only for a
//!   verified identity that no other held or suspended account shares, and with a written plan.
//! - An overturn: the reports the admin chose were wrong, and their charges are taken back. Any other charge keeps the hold.
//!
//! ⛔ Neither publishes the listing a charge's report was about: it is taken out of the hold's list before anything comes back.
//!
//! ⛔ Nothing here asks who is calling, and what writes belongs inside [`Db::run_to_end`].
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;

use eno_base::{
    enforcement_machine::{EnforcementState, enforcement_reason::SCAM_HOLD, is_flag_reason},
    trust_math::{SCAM_RELEASE_PREFIX, ScamCharge, ScamStage, scam_release_eligible_at_ms},
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, Tx, cuid, sqlx};
use js_compat::{
    date,
    text::{self, utf16_len, utf16_truncate},
};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    compliance_audit::{ActorType, AuditInput, SubjectType, append_audit},
    dispute,
    enforcement::{
        LiftTo, Notice, SyncOpts, forget_pulled_listings, get_enforcement, lift_action,
        sync_enforcement,
    },
    kyc_identity::{has_verified_identity, sanctioned_profiles_sharing_identity},
    kyc_person_gate::KycConfig,
    trust::{ChargeTarget, Why, compute_trust_v2, recompute_trust, record_charge_reversals},
};

/// In UTF-16 units, as `length` counts.
pub const SCAM_RELEASE_PLAN_MIN: usize = 30;
/// What the record keeps of a plan.
pub const SCAM_RELEASE_PLAN_MAX: usize = 2000;

/// A severe charge that stands, as the console lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScamChargeView {
    pub report_id: Option<String>,
    #[serde(serialize_with = "stage_word")]
    pub stage: ScamStage,
    pub confirmed_at: String,
    /// These three only while the report is there: it goes with its listing.
    pub listing_id: Option<String>,
    pub reason: Option<String>,
    pub report_status: Option<String>,
}

fn stage_word<S: Serializer>(stage: &ScamStage, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(stage.as_str())
}

/// Written as the route answers it: `{ "error": code, … }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "error",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ScamHoldRefusal {
    PlanRequired {
        min: usize,
    },
    /// A NUL in the part of the plan that is kept: Postgres refuses it.
    InvalidInput,
    NotActive,
    NoScamHold,
    ReleaseTooSoon {
        eligible_at: String,
    },
    OpenReports {
        count: i64,
        report_ids: Vec<String>,
    },
    IdentityUnverified,
    IdentityLinked {
        linked_profile_ids: Vec<Uuid>,
    },
    LegacyCharge,
    ChooseReports {
        charges: Vec<ScamChargeView>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScamHoldOutcome {
    /// Where the account is now. ⚠️ Not always better: another charge or an admin's own decision may still hold it.
    pub state: EnforcementState,
    /// How many charges this call released or overturned. 0: it only finished what an earlier one began.
    pub charges: usize,
    /// Of an overturn: the holding charges it left. Above 0 the account stays held.
    pub remaining: Option<usize>,
    /// Listings that came back and now wait for the seller's identity.
    pub parked: u64,
}

/// Why it was refused, or what came of it.
pub type Ruling = Result<ScamHoldOutcome, ScamHoldRefusal>;

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Action {
    id: String,
    profile_id: Uuid,
    reason: String,
    appealed_at: Option<DbTime>,
    appeal_outcome: Option<String>,
}

/// An action in force, and none of the silent flags.
async fn active_ladder_action(db: &Db, id: &str) -> Result<Option<Action>, DbError> {
    // Postgres refuses the character, so no action has such an id.
    if id.contains('\0') {
        return Ok(None);
    }
    let action: Option<Action> = sqlx::query_as(
        r#"SELECT id, "profileId", reason, "appealedAt", "appealOutcome" FROM "EnforcementAction" WHERE id = $1 AND status = 'active'"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(action.filter(|action| !is_flag_reason(&action.reason)))
}

/// Held or released, by the derivation that holds the account.
async fn standing_charges(db: &Db, profile: Uuid) -> Result<Vec<ScamCharge>, Error> {
    let trust = compute_trust_v2(db, profile).await?;
    Ok(trust.map_or_else(Vec::new, |trust| trust.inputs.scam_charges))
}

fn report_of(charge: &ScamCharge) -> Option<&str> {
    charge.report_id.as_deref().filter(|id| !id.is_empty())
}

fn held<'a>(charges: &[&'a ScamCharge]) -> Vec<&'a ScamCharge> {
    let held = charges.iter().filter(|c| c.stage == ScamStage::Held);
    held.copied().collect()
}

fn iso(millis: i64) -> String {
    date::to_iso_string(millis as f64).unwrap_or_default()
}

async fn charge_views(db: &Db, charges: &[&ScamCharge]) -> Result<Vec<ScamChargeView>, DbError> {
    let ids: Vec<&str> = charges.iter().filter_map(|c| report_of(c)).collect();
    let rows: Vec<(String, Option<String>, String, String)> = if ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            r#"SELECT "id", "listingId", "reason", "status" FROM "Report" WHERE "id" = ANY($1) ORDER BY "id""#,
        )
        .bind(ids)
        .fetch_all(db)
        .await?
    };
    let mut reports: HashMap<_, _> = rows
        .into_iter()
        .map(|(id, listing, reason, status)| (id, (listing, reason, status)))
        .collect();
    let view = |charge: &&ScamCharge| {
        let report = report_of(charge).and_then(|id| reports.remove(id));
        let (listing_id, reason, report_status) = match report {
            Some((listing, reason, status)) => (listing, Some(reason), Some(status)),
            None => (None, None, None),
        };
        ScamChargeView {
            report_id: charge.report_id.clone(),
            stage: charge.stage,
            confirmed_at: iso(charge.confirmed_at_ms),
            listing_id,
            reason,
            report_status,
        }
    };
    Ok(charges.iter().map(view).collect())
}

/// The listings these charges are about leave the lists of what comes back.
async fn keep_down(db: &Db, charges: &[&ScamCharge]) -> Result<(), Error> {
    let ids: Vec<&str> = charges.iter().filter_map(|c| report_of(c)).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let listings: Vec<Option<String>> = sqlx::query_scalar(
        r#"SELECT "listingId" FROM "Report" WHERE "id" = ANY($1) ORDER BY "id""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    let listings: Vec<Option<&str>> = listings.iter().map(Option::as_deref).collect();
    forget_pulled_listings(db, &listings).await?;
    Ok(())
}

/// The severe charges that stand against the account behind an action in force: what an overturn can choose from. `None`: the action is not
/// in force, or is a silent flag.
pub async fn scam_charges_for_action(
    db: &Db,
    action_id: &str,
) -> Result<Option<Vec<ScamChargeView>>, Error> {
    let Some(action) = active_ladder_action(db, action_id).await? else {
        return Ok(None);
    };
    let standing = standing_charges(db, action.profile_id).await?;
    let standing: Vec<&ScamCharge> = standing.iter().collect();
    Ok(Some(charge_views(db, &standing).await?))
}

/// Whether the ledger holds this account now. While it does, a plain lift would be undone by the next sync, after the seller was told that
/// everything is back.
pub async fn profile_has_scam_hold(db: &Db, profile: Uuid) -> Result<bool, Error> {
    let trust = compute_trust_v2(db, profile).await?;
    Ok(trust.is_some_and(|trust| trust.inputs.tier.has_scam_hold))
}

/// The open reports against the account, its storefront or a listing of it: how many, and the twenty oldest.
async fn open_reports(db: &Db, profile: Uuid) -> Result<(i64, Vec<String>), DbError> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        r#"SELECT r."id", count(*) OVER () FROM "Report" r
           WHERE r."status" = 'open' AND (r."targetProfileId" = $1
             OR r."targetSellerId" IN (SELECT s."id" FROM "Seller" s WHERE s."ownerId" = $1)
             OR EXISTS (SELECT 1 FROM "Listing" l JOIN "Seller" s ON s."id" = l."sellerId" WHERE l."id" = r."listingId" AND s."ownerId" = $1))
           ORDER BY r."createdAt", r."id" LIMIT 20"#,
    )
    .bind(profile)
    .fetch_all(db)
    .await?;
    let count = rows.first().map_or(0, |row| row.1);
    Ok((count, rows.into_iter().map(|row| row.0).collect()))
}

/// Derives trust and state anew and answers the state that came of it, which is read and not assumed: the sync tells nobody that it failed.
/// `parked` is overwritten when listings are parked here.
async fn rederive(
    cx: &Cx,
    profile: Uuid,
    uncapped: bool,
    notice: Option<Notice>,
    parked: &mut u64,
) -> Result<EnforcementState, Error> {
    if let Some(done) = recompute_trust(&cx.db, profile, uncapped).await? {
        let opts = SyncOpts {
            persisted_score: Some(done.score),
            trigger_report_id: None,
            notice,
        };
        let synced = sync_enforcement(cx, profile, &done.breakdown, opts).await;
        if synced.parked > 0 {
            *parked = synced.parked;
        }
    }
    Ok(get_enforcement(&cx.db, profile).await?.0)
}

/// Ends the row of the hold as overturned. What fails is left to [`rederive`], which ends a row that nothing holds.
async fn end_overturned_row(cx: &Cx, action: &str, parked: &mut u64) {
    match lift_action(cx, action, LiftTo::Overturned).await {
        Ok(done) if done.parked > 0 => *parked = done.parked,
        Ok(_) => {}
        Err(error) => tracing::error!(%error, op = "scamHold.endRow", action),
    }
}

async fn record(
    tx: &mut Tx<'_>,
    admin: &str,
    action: &str,
    profile: Uuid,
    detail: &Value,
) -> Result<(), DbError> {
    let row = AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some(admin),
        actor_ip: None,
        action,
        subject_type: SubjectType::Profile,
        subject_id: &profile.to_string(),
        detail,
        legal_basis: None,
    };
    append_audit(tx, row).await
}

async fn record_alone(
    db: &Db,
    admin: &str,
    action: &'static str,
    profile: Uuid,
    detail: Value,
) -> Result<(), DbError> {
    let admin = admin.to_owned();
    db.transaction(move |tx| {
        Box::pin(async move { record(tx, &admin, action, profile, &detail).await })
    })
    .await
}

/// Releases a hold. `action_id`: any action in force of the held account. An admin's suspension above the hold stays, and so does an appeal
/// against it: only the hold itself is released.
pub async fn release_scam_hold(
    cx: &Cx,
    action_id: &str,
    admin: &str,
    plan: &str,
    now: DbTime,
) -> Result<Ruling, Error> {
    let db = &cx.db;
    let plan = text::trim(plan);
    if utf16_len(plan) < SCAM_RELEASE_PLAN_MIN {
        let min = SCAM_RELEASE_PLAN_MIN;
        return Ok(Err(ScamHoldRefusal::PlanRequired { min }));
    }
    let Some(action) = active_ladder_action(db, action_id).await? else {
        return Ok(Err(ScamHoldRefusal::NotActive));
    };
    let profile = action.profile_id;
    let standing = standing_charges(db, profile).await?;
    let standing: Vec<&ScamCharge> = standing.iter().collect();
    let held = held(&standing);
    let mut parked = 0;

    let confirmed: Vec<i64> = held.iter().map(|c| c.confirmed_at_ms).collect();
    let Some(eligible_at) = scam_release_eligible_at_ms(&confirmed) else {
        // The markers of an earlier release are saved before its sync, and a sync can fail. This call then finishes it.
        if action.reason != SCAM_HOLD {
            return Ok(Err(ScamHoldRefusal::NoScamHold));
        }
        keep_down(db, &standing).await?;
        let keys: Vec<&str> = standing.iter().map(|c| c.key.as_str()).collect();
        let detail = json!({ "actionId": action.id, "releasedCharges": keys });
        let what = "enforcement.scam_release_rederived";
        record_alone(db, admin, what, profile, detail).await?;
        let released = standing.iter().any(|c| c.stage == ScamStage::Released);
        let notice = released.then_some(Notice::ScamReleased);
        let state = rederive(cx, profile, false, notice, &mut parked).await?;
        return Ok(Ok(ScamHoldOutcome {
            state,
            charges: 0,
            remaining: None,
            parked,
        }));
    };

    // Other victims get time to come forward, and one who did is heard first.
    if now.millis() < eligible_at {
        let eligible_at = iso(eligible_at);
        return Ok(Err(ScamHoldRefusal::ReleaseTooSoon { eligible_at }));
    }
    let (count, report_ids) = open_reports(db, profile).await?;
    if count > 0 {
        return Ok(Err(ScamHoldRefusal::OpenReports { count, report_ids }));
    }
    // The edition decides only where somebody lives, which nobody asks here.
    let config = KycConfig::new(eno_base::edition::Edition::Marketplace, &cx.config);
    if !has_verified_identity(db, &config, profile).await? {
        return Ok(Err(ScamHoldRefusal::IdentityUnverified));
    }
    let linked_profile_ids = sanctioned_profiles_sharing_identity(db, profile).await?;
    if !linked_profile_ids.is_empty() {
        return Ok(Err(ScamHoldRefusal::IdentityLinked { linked_profile_ids }));
    }

    // Only here is the plan written, and only this much of it.
    let plan = utf16_truncate(plan, SCAM_RELEASE_PLAN_MAX);
    if plan.contains('\0') {
        return Ok(Err(ScamHoldRefusal::InvalidInput));
    }

    // ⛔ Before any marker: a failure here leaves nothing released and nothing restored.
    keep_down(db, &held).await?;

    let release = Release {
        action,
        admin: admin.to_owned(),
        plan,
        held: held.into_iter().cloned().collect(),
        now,
    };
    let charges = db
        .transaction(move |tx| Box::pin(async move { release.write(tx).await }))
        .await?;
    let notice = Some(Notice::ScamReleased);
    let state = rederive(cx, profile, false, notice, &mut parked).await?;
    Ok(Ok(ScamHoldOutcome {
        state,
        charges,
        remaining: None,
        parked,
    }))
}

struct Release {
    action: Action,
    admin: String,
    plan: String,
    held: Vec<ScamCharge>,
    now: DbTime,
}

impl Release {
    /// The markers, the answer to an appeal and the record are saved together: no release without who allowed it and why.
    async fn write(self, tx: &mut Tx<'_>) -> Result<usize, DbError> {
        let profile = self.action.profile_id;
        let reason = |charge: &ScamCharge| format!("{SCAM_RELEASE_PREFIX}{}", charge.key);
        let reasons: Vec<String> = self.held.iter().map(reason).collect();
        let known: Vec<(String, DbTime)> = sqlx::query_as(
            r#"SELECT "reason", "createdAt" FROM "TrustEvent"
               WHERE "subjectProfileId" = $1 AND "type" = 'manual_adjust' AND "reason" = ANY($2) ORDER BY "id""#,
        )
        .bind(profile)
        .bind(&reasons)
        .fetch_all(&mut **tx)
        .await?;
        // A second click adds no marker: each is a line in what the seller can export about themselves.
        let mut fresh = 0;
        for (charge, reason) in self.held.iter().zip(&reasons) {
            if known
                .iter()
                .any(|(known, at)| known == reason && at.millis() >= charge.confirmed_at_ms)
            {
                continue;
            }
            // Zero points: a release is no pardon.
            sqlx::query(
                r#"INSERT INTO "TrustEvent" ("id", "subjectProfileId", "type", "delta", "reason", "reportId", "createdAt")
                   VALUES ($1, $2, 'manual_adjust', 0, $3, $4, $5)"#,
            )
            .bind(cuid())
            .bind(profile)
            .bind(reason)
            .bind(&charge.report_id)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            fresh += 1;
        }
        // The release answers the appeal against the hold. ⛔ Not one against an admin's suspension above it, which has had no ruling.
        let unanswered = self
            .action
            .appeal_outcome
            .as_deref()
            .is_none_or(str::is_empty);
        if self.action.reason == SCAM_HOLD && self.action.appealed_at.is_some() && unanswered {
            sqlx::query(
                r#"UPDATE "EnforcementAction" SET "appealOutcome" = 'released', "appealResolvedAt" = $2 WHERE id = $1 AND "appealOutcome" IS NULL"#,
            )
            .bind(&self.action.id)
            .bind(self.now)
            .execute(&mut **tx)
            .await?;
        }
        let charge = |c: &ScamCharge| json!({ "key": c.key, "reportId": c.report_id, "confirmedAt": iso(c.confirmed_at_ms) });
        let charges: Vec<Value> = self.held.iter().map(charge).collect();
        let detail = json!({ "actionId": self.action.id, "plan": self.plan, "charges": charges });
        let what = "enforcement.scam_released";
        record(tx, &self.admin, what, profile, &detail).await?;
        Ok(fresh)
    }
}

/// Which of the standing charges an overturn takes back. `None`: the admin must choose. ⛔ A report that is named and does not stand here
/// refuses the whole call: a part of a selection is never applied.
fn chosen<'a>(standing: &[&'a ScamCharge], named: &[String]) -> Option<Vec<&'a ScamCharge>> {
    let mut wanted: Vec<&str> = Vec::new();
    for id in named.iter().map(|id| text::trim(id)) {
        if !id.is_empty() && !wanted.contains(&id) {
            wanted.push(id);
        }
    }
    if wanted.is_empty() && standing.len() != 1 {
        return None;
    }
    let with_report = standing.iter().filter(|c| match report_of(c) {
        Some(report) => wanted.is_empty() || wanted.contains(&report),
        None => false,
    });
    let found: Vec<&ScamCharge> = with_report.copied().collect();
    (wanted.is_empty() || found.len() == wanted.len()).then_some(found)
}

/// Overturns confirmed scam reports that were wrong: those of `report_ids`, or without any the only charge that stands. A released charge
/// can be overturned too, for it still weighs.
///
/// The ledger comes first, then the action, then the state: whatever fails after the ledger, the next sync ends in the right state. An
/// admin's own action above the hold stays for the admin to lift.
pub async fn overturn_scam_hold(
    cx: &Cx,
    action_id: &str,
    admin: &str,
    report_ids: &[String],
) -> Result<Ruling, Error> {
    let db = &cx.db;
    let Some(action) = active_ladder_action(db, action_id).await? else {
        return Ok(Err(ScamHoldRefusal::NotActive));
    };
    let profile = action.profile_id;
    let is_hold = action.reason == SCAM_HOLD;
    let what = "enforcement.scam_overturned";
    let mut parked = 0;

    let standing = standing_charges(db, profile).await?;
    let standing: Vec<&ScamCharge> = standing.iter().collect();
    if standing.is_empty() {
        // The row is stale, so ending it is all there is to do.
        if !is_hold {
            return Ok(Err(ScamHoldRefusal::NoScamHold));
        }
        end_overturned_row(cx, &action.id, &mut parked).await;
        let detail =
            json!({ "actionId": action.id, "reportIds": [], "remainingHeld": 0, "staleRow": true });
        record_alone(db, admin, what, profile, detail).await?;
        let state = rederive(cx, profile, true, None, &mut parked).await?;
        return Ok(Ok(ScamHoldOutcome {
            state,
            charges: 0,
            remaining: Some(0),
            parked,
        }));
    }
    // An old charge without a report can be released only: what takes a charge back names its report.
    if standing.iter().all(|c| report_of(c).is_none()) {
        return Ok(Err(ScamHoldRefusal::LegacyCharge));
    }
    let Some(chosen) = chosen(&standing, report_ids) else {
        let charges = charge_views(db, &standing).await?;
        return Ok(Err(ScamHoldRefusal::ChooseReports { charges }));
    };
    let reports: Vec<String> = chosen.iter().filter_map(|c| c.report_id.clone()).collect();
    let held = held(&standing);
    let stays = |c: &&&ScamCharge| report_of(c).is_none_or(|id| !reports.iter().any(|r| r == id));
    let remaining = held.iter().filter(stays).count();

    keep_down(db, &chosen).await?;

    let detail = json!({ "actionId": action.id, "reportIds": reports, "remainingHeld": remaining });
    let (who, ids) = (admin.to_owned(), reports.clone());
    // Together: a report that is overturned without its marker would charge again once the report is gone.
    db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::query(
                r#"UPDATE "Report" SET "status" = 'overturned', "resolvedBy" = $2, "resolvedAt" = $3
                   WHERE "id" = ANY($1) AND "status" IN ('confirmed', 'open')"#,
            )
            .bind(&ids)
            .bind(&who)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            record(tx, &who, what, profile, &detail).await?;
            let target = |id| ChargeTarget {
                id,
                target_profile_id: Some(profile),
                target_seller_id: None,
            };
            let targets: Vec<ChargeTarget> = ids.into_iter().map(target).collect();
            record_charge_reversals(tx, &targets, Why::Overturned).await?;
            Ok::<_, DbError>(())
        })
    })
    .await?;

    // Only when this call took back all that held it. A row that is stale because of a release is ended below, as the release meant it.
    if is_hold && !held.is_empty() && remaining == 0 {
        end_overturned_row(cx, &action.id, &mut parked).await;
    }
    // Without the daily cap: getting back what a wrong decision took is not earning.
    let state = rederive(cx, profile, true, None, &mut parked).await?;
    if let Err(error) = tell_reporters(cx, &reports).await {
        tracing::error!(%error, op = "scamHold.notifyReporters");
    }
    Ok(Ok(ScamHoldOutcome {
        state,
        charges: reports.len(),
        remaining: Some(remaining),
        parked,
    }))
}

/// They were told that their report was upheld, and its page now says that nothing was found.
async fn tell_reporters(cx: &Cx, reports: &[String]) -> Result<(), DbError> {
    let rows: Vec<(String, Uuid)> = sqlx::query_as(
        r#"SELECT "id", "reporterProfileId" FROM "Report" WHERE "id" = ANY($1) AND "reporterProfileId" IS NOT NULL ORDER BY "id""#,
    )
    .bind(reports)
    .fetch_all(&cx.db)
    .await?;
    for (report, reporter) in rows {
        let notice = dispute::Notice::DecidedDismissedReporter;
        dispute::notify(cx, reporter, &report, notice).await;
    }
    Ok(())
}
