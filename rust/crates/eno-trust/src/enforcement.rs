//! `src/lib/enforcement.ts`; unit `shared:lib#14`, note `shared-lib-14.md`.
//!
//! The enforcement ladder with its rows: what [`eno_base::enforcement_machine`] decides is written here. A hold takes the shop's live
//! listings down and keeps the list of them in the action; what ends the hold puts exactly those back, as far as the identity check, the
//! licence check and the photo check let them.
//!
//! The rows of [`FLAG_REASONS`] are silent notes for an admin: every query about the ladder leaves them out.
//!
//! ⛔ Nothing here asks who is calling. The caller hands in an account it has authenticated, or is an admin's route. What writes belongs
//! inside [`Db::run_to_end`].

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::LazyLock,
    time::Duration,
};

use eno_base::{
    edition::EditionConfig,
    enforcement_machine::{
        ActiveAction, Current, EnforcementDecision, EnforcementState, FLAG_REASONS, FlagReason,
        GRACE_REUSE_DAYS, HumanFloor, Inputs, InsuranceContext, apply_insurance, blocks_messaging,
        blocks_posting, derive_state, enforcement_reason, hold_for_grace, is_flag_reason,
        is_human_protected, is_insured, is_probation, normalize_state, plan_system_move, probation,
        strongest_floor,
    },
    teachers_constants::TEACHERS_CATEGORY_SLUG,
    trust_math::DAY_MS,
};
use eno_bridge::Purge;
#[cfg(not(test))]
use eno_core::catalogue_seller::is_verified_catalogue_seller;
use eno_core::{
    catalogue_seller::DeskScope,
    cx::{Cx, Error},
    edition_scope::EditionScope,
};
use eno_db::{Db, DbError, DbErrorKind, DbTime, Tx, TxOptions, cuid};
use js_compat::json;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder};
#[cfg(test)]
use tests::stand_in::{
    is_verified_catalogue_seller, licence_blocked_ids, partition_by_identity_gate, photo_pass_soon,
    send_push_to_profile, settle_holds,
};
use uuid::Uuid;

use crate::{
    ai_guard::PhotoCheckLane as Lane,
    licence_check::LicenceError,
    licence_stamp::push_licence_cleared,
    push::{PushDelivery, PushInput, PushText},
    trust::TrustBreakdown,
};
#[cfg(not(test))]
use crate::{
    compliance_seller_publish_gate::{partition_by_identity_gate, settle_holds},
    licence_check::licence_blocked_ids,
    listing_photo_hooks::photo_pass_soon,
    push::send_push_to_profile,
};

/// A person's action that a system escalation set aside: not in force, not ended either. The system comes back down to it, and no further.
const SUPERSEDED: &str = "superseded";
const SYSTEM: &str = "system";
const DRAIN_BATCH: usize = 500;
/// So that an odd state cannot hold the locks for ever.
const DRAIN_PASSES: usize = 1000;
const CLOSE_LIMIT: Duration = Duration::from_secs(30);
const NOTIFY_LIMIT: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub enum EnfError {
    /// The account moved between the decision and the write. Nothing was changed; the same call may work now.
    Conflict(Uuid),
    /// Listings were left after [`DRAIN_PASSES`] passes. Nothing was changed.
    NotDrained(Uuid),
    /// The list of pulled listings was another one at every try.
    KeptChanging(&'static str),
    Failed(Error),
}

impl fmt::Display for EnfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(id) => {
                write!(f, "enforcement state changed concurrently for profile {id}")
            }
            Self::NotDrained(id) => write!(
                f,
                "applyEnforcement: listing drain did not complete for profile {id}"
            ),
            Self::KeptChanging(what) => f.write_str(what),
            Self::Failed(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for EnfError {}

impl From<Error> for EnfError {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for EnfError {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<sqlx::Error> for EnfError {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<EnfError> for Error {
    fn from(error: EnfError) -> Self {
        match error {
            EnfError::Failed(error) => error,
            other => Self::Other(other.to_string()),
        }
    }
}

/// What a seller is told, the keys of `NOTICE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    Warned,
    Grace,
    Throttled,
    Held,
    Suspended,
    ScamHold,
    ScamReleased,
    BanEvasionReview,
    GoodStanding,
    AppealUpheld,
    AppealUpheldScam,
    AppealUpheldManual,
}

impl Notice {
    fn of(decision: &EnforcementDecision) -> Self {
        match (decision.reason.as_str(), decision.state) {
            (enforcement_reason::INSURANCE_GRACE, _) => Self::Grace,
            (enforcement_reason::BAN_EVASION_REVIEW, _) => Self::BanEvasionReview,
            (enforcement_reason::SCAM_HOLD, _) => Self::ScamHold,
            (_, EnforcementState::GoodStanding) => Self::GoodStanding,
            (_, EnforcementState::Warned) => Self::Warned,
            (_, EnforcementState::Throttled) => Self::Throttled,
            (_, EnforcementState::Held) => Self::Held,
            (_, EnforcementState::Suspended) => Self::Suspended,
        }
    }
}

#[derive(Deserialize)]
struct InBoth {
    en: String,
    vi: String,
}

#[derive(Deserialize)]
struct Words {
    title: InBoth,
    body: InBoth,
    url: Option<String>,
}

static WORDS: LazyLock<HashMap<Notice, Words>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/enforcement-notices.json"))
        .inspect_err(|error| tracing::error!(%error, "enforcement-notices.json"))
        .unwrap_or_default()
});

/// The bell and a push, after the answer. Whether they work changes nothing for the caller.
fn notify(cx: &Cx, profile: Uuid, notice: Notice) {
    let ctx = cx.clone();
    cx.db
        .spawn_tracked("enforcement.notify", NOTIFY_LIMIT, async move {
            if let Err(error) = tell(&ctx, profile, notice).await {
                tracing::error!(%profile, %error, "[enforcement] notify failed");
            }
        });
}

async fn tell(cx: &Cx, profile: Uuid, notice: Notice) -> Result<(), DbError> {
    let Some(words) = WORDS.get(&notice) else {
        return Ok(());
    };
    let locale: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT locale FROM "Profile" WHERE id = $1"#)
            .bind(profile)
            .fetch_optional(&cx.db)
            .await?;
    // `pickLocale`
    let vi = locale.flatten().as_deref() == Some("vi");
    let pick = |text: &InBoth| if vi { &text.vi } else { &text.en }.clone();
    let (title, body) = (pick(&words.title), pick(&words.body));
    let url = words.url.as_deref().unwrap_or("/dashboard");
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", url, read, "createdAt")
           VALUES ($1, $2, 'system', $3, $4, 'eno.vn', $5, false, $6)"#,
    )
    .bind(cuid())
    .bind(profile)
    .bind(&title)
    .bind(&body)
    .bind(url)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;
    let push = PushInput {
        title: PushText::Plain(title),
        body: Some(PushText::Plain(body)),
        url: Some(url.to_owned()),
        tag: Some("eno-enforcement".to_owned()),
        badge: None,
        silent: None,
        ring: None,
    };
    send_push_to_profile(cx, profile, push, &PushDelivery::default()).await?;
    Ok(())
}

/// The texts of a JSON list; anything else is none.
fn parse_pulled(raw: Option<&str>) -> Vec<String> {
    let Some(Ok(Value::Array(items))) = raw.filter(|raw| !raw.is_empty()).map(json::parse) else {
        return Vec::new();
    };
    let text = |item| match item {
        Value::String(text) => Some(text),
        _ => None,
    };
    items.into_iter().filter_map(text).collect()
}

/// None for an empty list, as the column has it.
fn write_pulled(ids: &[String]) -> Result<Option<String>, Error> {
    let filled = (!ids.is_empty()).then(|| serde_json::to_string(ids));
    Ok(filled.transpose()?)
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn other(error: impl fmt::Display) -> Error {
    Error::Other(error.to_string())
}

/// What becomes of the listings an action pulled. ⛔ Ending an action is no identity check and no licence check: where the owner may not
/// publish, a listing waits for the identity (`held`), and one that waits for its licence is in neither list and stays down.
#[derive(Clone, Default)]
struct Restore {
    ids: Vec<String>,
    desk: Vec<String>,
    allowed: Vec<String>,
    held: Vec<String>,
}

/// Before the transaction: these reads do not belong under a lock.
async fn plan_restore(cx: &Cx, ids: Vec<String>) -> Result<Restore, Error> {
    if ids.is_empty() {
        return Ok(Restore::default());
    }
    let config = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let scope = EditionScope::new(cx.db.clone(), &config.map_err(Error::Other)?);
    let desk = scope.desk_seller_ids().await.map_err(other)?;
    let blocked = licence_blocked_ids(&cx.db, &scope, &ids, Some(&desk)).await;
    let blocked = blocked.map_err(|error| match error {
        LicenceError::Db(error) => Error::Db(error),
        LicenceError::Scope(error) => other(error),
        LicenceError::DeskUnresolved => other("the desk is unresolved"),
    })?;
    let free = ids.iter().filter(|id| !blocked.contains(*id));
    let free: Vec<String> = free.cloned().collect();
    let (allowed, held) = partition_by_identity_gate(cx, &free, DbTime::now()).await?;
    Ok(Restore {
        ids,
        desk,
        allowed,
        held,
    })
}

/// Only what the seller still keeps active and nobody has published since. ⛔ The licence and the photo mark are asked once more here: a
/// listing may have been held for either after [`plan_restore`] read it.
fn push_may_return(query: &mut QueryBuilder<Postgres>, ids: &[String], desk: &[String]) {
    query.push(" WHERE id = ANY(").push_bind(ids.to_vec());
    query.push(
        r#") AND status = 'active' AND NOT verified AND "verificationNotes" IS DISTINCT FROM 'photo:held' AND ("#,
    );
    push_licence_cleared(query, "", desk);
    query.push(")");
}

/// Answers the listings that now wait for the identity. ⛔ Those this wrote, not `plan.held`: one that waited before is not this restore's.
async fn write_restore(tx: &mut Tx<'_>, plan: &Restore) -> Result<Vec<String>, DbError> {
    let now = DbTime::now();
    if !plan.allowed.is_empty() {
        let mut publish = QueryBuilder::new(
            r#"UPDATE "Listing" SET verified = true, "identityHold" = false, "verificationNotes" = NULL, "updatedAt" = "#,
        );
        publish.push_bind(now);
        push_may_return(&mut publish, &plan.allowed, &plan.desk);
        publish.build().execute(&mut **tx).await?;
    }
    if plan.held.is_empty() {
        return Ok(Vec::new());
    }
    let mut park =
        QueryBuilder::new(r#"UPDATE "Listing" SET "identityHold" = true, "updatedAt" = "#);
    park.push_bind(now);
    push_may_return(&mut park, &plan.held, &plan.desk);
    park.push(r#" AND NOT "identityHold" RETURNING id"#);
    Ok(park.build_query_scalar().fetch_all(&mut **tx).await?)
}

/// After the commit. Whoever was verified in between is let go here. Answers how many still wait.
async fn still_parked(cx: &Cx, parked: &[String]) -> u64 {
    if parked.is_empty() {
        return 0;
    }
    let released = settle_holds(cx, parked, None).await;
    parked.len().saturating_sub(released) as u64
}

/// The shop's page and up to 500 of its listings, which show the state of the account.
async fn add_seller_surfaces(cx: &Cx, profile: Uuid, pages: &mut Purge) {
    let shops = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "Seller" WHERE "ownerId" = $1 ORDER BY id"#,
    );
    let live = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "Listing" WHERE "sellerId" = ANY($1) AND status = 'active' AND verified ORDER BY id LIMIT 500"#,
    );
    let read = async {
        let shops = shops.bind(profile).fetch_all(&cx.db).await?;
        if shops.is_empty() {
            return Ok((shops, Vec::new()));
        }
        let live = live.bind(&shops).fetch_all(&cx.db).await?;
        Ok::<_, sqlx::Error>((shops, live))
    };
    match read.await {
        Ok((shops, live)) => {
            shops.iter().for_each(|id| pages.seller(id));
            live.iter().for_each(|id| pages.listing(id));
        }
        Err(error) => {
            let error = DbError::from(error);
            tracing::error!(%profile, %error, "[enforcement] revalidate surfaces failed");
        }
    }
}

/// How an action ends.
#[derive(Clone, Copy)]
struct Ending {
    status: &'static str,
    lifted_at: Option<DbTime>,
    /// An open appeal is won with it.
    wins_appeal: bool,
    /// No older state that a person set may come back.
    ends_floors: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Ended {
    id: String,
    profile_id: Uuid,
    state: String,
    pulled_listing_ids: Option<String>,
}

/// Ends an active action in one transaction: the account in good standing, the row closed, its listings back. A failure leaves the action
/// active, so the same call can be repeated. Answers how many listings still wait for an identity; None when the action is not active.
///
/// The account's row first, as [`apply_enforcement`] locks it first.
async fn close_action(cx: &Cx, action: &Ended, how: Ending) -> Result<Option<u64>, EnfError> {
    let mut pulled = action.pulled_listing_ids.clone();
    for _ in 0..5 {
        let plan = plan_restore(cx, parse_pulled(pulled.as_deref())).await?;
        let (id, profile, list, write) =
            (action.id.clone(), action.profile_id, pulled, plan.clone());
        let closed: Result<Vec<String>, EnfError> = cx
            .db
            .transaction_with(TxOptions::limit(CLOSE_LIMIT), move |tx| {
                Box::pin(async move {
                    sqlx::query(
                        r#"UPDATE "Profile" SET "enforcementState" = 'good_standing', "enforcementUntil" = NULL, "updatedAt" = $2 WHERE id = $1"#,
                    )
                    .bind(profile)
                    .bind(DbTime::now())
                    .execute(&mut **tx)
                    .await?;
                    // The list too: a moderator who took a listing down in between has taken it out of the list.
                    let closed = sqlx::query(
                        r#"UPDATE "EnforcementAction" SET status = $3, "liftedAt" = coalesce($4, "liftedAt"),
                                  "appealOutcome" = CASE WHEN $5 THEN 'overturned' ELSE "appealOutcome" END,
                                  "appealResolvedAt" = CASE WHEN $5 THEN $4 ELSE "appealResolvedAt" END
                           WHERE id = $1 AND status = 'active' AND "pulledListingIds" IS NOT DISTINCT FROM $2"#,
                    )
                    .bind(&id)
                    .bind(&list)
                    .bind(how.status)
                    .bind(how.lifted_at)
                    .bind(how.wins_appeal)
                    .execute(&mut **tx)
                    .await?;
                    if closed.rows_affected() == 0 {
                        return Err(EnfError::Conflict(profile));
                    }
                    if how.ends_floors {
                        end_floors(tx, profile).await?;
                    }
                    Ok(write_restore(tx, &write).await?)
                })
            })
            .await;
        match closed {
            Ok(parked) => {
                let held = still_parked(cx, &parked).await;
                finish_close(cx, action, plan).await;
                return Ok(Some(held));
            }
            Err(EnfError::Conflict(_)) => {}
            Err(error) => return Err(error),
        }
        let now: Option<(String, Option<String>)> = sqlx::query_as(
            r#"SELECT status, "pulledListingIds" FROM "EnforcementAction" WHERE id = $1"#,
        )
        .bind(&action.id)
        .fetch_optional(&cx.db)
        .await?;
        match now {
            Some((status, list)) if status == "active" => pulled = list,
            _ => return Ok(None),
        }
    }
    Err(EnfError::KeptChanging(
        "closeAction: the restore list kept changing",
    ))
}

/// ⛔ It never fails: the action is closed, and its caller must hear so.
async fn finish_close(cx: &Cx, action: &Ended, plan: Restore) {
    let mut pages = Purge::default();
    plan.ids.iter().for_each(|id| pages.listing(id));
    photo_pass_soon(cx, plan.allowed, Lane::Sweep);
    if action.state == EnforcementState::Suspended.as_str() {
        clear_banned(cx, action.profile_id).await;
    }
    add_seller_surfaces(cx, action.profile_id, &mut pages).await;
    cx.bridge.refresh(&cx.db, pages).await;
}

async fn end_floors(tx: &mut Tx<'_>, profile: Uuid) -> Result<(), DbError> {
    sqlx::query(
        r#"UPDATE "EnforcementAction" SET status = 'lifted' WHERE "profileId" = $1 AND status = 'superseded'"#,
    )
    .bind(profile)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Takes listings out of the list of every action in force, so that no end of a hold publishes them again: for one that a moderator took
/// down while a hold had it, above all the one a confirmed report is about. Answers how many places in the lists went.
///
/// # Errors
/// The database's, and when the lists were rewritten at every try. ⛔ A caller that restores next must then stop.
pub async fn forget_pulled_listings(db: &Db, ids: &[Option<&str>]) -> Result<u64, EnfError> {
    let ids: HashSet<&str> = ids.iter().filter_map(|id| filled(*id)).collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let quoted: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
    let mut forgotten = 0;
    for _ in 0..3 {
        // It may find a row too many: the list itself decides below.
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT id, "pulledListingIds" FROM "EnforcementAction"
               WHERE status = 'active' AND EXISTS (SELECT 1 FROM unnest($1::text[]) AS q(id) WHERE position(q.id IN "pulledListingIds") > 0)
               ORDER BY id"#,
        )
        .bind(&quoted)
        .fetch_all(db)
        .await?;
        let mut raced = false;
        for (action, list) in rows {
            let mut kept = parse_pulled(Some(&list));
            let before = kept.len();
            kept.retain(|id| !ids.contains(id.as_str()));
            if kept.len() == before {
                continue;
            }
            let written = sqlx::query(
                r#"UPDATE "EnforcementAction" SET "pulledListingIds" = $3 WHERE id = $1 AND status = 'active' AND "pulledListingIds" = $2"#,
            )
            .bind(&action)
            .bind(&list)
            .bind(write_pulled(&kept)?)
            .execute(db.one_write())
            .await?;
            if written.rows_affected() > 0 {
                forgotten += (before - kept.len()) as u64;
            } else {
                raced = true;
            }
        }
        if !raced {
            return Ok(forgotten);
        }
    }
    Err(EnfError::KeptChanging(
        "forgetPulledListings: the hold kept changing under the rewrite",
    ))
}

/// The state of an account and until when. One that is not there is in good standing.
///
/// # Errors
/// The database's.
pub async fn get_enforcement(
    db: &Db,
    profile: Uuid,
) -> Result<(EnforcementState, Option<DbTime>), DbError> {
    let row: Option<(Option<String>, Option<DbTime>)> = sqlx::query_as(
        r#"SELECT "enforcementState", "enforcementUntil" FROM public.trust_basis_of($1)"#,
    )
    .bind(profile)
    .fetch_optional(db)
    .await?;
    let (state, until) = row.unwrap_or_default();
    Ok((normalize_state(state.as_deref()), until))
}

#[derive(Clone, Debug, Default)]
pub struct ApplyCtx<'a> {
    /// `system`, or the admin.
    pub decided_by: &'a str,
    pub trigger_report_id: Option<&'a str>,
    pub admin_note: Option<&'a str>,
    /// What a caller that read before has seen: the state and the newest action in force. If either has moved, nothing is done.
    pub expect: Option<(EnforcementState, Option<String>)>,
    /// A person's action that was set aside comes back into force.
    pub reinstates_floor: bool,
    /// Instead of the state's own notice, for a move below `held` whose reason the state does not tell.
    pub notice: Option<Notice>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub changed: bool,
    /// Listings that came back and now wait for the seller's identity (`onHeld`).
    pub parked: u64,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Active {
    id: String,
    pulled_listing_ids: Option<String>,
    decided_by: String,
    reason: String,
}

/// Everything the transaction of [`apply_enforcement`] writes, decided before it.
struct Move {
    profile: Uuid,
    current: EnforcementState,
    next: EnforcementDecision,
    until: Option<DbTime>,
    active: Vec<String>,
    lift: Vec<String>,
    supersede: Vec<String>,
    retire_floors: bool,
    /// What the replaced actions had pulled.
    pulled: Vec<String>,
    restore: Restore,
    decided_by: String,
    admin_note: Option<String>,
    trigger_report_id: Option<String>,
}

impl Move {
    fn pulls(&self) -> bool {
        self.next.state >= EnforcementState::Held
    }

    /// The listings this touched, and those that now wait for the identity.
    async fn write(mut self, tx: &mut Tx<'_>) -> Result<(Vec<String>, Vec<String>), EnfError> {
        // ⛔ The account's row is the lock: of two moves at once the second sees here that its decision is old.
        let locked: Option<Option<String>> = sqlx::query_scalar(
            r#"SELECT "enforcementState" FROM "Profile" WHERE id = $1 FOR UPDATE"#,
        )
        .bind(self.profile)
        .fetch_optional(&mut **tx)
        .await?;
        let active: HashSet<String> = sqlx::query_scalar(
            r#"SELECT id FROM "EnforcementAction" WHERE "profileId" = $1 AND status = 'active' AND reason <> ALL($2)"#,
        )
        .bind(self.profile)
        .bind(FLAG_REASONS)
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .collect();
        let same =
            active.len() == self.active.len() && self.active.iter().all(|id| active.contains(id));
        if normalize_state(locked.flatten().as_deref()) != self.current || !same {
            return Err(EnfError::Conflict(self.profile));
        }

        let now = DbTime::now();
        for (status, ids) in [("lifted", &self.lift), (SUPERSEDED, &self.supersede)] {
            if ids.is_empty() {
                continue;
            }
            sqlx::query(
                r#"UPDATE "EnforcementAction" SET status = $2, "liftedAt" = $3 WHERE id = ANY($1)"#,
            )
            .bind(ids)
            .bind(status)
            .bind(now)
            .execute(&mut **tx)
            .await?;
        }
        if self.retire_floors {
            end_floors(tx, self.profile).await?;
        }

        let (mut touched, mut parked) = (Vec::new(), Vec::new());
        let mut carried = std::mem::take(&mut self.pulled);
        if self.pulls() {
            touched = self.pull(tx).await?;
            if !touched.is_empty() {
                carried.extend_from_slice(&touched);
                let mut seen = HashSet::new();
                carried.retain(|id| seen.insert(id.clone()));
            }
        } else {
            parked = write_restore(tx, &self.restore).await?;
            touched.append(&mut self.restore.ids);
            carried.clear();
        }
        if self.next.state != EnforcementState::GoodStanding {
            self.record(tx, &carried).await?;
        }
        let written = sqlx::query(
            r#"UPDATE "Profile" SET "enforcementState" = $2, "enforcementUntil" = $3, "updatedAt" = $4 WHERE id = $1"#,
        )
        .bind(self.profile)
        .bind(self.next.state.as_str())
        .bind(self.until)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        if written.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound.into());
        }
        Ok((touched, parked))
    }

    /// Takes every live listing of the shop down. One that waits for the identity goes too: its owner's verification would publish it while
    /// the hold is in force.
    ///
    /// ⛔ No cursor: every batch leaves the question's answer, so the next one starts at the front again.
    async fn pull(&self, tx: &mut Tx<'_>) -> Result<Vec<String>, EnfError> {
        let shops: Vec<String> =
            sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE "ownerId" = $1"#)
                .bind(self.profile)
                .fetch_all(&mut **tx)
                .await?;
        let mut pulled = Vec::new();
        if shops.is_empty() {
            return Ok(pulled);
        }
        for _ in 0..DRAIN_PASSES {
            let live: Vec<String> = sqlx::query_scalar(
                r#"SELECT id FROM "Listing" WHERE "sellerId" = ANY($1) AND status = 'active' AND (verified OR "identityHold")
                   ORDER BY id LIMIT $2"#,
            )
            .bind(&shops)
            .bind(DRAIN_BATCH as i64)
            .fetch_all(&mut **tx)
            .await?;
            if !live.is_empty() {
                sqlx::query(
                    r#"UPDATE "Listing" SET verified = false, "identityHold" = false, "updatedAt" = $2 WHERE id = ANY($1)"#,
                )
                .bind(&live)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await?;
            }
            let last = live.len() < DRAIN_BATCH;
            pulled.extend(live);
            if last {
                return Ok(pulled);
            }
        }
        // ⛔ Never "done" while some are still public: the account stays as it was.
        Err(EnfError::NotDrained(self.profile))
    }

    async fn record(&self, tx: &mut Tx<'_>, pulled: &[String]) -> Result<(), EnfError> {
        sqlx::query(
            r#"INSERT INTO "EnforcementAction" (id, "profileId", state, reason, "adminNote", "triggerReportId", "decidedBy", status,
                                                "expiresAt", "pulledListingIds", "createdAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, 'active', $8, $9, $10)"#,
        )
        .bind(cuid())
        .bind(self.profile)
        .bind(self.next.state.as_str())
        .bind(&self.next.reason)
        .bind(&self.admin_note)
        .bind(&self.trigger_report_id)
        .bind(&self.decided_by)
        .bind(self.until)
        .bind(write_pulled(pulled)?)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

/// Puts an account into a state, with everything that follows from it. `changed` is false when it is in that state already, when there is no
/// such account, and when the system decided on something that has moved since.
///
/// # Errors
/// Nothing was changed. ⛔ Not the same as `changed: false`: an admin who suspends somebody must hear that it did not happen.
pub async fn apply_enforcement(
    cx: &Cx,
    profile: Uuid,
    next: &EnforcementDecision,
    ctx: ApplyCtx<'_>,
) -> Result<Applied, EnfError> {
    let by_system = ctx.decided_by == SYSTEM || ctx.expect.is_some();
    let state = next.state.as_str();
    match apply(cx, profile, next, ctx).await {
        Err(EnfError::Conflict(_)) if by_system => {
            tracing::warn!(%profile, state, "[enforcement] transition skipped — state moved under a system decision");
            Ok(Applied::default())
        }
        Err(error) => {
            tracing::error!(%profile, state, %error, "[enforcement] apply failed");
            Err(error)
        }
        done => done,
    }
}

async fn apply(
    cx: &Cx,
    profile: Uuid,
    next: &EnforcementDecision,
    ctx: ApplyCtx<'_>,
) -> Result<Applied, EnfError> {
    let stored: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "enforcementState" FROM "Profile" WHERE id = $1"#)
            .bind(profile)
            .fetch_optional(&cx.db)
            .await?;
    let Some(stored) = stored else {
        return Ok(Applied::default());
    };
    let current = normalize_state(stored.as_deref());
    if current == next.state {
        return Ok(Applied::default());
    }
    let active: Vec<Active> = sqlx::query_as(
        r#"SELECT id, "pulledListingIds", "decidedBy", reason FROM "EnforcementAction"
           WHERE "profileId" = $1 AND status = 'active' AND reason <> ALL($2) ORDER BY "createdAt" DESC, id DESC"#,
    )
    .bind(profile)
    .bind(FLAG_REASONS)
    .fetch_all(&cx.db)
    .await?;
    if let Some((state, id)) = &ctx.expect
        && (*state != current || id.as_deref() != active.first().map(|a| a.id.as_str()))
    {
        return Ok(Applied::default());
    }

    // The system goes above a person's action without ending it. Everything else ends what it replaces.
    let sets_aside = ctx.decided_by == SYSTEM && !ctx.reinstates_floor && next.state > current;
    let (supersede, lift) = active.iter().partition::<Vec<_>, _>(|a| {
        sets_aside && is_human_protected(&a.decided_by, Some(&a.reason))
    });
    let ids = |rows: Vec<&Active>| rows.into_iter().map(|a| a.id.clone()).collect();
    let pulled = active
        .iter()
        .flat_map(|a| parse_pulled(a.pulled_listing_ids.as_deref()));
    let pulled: Vec<String> = pulled.collect();
    // `0` is no moment in TypeScript either. One that does not exist must not become "for ever".
    let until = next
        .expires_at
        .filter(|at| *at != 0)
        .map(|at| DbTime::from_millis(at).ok_or_else(|| other(format!("{at} is no moment"))));
    let pulls = next.state >= EnforcementState::Held;
    let to_restore = if pulls { Vec::new() } else { pulled.clone() };
    let planned = Move {
        profile,
        current,
        next: next.clone(),
        until: until.transpose()?,
        active: active.iter().map(|a| a.id.clone()).collect(),
        lift: ids(lift),
        supersede: ids(supersede),
        // Who decides now has decided on the older ones as well.
        retire_floors: ctx.decided_by != SYSTEM || ctx.reinstates_floor,
        pulled,
        restore: plan_restore(cx, to_restore).await?,
        decided_by: ctx.decided_by.to_owned(),
        admin_note: ctx.admin_note.map(str::to_owned),
        trigger_report_id: ctx.trigger_report_id.map(str::to_owned),
    };
    let (touched, parked) = cx
        .db
        .transaction(move |tx| Box::pin(planned.write(tx)))
        .await?;

    let mut pages = Purge::default();
    touched.iter().for_each(|id| pages.listing(id));
    if !touched.is_empty() {
        // Both show cards and names of the shop for hours.
        pages.path("/");
        pages.category(TEACHERS_CATEGORY_SLUG);
    }
    if !pulls {
        photo_pass_soon(cx, touched, Lane::Sweep);
    }
    let parked = still_parked(cx, &parked).await;
    if parked > 0 {
        tracing::warn!(%profile, held = parked, "[enforcement] downgrade restore parked by identity gate");
    }
    if next.state == EnforcementState::Suspended {
        record_banned(cx, profile, &next.reason).await;
    } else if current == EnforcementState::Suspended {
        clear_banned(cx, profile).await;
    }
    add_seller_surfaces(cx, profile, &mut pages).await;
    cx.bridge.refresh(&cx.db, pages).await;
    // ⛔ "Your listings are visible again" is true only of a move that brings them back.
    let instead = ctx.notice.filter(|_| !pulls);
    notify(cx, profile, instead.unwrap_or_else(|| Notice::of(next)));
    Ok(Applied {
        changed: true,
        parked,
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SyncOpts<'a> {
    /// The stored score, after the daily cap. None: the breakdown's own.
    pub persisted_score: Option<i32>,
    pub trigger_report_id: Option<&'a str>,
    pub notice: Option<Notice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Synced {
    /// False: it failed, and the log says why. For a caller who has somebody to tell.
    pub ok: bool,
    /// As in [`Applied`].
    pub parked: u64,
}

/// Brings an account to the state its trust asks for. It never fails its caller.
pub async fn sync_enforcement(
    cx: &Cx,
    profile: Uuid,
    b: &TrustBreakdown,
    opts: SyncOpts<'_>,
) -> Synced {
    match sync(cx, profile, b, opts).await {
        Ok(parked) => Synced { ok: true, parked },
        Err(error) => {
            tracing::error!(%profile, %error, "[enforcement] sync failed");
            Synced {
                ok: false,
                parked: 0,
            }
        }
    }
}

type FloorRow = (String, String, String, Option<String>, Option<DbTime>);

async fn sync(
    cx: &Cx,
    profile: Uuid,
    b: &TrustBreakdown,
    opts: SyncOpts<'_>,
) -> Result<u64, EnfError> {
    let account: Option<(Option<String>, Option<DbTime>)> = sqlx::query_as(
        r#"SELECT "enforcementState", "goodStandingSince" FROM "Profile" WHERE id = $1"#,
    )
    .bind(profile)
    .fetch_optional(&cx.db)
    .await?;
    let Some((state, good_since)) = account else {
        return Ok(0);
    };
    let current = normalize_state(state.as_deref());
    let active: Option<(String, String, String, Option<DbTime>)> = sqlx::query_as(
        r#"SELECT id, "decidedBy", reason, "expiresAt" FROM "EnforcementAction"
           WHERE "profileId" = $1 AND status = 'active' AND reason <> ALL($2) ORDER BY "createdAt" DESC, id DESC LIMIT 1"#,
    )
    .bind(profile)
    .bind(FLAG_REASONS)
    .fetch_optional(&cx.db)
    .await?;
    let floors: Vec<FloorRow> = sqlx::query_as(
        r#"SELECT state, reason, "decidedBy", "adminNote", "expiresAt" FROM "EnforcementAction"
           WHERE "profileId" = $1 AND status = 'superseded' AND reason <> ALL($2) ORDER BY id"#,
    )
    .bind(profile)
    .bind(FLAG_REASONS)
    .fetch_all(&cx.db)
    .await?;
    let floors =
        floors.into_iter().map(
            |(state, reason, decided_by, admin_note, expires)| HumanFloor {
                state: normalize_state(Some(&state)),
                reason,
                decided_by,
                admin_note,
                expires_at_ms: expires.map(DbTime::millis),
            },
        );
    let floors: Vec<HumanFloor> = floors.collect();
    let now = DbTime::now().millis();

    // ⚖️ A released scam keeps its caution: what the verified identity adds to the score does not lift the state others see.
    let shown = opts.persisted_score.unwrap_or(b.score);
    let score = if b.inputs.has_released_scam && b.inputs.kyc_verified {
        shown - b.inputs.identity_worth
    } else {
        shown
    };
    let inputs = Inputs {
        score,
        has_scam_hold: b.inputs.tier.has_scam_hold,
        conduct_penalty: b.c,
        reports90: b.inputs.tier.reports90,
        transactions365: b.inputs.tier.transactions365,
    };
    let derived = derive_state(&inputs, now);
    let grace = active.as_ref().map(|(_, _, reason, expires)| ActiveAction {
        reason: Some(reason),
        expires_at_ms: expires.map(DbTime::millis),
    });
    if hold_for_grace(grace, derived.state, now) {
        return Ok(0);
    }
    let grace_used_recently: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "EnforcementAction" WHERE "profileId" = $1 AND reason = $2 AND "createdAt" > $3)"#,
    )
    .bind(profile)
    .bind(enforcement_reason::INSURANCE_GRACE)
    .bind(DbTime::from_millis(now - GRACE_REUSE_DAYS * DAY_MS))
    .fetch_one(&cx.db)
    .await?;
    let insurance = InsuranceContext {
        insured: is_insured(good_since.map(DbTime::millis), now),
        current_state: current,
        grace_used_recently,
    };
    let effective = apply_insurance(derived, insurance, now);
    let stands = Current {
        state: current,
        decided_by: active.as_ref().map_or(SYSTEM, |a| &a.1),
        reason: active.as_ref().map(|a| a.2.as_str()),
    };
    let Some(planned) = plan_system_move(&stands, effective, strongest_floor(&floors, now)) else {
        return Ok(0);
    };
    let ctx = ApplyCtx {
        decided_by: &planned.decided_by,
        trigger_report_id: opts.trigger_report_id,
        admin_note: planned.admin_note.as_deref(),
        expect: Some((current, active.map(|a| a.0))),
        reinstates_floor: planned.reinstates_floor,
        notice: opts.notice,
    };
    let done = apply_enforcement(cx, profile, &planned.decision, ctx).await?;
    Ok(done.parked)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiftTo {
    Lifted,
    Overturned,
}

/// A person ends an action in force: the listings come back, the account is in good standing, an open appeal is won. `changed` is false
/// when the action is not in force, and for a silent flag, which [`dismiss_flag`] closes.
///
/// # Errors
/// Nothing was changed, and the same call can be repeated.
pub async fn lift_action(cx: &Cx, action_id: &str, to: LiftTo) -> Result<Applied, EnfError> {
    #[derive(sqlx::FromRow)]
    #[sqlx(rename_all = "camelCase")]
    struct Row {
        #[sqlx(flatten)]
        action: Ended,
        reason: String,
        status: String,
        appealed_at: Option<DbTime>,
        appeal_outcome: Option<String>,
    }
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT id, "profileId", state, reason, status, "pulledListingIds", "appealedAt", "appealOutcome"
           FROM "EnforcementAction" WHERE id = $1"#,
    )
    .bind(action_id)
    .fetch_optional(&cx.db)
    .await?;
    let Some(row) = row.filter(|row| row.status == "active" && !is_flag_reason(&row.reason)) else {
        return Ok(Applied::default());
    };
    let how = Ending {
        status: match to {
            LiftTo::Lifted => "lifted",
            LiftTo::Overturned => "overturned",
        },
        lifted_at: Some(DbTime::now()),
        wins_appeal: row.appealed_at.is_some() && filled(row.appeal_outcome.as_deref()).is_none(),
        ends_floors: true,
    };
    let Some(parked) = close_action(cx, &row.action, how).await? else {
        return Ok(Applied::default());
    };
    notify(cx, row.action.profile_id, Notice::GoodStanding);
    Ok(Applied {
        changed: true,
        parked,
    })
}

/// Ends what had a time limit, at most 200 a call, without a notice. Every night, before the accounts are synced: a grace that ran out for a
/// reason that still stands is then followed by the real state. One that fails stays due. Answers how many ended.
///
/// ⛔ Only for states that a person set with a time limit: the floors are not asked here.
pub async fn expire_enforcement(cx: &Cx) -> u64 {
    match expire(cx).await {
        Ok(expired) => expired,
        Err(error) => {
            tracing::error!(%error, "[enforcement] expiry failed");
            0
        }
    }
}

async fn expire(cx: &Cx) -> Result<u64, DbError> {
    // A floor that ran out held nothing.
    sqlx::query(
        r#"UPDATE "EnforcementAction" SET status = 'expired' WHERE status = 'superseded' AND "expiresAt" <= $1"#,
    )
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;
    let due: Vec<Ended> = sqlx::query_as(
        r#"SELECT id, "profileId", state, "pulledListingIds" FROM "EnforcementAction"
           WHERE status = 'active' AND "expiresAt" <= $1 ORDER BY id LIMIT 200"#,
    )
    .bind(DbTime::now())
    .fetch_all(&cx.db)
    .await?;
    let how = Ending {
        status: "expired",
        lifted_at: None,
        wins_appeal: false,
        ends_floors: false,
    };
    let mut expired = 0;
    for action in due {
        if cx.db.is_stopping() {
            break;
        }
        match close_action(cx, &action, how).await {
            Ok(None) => {}
            Ok(Some(held)) => {
                expired += 1;
                if held > 0 {
                    tracing::warn!(profile = %action.profile_id, held, "[enforcement] expiry restore parked by identity gate");
                }
            }
            Err(error) => {
                tracing::error!(action = action.id, %error, "[enforcement] expiry failed");
            }
        }
    }
    Ok(expired)
}

/// Decides an open appeal against the seller. True: it is decided now.
pub async fn uphold_appeal(cx: &Cx, id: &str) -> bool {
    uphold(cx, id).await.unwrap_or_else(|error| {
        tracing::error!(action = id, %error, "[enforcement] uphold failed");
        false
    })
}

async fn uphold(cx: &Cx, id: &str) -> Result<bool, DbError> {
    #[derive(sqlx::FromRow)]
    #[sqlx(rename_all = "camelCase")]
    struct Row {
        profile_id: Uuid,
        appealed_at: Option<DbTime>,
        appeal_outcome: Option<String>,
        decided_by: String,
        reason: String,
        status: String,
    }
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT "profileId", "appealedAt", "appealOutcome", "decidedBy", reason, status FROM "EnforcementAction" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let open =
        |row: &Row| row.appealed_at.is_some() && filled(row.appeal_outcome.as_deref()).is_none();
    let Some(row) = row.filter(open) else {
        return Ok(false);
    };
    // "The decision stands" is untrue of an action that has ended. One that was set aside can come back.
    if row.status != "active" && row.status != SUPERSEDED {
        let moot = sqlx::query(
            r#"UPDATE "EnforcementAction" SET "appealOutcome" = 'moot', "appealResolvedAt" = $2 WHERE id = $1 AND "appealOutcome" IS NULL"#,
        )
        .bind(id)
        .bind(DbTime::now())
        .execute(cx.db.one_write())
        .await?;
        return Ok(moot.rows_affected() > 0);
    }
    let upheld = sqlx::query(
        r#"UPDATE "EnforcementAction" SET "appealOutcome" = 'upheld', "appealResolvedAt" = $2 WHERE id = $1"#,
    )
    .bind(id)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;
    if upheld.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    // Only what the system may end "lifts automatically".
    let notice = if is_human_protected(&row.decided_by, Some(&row.reason)) {
        Notice::AppealUpheldManual
    } else if row.reason == enforcement_reason::SCAM_HOLD {
        Notice::AppealUpheldScam
    } else {
        Notice::AppealUpheld
    };
    notify(cx, row.profile_id, notice);
    Ok(true)
}

/// Keeps the phone and the address of a suspended account, to know them again. A failure is written down and changes nothing.
async fn record_banned(cx: &Cx, profile: Uuid, reason: &str) {
    let record = async {
        let row: Option<(Option<String>, Option<String>)> =
            sqlx::query_as(r#"SELECT phone, email FROM "Profile" WHERE id = $1"#)
                .bind(profile)
                .fetch_optional(&cx.db)
                .await?;
        let (phone, email) = row.unwrap_or_default();
        if filled(phone.as_deref()).is_none() && filled(email.as_deref()).is_none() {
            return Ok(());
        }
        forget_banned(cx, profile).await?;
        sqlx::query(
            r#"INSERT INTO "BannedIdentity" (id, phone, email, "sourceProfileId", reason, "createdAt") VALUES ($1, $2, $3, $4, $5, $6)"#,
        )
        .bind(cuid())
        .bind(phone)
        .bind(email)
        .bind(profile)
        .bind(reason)
        .bind(DbTime::now())
        .execute(cx.db.one_write())
        .await?;
        Ok::<_, DbError>(())
    };
    if let Err(error) = record.await {
        tracing::error!(%profile, %error, "[enforcement] ban-identity record skipped");
    }
}

async fn forget_banned(cx: &Cx, profile: Uuid) -> Result<(), DbError> {
    sqlx::query(r#"DELETE FROM "BannedIdentity" WHERE "sourceProfileId" = $1"#)
        .bind(profile)
        .execute(cx.db.one_write())
        .await?;
    Ok(())
}

async fn clear_banned(cx: &Cx, profile: Uuid) {
    if let Err(error) = forget_banned(cx, profile).await {
        tracing::error!(%profile, %error, "[enforcement] ban-identity clear failed");
    }
}

/// Leaves a silent note for an admin: the account's state does not move and nobody is told. One in force for each reason; `once`: never again
/// after an admin dismissed it. True: a new note.
pub async fn flag_for_review(db: &Db, profile: Uuid, reason: FlagReason, once: bool) -> bool {
    match flag(db, profile, reason, once).await {
        Ok(new) => new,
        // Another request left the same note first.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => false,
        Err(error) => {
            tracing::error!(%profile, reason = reason.as_str(), %error, "[enforcement] flag failed");
            false
        }
    }
}

async fn flag(db: &Db, profile: Uuid, reason: FlagReason, once: bool) -> Result<bool, DbError> {
    let known: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "EnforcementAction" WHERE "profileId" = $1 AND reason = $2 AND ($3 OR status = 'active'))"#,
    )
    .bind(profile)
    .bind(reason.as_str())
    .bind(once)
    .fetch_one(db)
    .await?;
    if known {
        return Ok(false);
    }
    let (state, _) = get_enforcement(db, profile).await?;
    sqlx::query(
        r#"INSERT INTO "EnforcementAction" (id, "profileId", state, reason, "decidedBy", status, "createdAt")
           VALUES ($1, $2, $3, $4, 'system', 'active', $5)"#,
    )
    .bind(cuid())
    .bind(profile)
    .bind(state.as_str())
    .bind(reason.as_str())
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(true)
}

/// Closes a silent note and nothing else.
pub async fn dismiss_flag(db: &Db, id: &str) -> bool {
    let closed = sqlx::query(
        r#"UPDATE "EnforcementAction" SET status = 'lifted', "liftedAt" = $2 WHERE id = $1 AND status = 'active' AND reason = ANY($3)"#,
    )
    .bind(id)
    .bind(DbTime::now())
    .bind(FLAG_REASONS)
    .execute(db.one_write())
    .await;
    match closed {
        Ok(closed) => closed.rows_affected() > 0,
        Err(error) => {
            let error = DbError::from(error);
            tracing::error!(action = id, %error, "[enforcement] dismiss flag failed");
            false
        }
    }
}

/// At sign-in, with the verified phone and address: does another account that is suspended have them? The phone holds the account until a
/// person has looked, for families share numbers; the address only leaves a note. One look for each account, ever. It never fails its caller.
pub async fn check_ban_evasion(cx: &Cx, profile: Uuid, phone: Option<&str>, email: Option<&str>) {
    let (phone, email) = (filled(phone), filled(email));
    if phone.is_none() && email.is_none() {
        return;
    }
    if let Err(error) = look_for_ban(cx, profile, phone, email).await {
        tracing::error!(%profile, %error, "[enforcement] ban check failed");
    }
}

async fn look_for_ban(
    cx: &Cx,
    profile: Uuid,
    phone: Option<&str>,
    email: Option<&str>,
) -> Result<(), EnfError> {
    // ⛔ Only an earlier review counts, never the note about an address: the weak sign must not shield from the strong one.
    let reviewed: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "EnforcementAction" WHERE "profileId" = $1 AND reason = $2)"#,
    )
    .bind(profile)
    .bind(enforcement_reason::BAN_EVASION_REVIEW)
    .fetch_one(&cx.db)
    .await?;
    if reviewed {
        return Ok(());
    }
    let (by_phone, by_email): (bool, bool) = sqlx::query_as(
        r#"SELECT EXISTS (SELECT 1 FROM "BannedIdentity" WHERE phone = $2 AND "sourceProfileId" <> $1),
                  EXISTS (SELECT 1 FROM "BannedIdentity" WHERE email = $3 AND "sourceProfileId" <> $1)"#,
    )
    .bind(profile)
    .bind(phone)
    .bind(email)
    .fetch_one(&cx.db)
    .await?;
    if by_phone {
        let (state, _) = get_enforcement(&cx.db, profile).await?;
        if state < EnforcementState::Held {
            let held = EnforcementDecision {
                state: EnforcementState::Held,
                reason: enforcement_reason::BAN_EVASION_REVIEW.to_owned(),
                expires_at: None,
            };
            let ctx = ApplyCtx {
                decided_by: SYSTEM,
                ..ApplyCtx::default()
            };
            apply_enforcement(cx, profile, &held, ctx).await?;
        }
    } else if by_email {
        flag_for_review(&cx.db, profile, FlagReason::BanEvasionEmail, true).await;
    }
    Ok(())
}

/// The answer of a gate that is shut. The status is the route's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GateError {
    pub error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

const SUSPENDED: GateError = GateError {
    error: "account_suspended",
    limit: None,
};
const HELD: GateError = GateError {
    error: "account_held",
    limit: None,
};

/// Deals of a shop. ⛔ One for each listing, as the trust score counts them: several accepted offers in one thread would else end the probation.
async fn seller_transactions(db: &Db, seller: &str) -> Result<i64, DbError> {
    let count = sqlx::query_scalar(
        r#"SELECT count(*) FROM (
             SELECT id FROM "Listing" WHERE "sellerId" = $1 AND status = 'sold'
             UNION
             SELECT c."listingId" FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId"
             WHERE m.kind = 'offer' AND m."offerStatus" = 'accepted' AND c."sellerId" = $1 AND c."listingId" <> '') AS deal"#,
    );
    Ok(count.bind(seller).fetch_one(db).await?)
}

/// The account's age in days while it is on probation by age. None: older, or not there.
async fn young(db: &Db, profile: Uuid) -> Result<Option<f64>, DbError> {
    let created: Option<DbTime> =
        sqlx::query_scalar(r#"SELECT "createdAt" FROM public.trust_basis_of($1)"#)
            .bind(profile)
            .fetch_optional(db)
            .await?;
    let now = DbTime::now().millis();
    let age = created.map(|at| (now - at.millis()) as f64 / DAY_MS as f64);
    Ok(age.filter(|age| *age < probation::MIN_ACCOUNT_AGE_DAYS))
}

/// How many listings a new account may still make active. None: as many as it likes.
///
/// ⛔ A partner or a business in the tax register is let off the cap, never off a hold.
async fn room(
    db: &Db,
    desks: &DeskScope,
    profile: Uuid,
    seller: &str,
) -> Result<Result<Option<i64>, GateError>, DbError> {
    let (state, _) = get_enforcement(db, profile).await?;
    if blocks_posting(state) {
        return Ok(Err(if state == EnforcementState::Suspended {
            SUSPENDED
        } else {
            HELD
        }));
    }
    let Some(age) = young(db, profile).await? else {
        return Ok(Ok(None));
    };
    if !is_probation(age, seller_transactions(db, seller).await?)
        || is_verified_catalogue_seller(db, desks, seller).await?
    {
        return Ok(Ok(None));
    }
    let active: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Listing" WHERE "sellerId" = $1 AND status = 'active'"#,
    )
    .bind(seller)
    .fetch_one(db)
    .await?;
    Ok(Ok(Some((probation::MAX_ACTIVE_LISTINGS - active).max(0))))
}

/// May this account post one more listing?
///
/// # Errors
/// The database's.
pub async fn posting_gate(
    db: &Db,
    desks: &DeskScope,
    profile: Uuid,
    seller: &str,
) -> Result<Option<GateError>, DbError> {
    Ok(match room(db, desks, profile, seller).await? {
        Err(shut) => Some(shut),
        Ok(Some(0)) => Some(GateError {
            error: "probation_listing_cap",
            limit: Some(probation::MAX_ACTIVE_LISTINGS),
        }),
        Ok(_) => None,
    })
}

/// `{ blocked, maxNewActive }`: how many a batch may make active.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PostingBudget {
    pub blocked: Option<GateError>,
    /// None: no cap.
    pub max_new_active: Option<i64>,
}

/// [`posting_gate`] for many listings at once.
///
/// # Errors
/// The database's.
pub async fn bulk_posting_budget(
    db: &Db,
    desks: &DeskScope,
    profile: Uuid,
    seller: &str,
) -> Result<PostingBudget, DbError> {
    Ok(match room(db, desks, profile, seller).await? {
        Err(shut) => PostingBudget {
            blocked: Some(shut),
            max_new_active: Some(0),
        },
        Ok(max_new_active) => PostingBudget {
            blocked: None,
            max_new_active,
        },
    })
}

/// May this account start one more conversation? The routes ask only for a new thread, and not for a teacher's.
///
/// # Errors
/// The database's.
pub async fn conversation_gate(db: &Db, profile: Uuid) -> Result<Option<GateError>, DbError> {
    if let Some(shut) = messaging_gate(db, profile).await? {
        return Ok(Some(shut));
    }
    let Some(age) = young(db, profile).await? else {
        return Ok(None);
    };
    let bought: i64 = sqlx::query_scalar(
        r#"SELECT count(DISTINCT c."listingId") FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId"
           WHERE m.kind = 'offer' AND m."offerStatus" = 'accepted' AND c."buyerProfileId" = $1 AND c."listingId" <> ''"#,
    )
    .bind(profile)
    .fetch_one(db)
    .await?;
    if !is_probation(age, bought) {
        return Ok(None);
    }
    let today: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Conversation" WHERE "buyerProfileId" = $1 AND "createdAt" > $2"#,
    )
    .bind(profile)
    .bind(DbTime::from_millis(DbTime::now().millis() - DAY_MS))
    .fetch_one(db)
    .await?;
    Ok(
        (today >= probation::MAX_NEW_CONVERSATIONS_PER_DAY).then_some(GateError {
            error: "probation_conversation_cap",
            limit: Some(probation::MAX_NEW_CONVERSATIONS_PER_DAY),
        }),
    )
}

/// May this account write a message, an offer or a review?
///
/// # Errors
/// The database's.
pub async fn messaging_gate(db: &Db, profile: Uuid) -> Result<Option<GateError>, DbError> {
    let (state, _) = get_enforcement(db, profile).await?;
    Ok(blocks_messaging(state).then_some(SUSPENDED))
}

#[cfg(test)]
#[path = "enforcement_tests.rs"]
mod tests;
