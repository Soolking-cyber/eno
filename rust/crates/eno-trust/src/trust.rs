//! `src/lib/trust.ts`: the one public trust score, computed anew from the source tables each time. The arithmetic is in
//! [`eno_base::trust_math`].
//!
//! `TrustEvent` is the record of what happened. Of it only confirmed reports, admins' adjustments and a verified phone reach the score.
//!
//! What writes here makes several statements one after the other, so a route calls it inside [`Db::run_to_end`].

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use eno_base::{
    enforcement_machine::{FlagReason, VelocityInputs, velocity::WINDOW_DAYS, velocity_spike},
    trust_math::{
        CHARGE_REVERSAL_PREFIX, CRED_DEFAULT, ConductItem, DAY_MS, FRESH_DAYS, GUEST_SELLER_TRUST,
        IDENTITY_GATE_EVENT, IDENTITY_GATE_OFF, IDENTITY_GATE_ON, LedgerRow, MAX,
        REMEDIATION_FACTOR, RESPONSE_WINDOW_DAYS, ReportSeverity, ReportWindow,
        SCAM_RELEASE_PREFIX, ScamCharge, ScamStage, TRACK_WINDOW_DAYS, TRUSTED_SCORE, TierInputs,
        TrustTier, apply_daily_cap, compose_score, conduct_penalty, credibility_weight,
        dedupe_review_pairs, freshness_score, identity_cap_base, identity_gate_counted,
        manual_adjust_sum, report_clears_charge, response_score, review_score, sale_time_ms,
        scam_charge_key, scam_release_markers, scam_stage, severity_from_delta,
        standing_conduct_events, tier_for, track_record_score, verification_score,
        wilson_lower_bound,
    },
};
use eno_core::{
    cx::{Cx, Error},
    ranking::recompute_rank_score_for_seller,
};
use eno_db::{
    Db, DbError, DbErrorKind, DbTime, Tx, cuid,
    sqlx::{self, PgConnection, PgExecutor},
};
use js_compat::number;
use tokio::task::{JoinError, JoinSet};
use uuid::Uuid;

use crate::enforcement::{SyncOpts, expire_enforcement, flag_for_review, sync_enforcement};
use crate::kyc_identity::verified_profile_ids;

pub use eno_base::trust_math::{BASE as BASE_SCORE, V_PHONE as PHONE_VERIFIED_BONUS};

/// What a reporter loses when an admin finds their report false.
pub const FALSE_REPORT_PENALTY: i32 = 10;
pub const REPORT_COOLDOWN_DAYS: i64 = 14;

/// Reasons an account can have once: a partial unique index says so too. They are no adjustment of an admin, so they never count as one.
/// Nothing writes `zalo_linked` and `kyc` any more; old rows must stay out of the score.
const ONE_TIME_REASONS: [&str; 5] = [
    "new_account",
    "phone_verified",
    "zalo_linked",
    "kyc",
    "profile_complete",
];

/// The points a confirmed report takes, as its ledger row says them. The score decays and weighs them itself.
#[must_use]
pub fn severity_penalty(s: ReportSeverity) -> i32 {
    s.weight()
}

/// The severity a report starts with; an admin may say another.
#[must_use]
pub fn severity_for_reason(r: &str) -> ReportSeverity {
    match r {
        "scam" | "counterfeit" => ReportSeverity::Severe,
        "wrong-info" | "offensive" | "misrepresentation" => ReportSeverity::Moderate,
        _ => ReportSeverity::Minor,
    }
}

/// One row of the ledger in words its owner may read, for the export of their data.
///
/// ⚠️ Never the raw type: `manual_adjust` also covers what a machine did. Never an unknown reason either: it may be an internal note.
#[must_use]
pub fn describe_trust_event(kind: &str, reason: Option<&str>) -> &'static str {
    let reason = reason.unwrap_or_default();
    if reason.starts_with("false_report") {
        return "Penalty: a report you filed was found to be false (reviewed by our team)";
    }
    if reason.starts_with(SCAM_RELEASE_PREFIX) {
        return "Hold released by our team after a review (the confirmed report stays on your record)";
    }
    match reason {
        "new_account" => return "Automatic: new account opened",
        "phone_verified" => return "Automatic: phone number verified",
        "zalo_linked" => return "Automatic: Zalo account linked",
        "kyc" => return "Automatic: identity verified",
        IDENTITY_GATE_ON => {
            return "Automatic: your verified identity now counts toward your trust score";
        }
        IDENTITY_GATE_OFF => {
            return "Automatic: your identity verification no longer counts toward your trust score (the document expired or the verification was withdrawn)";
        }
        "profile_complete" => return "Automatic: profile completed",
        "nonneg_offer_spam" => {
            return "Automatic penalty: repeated offers on listings with a fixed price";
        }
        "conduct_warning" => return "Warning issued about conduct",
        _ => {}
    }
    match kind {
        "report_confirmed" => "Penalty: a report against you was confirmed",
        "report_dismissed" => "A report against you was dismissed",
        "positive_review" => "Automatic: a buyer left a positive review",
        "fast_response" => "Automatic: fast replies to buyers",
        "engagement" => "Automatic: activity on the marketplace",
        "transaction" => "Automatic: a completed transaction",
        "recompute_lift" => "Automatic: score recalculated from your history",
        "decay_recover" => "Automatic: recovery over time",
        _ => "Adjustment to your score",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct SellerTrust {
    pub trust_score: i32,
    pub trust_tier: String,
}

/// What a new storefront starts with: its owner's trust now. ⚠️ Every INSERT of a seller needs it, since the column's own default is 100.
pub async fn initial_seller_trust(db: &Db, owner: Option<Uuid>) -> Result<SellerTrust, DbError> {
    let owned =
        sqlx::query_as(r#"SELECT "trustScore", "trustTier" FROM "Profile" WHERE "id" = $1"#)
            .bind(owner)
            .fetch_optional(db)
            .await?;
    Ok(owned.unwrap_or_else(|| {
        let (score, tier) = GUEST_SELLER_TRUST;
        SellerTrust {
            trust_score: score,
            trust_tier: tier.as_str().to_owned(),
        }
    }))
}

#[derive(Clone, Debug)]
pub struct TrustBreakdown {
    /// Without the daily cap, which [`recompute_trust`] applies to what it stores.
    pub score: i32,
    pub v: f64,
    pub q: f64,
    pub t: f64,
    pub c: f64,
    /// The admins' adjustments, decayed.
    pub m: f64,
    pub inputs: TrustInputs,
    pub cached: Cached,
}

/// What the profile says before the recompute.
#[derive(Clone, Debug)]
pub struct Cached {
    pub score: i32,
    pub tier: String,
    /// That score already carries the identity's step.
    pub identity_counted: bool,
}

#[derive(Clone, Debug)]
pub struct TrustInputs {
    pub tier: TierInputs,
    pub phone_verified: bool,
    /// Verified now: false from the day after the document ends, and at once when it is revoked.
    pub kyc_verified: bool,
    pub score_without_identity: i32,
    /// What a verified identity adds here, whether or not there is one. Less than its full points only where 0 or 150 cuts it.
    pub identity_worth: i32,
    pub verified_review_count: usize,
    /// Every severe charge that stands, held or released.
    pub scam_charges: Vec<ScamCharge>,
    /// Without the weight of the released scam charges: a seller below the floor even so is restricted for something else too.
    pub score_without_released_scams: i32,
    pub has_released_scam: bool,
    pub conversations90: i64,
    pub active_listings: i64,
    pub fresh_active_listings: i64,
    pub velocity: VelocityInputs,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct EventRow {
    id: String,
    r#type: String,
    delta: i32,
    reason: Option<String>,
    report_id: Option<String>,
    created_at: DbTime,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReportRow {
    id: String,
    severity: Option<String>,
    reporter_profile_id: Option<Uuid>,
    status: String,
    resolved_by: Option<String>,
    remediated: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReviewRow {
    rating: i32,
    author_profile_id: Uuid,
    author: String,
    created_at: DbTime,
}

/// What a storefront adds. A profile without one has the default.
#[derive(Default)]
struct Shop {
    reviews: Vec<ReviewRow>,
    conversations90: i64,
    active: i64,
    fresh: i64,
    /// When each sale of the last year was made, one for a listing.
    sales: Vec<i64>,
    /// `None`: nobody has measured it, and the column holds its default of 100.
    response_rate: Option<i32>,
}

pub async fn compute_trust_v2(db: &Db, id: Uuid) -> Result<Option<TrustBreakdown>, Error> {
    compute_at(db, id, DbTime::now()).await
}

/// ⚠️ One read after the other, where TypeScript sends seven at once: the nightly job runs several of these on a pool of eight.
async fn compute_at(db: &Db, id: Uuid, now: DbTime) -> Result<Option<TrustBreakdown>, Error> {
    let now_ms = now.millis();
    let age_days = |at: DbTime| (now_ms - at.millis()) as f64 / DAY_MS as f64;

    let profile: Option<(DbTime, Option<String>, i32, String)> = sqlx::query_as(
        r#"SELECT "createdAt", "phone", "trustScore", "trustTier" FROM "Profile" WHERE "id" = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)?;
    let Some((created_at, phone, cached_score, cached_tier)) = profile else {
        return Ok(None);
    };
    let account_age_days = age_days(created_at);

    let events: Vec<EventRow> = sqlx::query_as(
        r#"SELECT "id", "type", "delta", "reason", "reportId", "createdAt" FROM "TrustEvent"
           WHERE "subjectProfileId" = $1 AND "type" IN ('report_confirmed', 'manual_adjust', 'report_dismissed', 'identity_gate')
           ORDER BY "createdAt", "id""#,
    )
    .bind(id)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    // ⛔ Read now, never from `Profile.verificationStatus`, which lags a document's end until the night.
    let kyc_verified = !verified_profile_ids(db, &[id], now, None).await?.is_empty();
    // The event covers a number that was released later.
    let phone_verified = phone.is_some_and(|phone| !phone.is_empty())
        || events
            .iter()
            .any(|e| e.reason.as_deref() == Some("phone_verified"));
    let v = verification_score(phone_verified, kyc_verified, account_age_days);

    let conduct: Vec<&EventRow> = events
        .iter()
        .filter(|e| e.r#type == "report_confirmed")
        .collect();
    let reports = reports_of(db, &conduct).await?;
    let shop = read_shop(db, id, now).await?;

    let mut raters: HashSet<Uuid> = shop.reviews.iter().map(|r| r.author_profile_id).collect();
    raters.extend(reports.values().filter_map(|r| r.reporter_profile_id));
    let credibility = credibility_of(db, raters.into_iter().collect(), now).await?;
    let credibility = |person: Uuid| credibility.get(&person).copied().unwrap_or(CRED_DEFAULT);

    let since = |days: i64| now_ms - days * DAY_MS;
    // Before the double reviews are taken out: a burst from one buyer is the very sign looked for.
    let reviewed_after = |t: i64| count(shop.reviews.iter().map(|r| r.created_at.millis()), t);
    let sold_after = |t: i64| count(shop.sales.iter().copied(), t);
    let velocity = VelocityInputs {
        reviews24h: reviewed_after(since(1)),
        reviews30d: reviewed_after(since(WINDOW_DAYS)),
        tx24h: sold_after(since(1)),
        tx30d: sold_after(since(WINDOW_DAYS)),
    };

    let reviews = dedupe_review_pairs(shop.reviews, |r| &r.author, |r| r.created_at.millis());
    let weighed: Vec<(f64, f64)> = reviews
        .iter()
        .map(|r| (f64::from(r.rating), credibility(r.author_profile_id)))
        .collect();
    let conversations = shop.conversations90 as f64;
    let response_wilson = shop.response_rate.map_or(0.0, |rate| {
        let answered = number::round(f64::from(rate) / 100.0 * conversations);
        wilson_lower_bound(answered, conversations)
    });
    let q = review_score(&weighed)
        + response_score(response_wilson)
        + freshness_score(shop.fresh, shop.active);
    let t = track_record_score(shop.sales.len() as f64);

    let charges = weigh_conduct(&events, conduct, &reports, credibility, now_ms)?;
    let c = conduct_penalty(&charges.items);
    let adjustments: Vec<(f64, f64)> = events
        .iter()
        .filter(|e| e.r#type == "manual_adjust" && !is_one_time(e.reason.as_deref()))
        .map(|e| (f64::from(e.delta), age_days(e.created_at)))
        .collect();
    let m = manual_adjust_sum(&adjustments);

    let score = compose_score(v, q, t, c, m);
    let with_identity = |kyc| {
        let v = verification_score(phone_verified, kyc, account_age_days);
        compose_score(v, q, t, c, m)
    };
    let score_without_identity = with_identity(false);
    let authors: HashSet<Uuid> = reviews.iter().map(|r| r.author_profile_id).collect();
    let has_scam_hold = charges.scams.iter().any(|s| s.stage == ScamStage::Held);
    let has_released_scam = charges.scams.iter().any(|s| s.stage == ScamStage::Released);
    let inputs = TrustInputs {
        tier: TierInputs {
            score,
            transactions365: count_u32(shop.sales.len()),
            account_age_days,
            distinct_buyer_reviews: count_u32(authors.len()),
            response_wilson,
            reports90: charges.within90,
            reports180: charges.within180,
            has_scam_hold,
        },
        phone_verified,
        kyc_verified,
        score_without_identity,
        identity_worth: with_identity(true) - score_without_identity,
        verified_review_count: reviews.len(),
        scam_charges: charges.scams,
        score_without_released_scams: compose_score(
            v,
            q,
            t,
            conduct_penalty(&charges.unreleased),
            m,
        ),
        has_released_scam,
        conversations90: shop.conversations90,
        active_listings: shop.active,
        fresh_active_listings: shop.fresh,
        velocity,
    };
    Ok(Some(TrustBreakdown {
        score,
        v,
        q,
        t,
        c,
        m,
        inputs,
        cached: Cached {
            score: cached_score,
            tier: cached_tier,
            identity_counted: identity_gate_counted(&ledger(&events)),
        },
    }))
}

fn count(times: impl Iterator<Item = i64>, after: i64) -> f64 {
    times.filter(|t| *t > after).count() as f64
}

fn count_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn is_one_time(reason: Option<&str>) -> bool {
    reason.is_some_and(|reason| ONE_TIME_REASONS.contains(&reason))
}

fn ledger(events: &[EventRow]) -> Vec<LedgerRow<'_>> {
    events
        .iter()
        .map(|e| LedgerRow {
            kind: &e.r#type,
            reason: e.reason.as_deref(),
            created_at_ms: e.created_at.millis(),
        })
        .collect()
}

async fn reports_of(db: &Db, conduct: &[&EventRow]) -> Result<HashMap<String, ReportRow>, DbError> {
    let ids: Vec<&str> = conduct
        .iter()
        .filter_map(|e| e.report_id.as_deref())
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<ReportRow> = sqlx::query_as(
        r#"SELECT "id", "severity", "reporterProfileId", "status", "resolvedBy", "remediatedAt" IS NOT NULL AS "remediated"
           FROM "Report" WHERE "id" = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|r| (r.id.clone(), r)).collect())
}

async fn read_shop(db: &Db, owner: Uuid, now: DbTime) -> Result<Shop, DbError> {
    let seller: Option<(String, i32, Option<DbTime>)> = sqlx::query_as(
        r#"SELECT "id", "responseRate", "responseMetricAt" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(owner)
    .fetch_optional(db)
    .await?;
    let Some((seller, rate, measured_at)) = seller else {
        return Ok(Shop::default());
    };
    let since = |days: i64| DbTime::from_millis(now.millis() - days * DAY_MS).unwrap_or(now);
    let year = since(TRACK_WINDOW_DAYS);

    // ⛔ `basis` is null for a sale of goods only. A review after a rental or a lesson rests on the seller's own word.
    let reviews = sqlx::query_as(
        r#"SELECT "rating", "authorProfileId", "authorProfileId"::text AS "author", "createdAt" FROM "Review"
           WHERE "sellerId" = $1 AND "conversationId" IS NOT NULL AND "authorProfileId" IS NOT NULL AND "basis" IS NULL
           ORDER BY "createdAt" DESC, "id" LIMIT 2000"#,
    )
    .bind(&seller)
    .fetch_all(db)
    .await?;
    let (conversations90, active, fresh) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM "Conversation" WHERE "sellerId" = $1 AND "createdAt" >= $2),
             count(*),
             count(*) FILTER (WHERE "availabilityConfirmedAt" >= $3 OR ("availabilityConfirmedAt" IS NULL AND "postedAt" >= $3))
           FROM "Listing" WHERE "sellerId" = $1 AND "status" = 'active' AND "verified""#,
    )
    .bind(&seller)
    .bind(since(RESPONSE_WINDOW_DAYS))
    .bind(since(FRESH_DAYS))
    .fetch_one(db)
    .await?;

    // ⛔ An imported listing is `sold` when the shop has run out, which is no sale made here; nor is one its named buyer denies.
    let sold: Vec<(String, Option<DbTime>, DbTime)> = sqlx::query_as(
        r#"SELECT l."id", l."soldAt", l."updatedAt" FROM "Listing" l
           WHERE l."sellerId" = $1 AND l."status" = 'sold' AND l."affiliateUrl" IS NULL AND l."saleDeclinedAt" IS NULL
             AND NOT EXISTS (SELECT 1 FROM "PartnerPurchaseLink" p WHERE p."listingId" = l."id")
             AND (l."soldAt" >= $2 OR (l."soldAt" IS NULL AND l."updatedAt" >= $2))
           ORDER BY l."id" LIMIT 5000"#,
    )
    .bind(&seller)
    .bind(year)
    .fetch_all(db)
    .await?;
    // The accepted offer of the buyer who denied the sale is that same deal; another buyer's is not.
    let offers: Vec<(DbTime, Option<String>, bool)> = sqlx::query_as(
        r#"SELECT m."createdAt", c."listingId",
             EXISTS (SELECT 1 FROM "Listing" l WHERE l."id" = c."listingId" AND l."sellerId" = $1
                     AND l."saleDeclinedAt" IS NOT NULL AND l."soldToProfileId" = c."buyerProfileId")
           FROM "Message" m JOIN "Conversation" c ON c."id" = m."conversationId"
           WHERE c."sellerId" = $1 AND m."kind" = 'offer' AND m."offerStatus" = 'accepted' AND m."createdAt" >= $2
           ORDER BY m."id" LIMIT 5000"#,
    )
    .bind(&seller)
    .bind(year)
    .fetch_all(db)
    .await?;
    let sold = sold.into_iter().map(|(listing, sold_at, updated_at)| {
        let at = sale_time_ms(sold_at.map(DbTime::millis), updated_at.millis());
        (listing, at)
    });
    let offers = offers
        .into_iter()
        .filter(|(.., denied)| !denied)
        .filter_map(|(at, listing, _)| Some((listing?, at.millis())));
    let mut sales: HashMap<String, i64> = HashMap::new();
    for (listing, at) in sold.chain(offers) {
        let first = sales.entry(listing).or_insert(at);
        *first = at.min(*first);
    }

    Ok(Shop {
        reviews,
        conversations90,
        active,
        fresh,
        sales: sales.into_values().collect(),
        response_rate: measured_at.map(|_| rate),
    })
}

/// How much the word of each of these people counts. Who is missing here has no profile any more.
async fn credibility_of(
    db: &Db,
    people: Vec<Uuid>,
    now: DbTime,
) -> Result<HashMap<Uuid, f64>, DbError> {
    if people.is_empty() {
        return Ok(HashMap::new());
    }
    let verified = verified_profile_ids(db, &people, now, None).await?;
    let rows: Vec<(Uuid, i32, DbTime, i32)> = sqlx::query_as(
        r#"SELECT "id", "trustScore", "createdAt", "falseReportStrikes" FROM "Profile" WHERE "id" = ANY($1)"#,
    )
    .bind(people)
    .fetch_all(db)
    .await?;
    let weight = |(id, score, created_at, strikes): (Uuid, i32, DbTime, i32)| {
        let age_days = (now.millis() - created_at.millis()) as f64 / DAY_MS as f64;
        let weight = credibility_weight(score, age_days, strikes, verified.contains(&id));
        (id, weight)
    };
    Ok(rows.into_iter().map(weight).collect())
}

#[derive(Default)]
struct Conduct {
    items: Vec<ConductItem>,
    /// Without the scam charges a human has released.
    unreleased: Vec<ConductItem>,
    scams: Vec<ScamCharge>,
    within90: ReportWindow,
    within180: ReportWindow,
}

/// The confirmed reports that still stand. A severity that is none of the three is an error: TypeScript gets a score that is no number and
/// fails when it stores it.
fn weigh_conduct(
    events: &[EventRow],
    conduct: Vec<&EventRow>,
    reports: &HashMap<String, ReportRow>,
    credibility: impl Fn(Uuid) -> f64,
    now_ms: i64,
) -> Result<Conduct, Error> {
    let mut reversed: HashMap<&str, i64> = HashMap::new();
    for event in events.iter().filter(|e| e.r#type == "report_dismissed") {
        let reason = event.reason.as_deref().unwrap_or_default();
        if let Some(report) = event.report_id.as_deref()
            && reason.starts_with(CHARGE_REVERSAL_PREFIX)
        {
            // The events come oldest first.
            reversed.insert(report, event.created_at.millis());
        }
    }
    let released = scam_release_markers(&ledger(events));
    // The reversal is in the ledger too, because the report goes with its listing.
    let standing = standing_conduct_events(
        conduct,
        |e| e.report_id.as_deref(),
        |e| e.created_at.millis(),
        |id| {
            report_clears_charge(
                reports
                    .get(id)
                    .map(|r| (&*r.status, r.resolved_by.as_deref())),
            )
        },
        |id| reversed.get(id).copied(),
    );

    let mut out = Conduct::default();
    let (mut reporters90, mut reporters180) = (HashSet::new(), HashSet::new());
    for event in standing {
        let at = event.created_at.millis();
        let report = event.report_id.as_ref().and_then(|id| reports.get(id));
        let severity = match report.and_then(|r| Some((r, r.severity.as_deref()?))) {
            None => severity_from_delta(f64::from(event.delta)),
            Some((report, word)) => ReportSeverity::parse(word).ok_or_else(|| {
                Error::Other(format!("report {} has an unknown severity", report.id))
            })?,
        };
        let reporter = report.and_then(|r| r.reporter_profile_id);
        let mut weight = reporter.map_or(CRED_DEFAULT, &credibility);
        if report.is_some_and(|r| r.remediated) {
            weight *= REMEDIATION_FACTOR;
        }
        let item = ConductItem {
            severity,
            credibility: weight,
            age_days: (now_ms - at) as f64 / DAY_MS as f64,
            days_since_dues_paid: None,
        };

        let severe = severity == ReportSeverity::Severe;
        let mut stage = None;
        if severe {
            let key = scam_charge_key(&event.id, event.report_id.as_deref());
            let ended = scam_stage(at, released.get(&key).copied());
            stage = Some(ended);
            out.scams.push(ScamCharge {
                key,
                report_id: event.report_id.clone(),
                confirmed_at_ms: at,
                stage: ended,
            });
        }
        // A reporter nobody knows counts as one of their own.
        let reporter = reporter.map_or_else(
            || {
                let report = event.report_id.clone();
                format!("anon:{}", report.unwrap_or_else(|| at.to_string()))
            },
            |id| id.to_string(),
        );
        for (days, window, reporters) in [
            (90.0, &mut out.within90, &mut reporters90),
            (180.0, &mut out.within180, &mut reporters180),
        ] {
            if item.age_days <= days {
                window.count += 1;
                window.scams += u32::from(severe);
                reporters.insert(reporter.clone());
                window.distinct_reporters = count_u32(reporters.len());
            }
        }
        if stage != Some(ScamStage::Released) {
            out.unreleased.push(item.clone());
        }
        out.items.push(item);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct Recomputed {
    /// As stored: with the daily cap.
    pub score: i32,
    pub tier: TrustTier,
    pub breakdown: TrustBreakdown,
}

/// Computes the score anew and stores it on the profile, its storefront and their listings. `None` without such a profile.
///
/// The score rises by at most six points in 24 hours, unless `uncapped`, and falls at once. The step of a verified identity is never capped,
/// neither in nor out, so the cap is measured without it.
pub async fn recompute_trust(
    db: &Db,
    id: Uuid,
    uncapped: bool,
) -> Result<Option<Recomputed>, Error> {
    let Some(breakdown) = compute_trust_v2(db, id).await? else {
        return Ok(None);
    };
    let (inputs, cached) = (&breakdown.inputs, &breakdown.cached);
    let (live, worth) = (inputs.kyc_verified, inputs.identity_worth);
    let target = inputs.score_without_identity;
    let from = identity_cap_base(cached.score, cached.identity_counted, worth);
    let (mut base, mut lift) = (target, 0);
    if !uncapped && target > from {
        let lifted: i64 = sqlx::query_scalar(
            r#"SELECT coalesce(sum("delta"), 0) FROM "TrustEvent"
               WHERE "subjectProfileId" = $1 AND "type" = 'recompute_lift' AND "createdAt" > $2"#,
        )
        .bind(id)
        .bind(a_day_ago())
        .fetch_one(db)
        .await
        .map_err(DbError::from)?;
        (base, lift) = apply_daily_cap(from, target, lifted);
    }
    let score = if live { base + worth } else { base };
    let tier = tier_for(&TierInputs {
        score,
        ..inputs.tier.clone()
    });

    // Since when the score is good without a break: started once, or cleared.
    let now = DbTime::now();
    sqlx::query(
        r#"UPDATE "Profile" SET "goodStandingSince" = $2, "updatedAt" = $3
           WHERE "id" = $1 AND ("goodStandingSince" IS NULL) = ($2 IS NOT NULL)"#,
    )
    .bind(id)
    .bind((score >= TRUSTED_SCORE).then_some(now))
    .bind(now)
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;

    // The ledger says how much of the stored score is the identity and how much of today's rise is spent, so its rows and the score are
    // saved together or not at all.
    let gate = (live != cached.identity_counted).then_some(if live {
        (worth, IDENTITY_GATE_ON)
    } else {
        (-worth, IDENTITY_GATE_OFF)
    });
    let changed = score != cached.score || tier.as_str() != cached.tier;
    if lift > 0 || gate.is_some() || changed {
        db.transaction(move |tx| {
            Box::pin(async move {
                if lift > 0 {
                    let meta = EventMeta::because("daily_cap");
                    insert_event(&mut **tx, id, "recompute_lift", lift, meta).await?;
                }
                if let Some((delta, reason)) = gate {
                    let meta = EventMeta::because(reason);
                    insert_event(&mut **tx, id, IDENTITY_GATE_EVENT, delta, meta).await?;
                }
                if changed {
                    let written = sqlx::query(
                        r#"UPDATE "Profile" SET "trustScore" = $2, "trustTier" = $3, "updatedAt" = $4 WHERE "id" = $1"#,
                    )
                    .bind(id)
                    .bind(score)
                    .bind(tier.as_str())
                    .bind(DbTime::now())
                    .execute(&mut **tx)
                    .await?;
                    found(written.rows_affected())?;
                }
                Ok::<_, DbError>(())
            })
        })
        .await?;
    }
    mirror_to_storefront(db, id, score, tier).await?;
    Ok(Some(Recomputed {
        score,
        tier,
        breakdown,
    }))
}

fn a_day_ago() -> DbTime {
    let now = DbTime::now();
    DbTime::from_millis(now.millis() - DAY_MS).unwrap_or(now)
}

/// An UPDATE of one row that must exist.
fn found(rows: u64) -> Result<(), DbError> {
    if rows == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    Ok(())
}

/// ⚠️ Also when the profile's score has not moved: a storefront that came later still has the column's default of 100.
async fn mirror_to_storefront(
    db: &Db,
    owner: Uuid,
    score: i32,
    tier: TrustTier,
) -> Result<(), DbError> {
    let seller: Option<(String, i32, String)> = sqlx::query_as(
        r#"SELECT "id", "trustScore", "trustTier" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(owner)
    .fetch_optional(db)
    .await?;
    let Some((seller, shown_score, shown_tier)) = seller else {
        return Ok(());
    };
    if shown_score != score || shown_tier != tier.as_str() {
        sqlx::query(r#"UPDATE "Seller" SET "trustScore" = $2, "trustTier" = $3 WHERE "id" = $1"#)
            .bind(&seller)
            .bind(score)
            .bind(tier.as_str())
            .execute(db.one_write())
            .await?;
    }
    if cascade_seller_trust_score(db.one_write(), &seller, score).await? > 0 {
        recompute_rank_score_for_seller(db, &seller).await;
    }
    Ok(())
}

/// Copies a storefront's score to its listings, and says how many had another.
async fn cascade_seller_trust_score(
    ex: impl PgExecutor<'_>,
    seller: &str,
    score: i32,
) -> Result<u64, DbError> {
    // updatedAt: ⛔ left alone, since this is no edit and a sale without `soldAt` is dated by it.
    let done = sqlx::query(
        r#"UPDATE "Listing" SET "sellerTrustScore" = $2 WHERE "sellerId" = $1 AND "sellerTrustScore" IS DISTINCT FROM $2"#,
    )
    .bind(seller)
    .bind(score)
    .execute(ex)
    .await?;
    Ok(done.rows_affected())
}

/// The types of the ledger that other code writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    ReportConfirmed,
    PositiveReview,
    Engagement,
    ManualAdjust,
}

impl EventKind {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReportConfirmed => "report_confirmed",
            Self::PositiveReview => "positive_review",
            Self::Engagement => "engagement",
            Self::ManualAdjust => "manual_adjust",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct EventMeta<'a> {
    pub reason: Option<&'a str>,
    /// Who did it, if a person did.
    pub actor_id: Option<Uuid>,
    pub report_id: Option<&'a str>,
}

impl<'a> EventMeta<'a> {
    #[must_use]
    pub fn because(reason: &'a str) -> Self {
        Self {
            reason: Some(reason),
            ..Self::default()
        }
    }
}

async fn insert_event(
    ex: impl PgExecutor<'_>,
    subject: Uuid,
    kind: &str,
    delta: i32,
    meta: EventMeta<'_>,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "TrustEvent" ("id", "subjectProfileId", "type", "delta", "reason", "actorId", "reportId", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
    )
    .bind(cuid())
    .bind(subject)
    .bind(kind)
    .bind(delta)
    .bind(meta.reason)
    .bind(meta.actor_id)
    .bind(meta.report_id)
    .bind(DbTime::now())
    .execute(ex)
    .await?;
    Ok(())
}

/// Writes to the ledger and recomputes, without the daily cap for a one-time reason. The row stays if the recompute fails.
pub async fn apply_trust_event(
    db: &Db,
    id: Uuid,
    kind: EventKind,
    delta: i32,
    meta: EventMeta<'_>,
) -> Result<Option<Recomputed>, Error> {
    insert_event(db.one_write(), id, kind.as_str(), delta, meta).await?;
    if matches!(kind, EventKind::PositiveReview | EventKind::Engagement) {
        let counted = sqlx::query(
            r#"UPDATE "Profile" SET "positiveInteractions" = "positiveInteractions" + 1, "updatedAt" = $2 WHERE "id" = $1"#,
        )
        .bind(id)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await
        .map_err(DbError::from)?;
        found(counted.rows_affected())?;
    }
    recompute_trust(db, id, is_one_time(meta.reason)).await
}

/// `false`: the account has it already, also when somebody else was faster.
async fn apply_once(
    db: &Db,
    id: Uuid,
    kind: EventKind,
    delta: i32,
    reason: &str,
) -> Result<bool, Error> {
    let known: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "TrustEvent" WHERE "subjectProfileId" = $1 AND "reason" = $2)"#,
    )
    .bind(id)
    .bind(reason)
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    if known {
        return Ok(false);
    }
    match apply_trust_event(db, id, kind, delta, EventMeta::because(reason)).await {
        Err(Error::Db(error)) if error.kind() == DbErrorKind::UniqueViolation => Ok(false),
        done => done.map(|_| true),
    }
}

pub async fn record_new_account(db: &Db, id: Uuid) -> Result<bool, Error> {
    apply_once(db, id, EventKind::ManualAdjust, 0, "new_account").await
}

pub async fn record_phone_verified(db: &Db, id: Uuid) -> Result<bool, Error> {
    let points = PHONE_VERIFIED_BONUS;
    apply_once(db, id, EventKind::ManualAdjust, points, "phone_verified").await
}

pub async fn record_profile_complete(db: &Db, id: Uuid) -> Result<bool, Error> {
    apply_once(db, id, EventKind::Engagement, 0, "profile_complete").await
}

/// A seller has said a listing is still there. At most one in 24 hours; two at the same moment may both be written, which costs nothing.
pub async fn record_engagement(db: &Db, id: Uuid) -> Result<bool, Error> {
    let today: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "TrustEvent" WHERE "subjectProfileId" = $1 AND "type" = 'engagement' AND "createdAt" > $2)"#,
    )
    .bind(id)
    .bind(a_day_ago())
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    if today {
        return Ok(false);
    }
    let meta = EventMeta::because("activity");
    apply_trust_event(db, id, EventKind::Engagement, 0, meta).await?;
    Ok(true)
}

pub async fn record_review(db: &Db, id: Uuid) -> Result<(), Error> {
    let meta = EventMeta::because("verified_review");
    apply_trust_event(db, id, EventKind::PositiveReview, 0, meta).await?;
    Ok(())
}

/// A report, and whom it is about: the account, else the storefront.
#[derive(Clone, Debug)]
pub struct ChargeTarget {
    pub id: String,
    pub target_profile_id: Option<Uuid>,
    pub target_seller_id: Option<String>,
}

/// Whom a confirmed report charged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReportCharge {
    Account(Uuid),
    /// A storefront without an account: its own score went down.
    Guest(String),
}

/// The charge of a report, in the transaction that confirms it. `None`: there is nobody to charge. [`land_report_charge`] comes after.
pub async fn write_report_charge(
    tx: &mut Tx<'_>,
    report: &ChargeTarget,
    delta: i32,
) -> Result<Option<ReportCharge>, DbError> {
    let mut subject = report.target_profile_id;
    if let (None, Some(seller)) = (subject, &report.target_seller_id) {
        // Locked, so that of two reports confirmed at once each takes from what the other left. Only a row without an owner: nobody may
        // wait for a profile behind it.
        let guest: Option<i32> = sqlx::query_scalar(
            r#"SELECT "trustScore" FROM "Seller" WHERE "id" = $1 AND "ownerId" IS NULL FOR NO KEY UPDATE"#,
        )
        .bind(seller)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some(score) = guest {
            dock_guest(tx, seller, score, delta).await?;
            return Ok(Some(ReportCharge::Guest(seller.clone())));
        }
        subject = sqlx::query_scalar(r#"SELECT "ownerId" FROM "Seller" WHERE "id" = $1"#)
            .bind(seller)
            .fetch_optional(&mut **tx)
            .await?
            .flatten();
    }
    // The report may outlive the account.
    let known: Option<Uuid> = sqlx::query_scalar(r#"SELECT "id" FROM "Profile" WHERE "id" = $1"#)
        .bind(subject)
        .fetch_optional(&mut **tx)
        .await?;
    let Some(subject) = known else {
        return Ok(None);
    };
    let meta = EventMeta {
        reason: Some(&format!("report:{}", report.id)),
        actor_id: None,
        report_id: Some(&report.id),
    };
    let kind = EventKind::ReportConfirmed.as_str();
    insert_event(&mut **tx, subject, kind, delta, meta).await?;
    Ok(Some(ReportCharge::Account(subject)))
}

/// A guest has no ledger, so the storefront's own score and its listings' copy move together.
async fn dock_guest(
    conn: &mut PgConnection,
    seller: &str,
    score: i32,
    delta: i32,
) -> Result<(), DbError> {
    let score = score.saturating_add(delta).clamp(0, MAX);
    let tier = if score < BASE_SCORE {
        TrustTier::Restricted
    } else {
        TrustTier::Standard
    };
    let written =
        sqlx::query(r#"UPDATE "Seller" SET "trustScore" = $2, "trustTier" = $3 WHERE "id" = $1"#)
            .bind(seller)
            .bind(score)
            .bind(tier.as_str())
            .execute(&mut *conn)
            .await?;
    found(written.rows_affected())?;
    cascade_seller_trust_score(conn, seller, score).await?;
    Ok(())
}

/// The score and the ranking a charge leads to, once it is saved. If this fails the nightly job does it.
pub async fn land_report_charge(
    db: &Db,
    charge: &ReportCharge,
) -> Result<Option<Recomputed>, Error> {
    match charge {
        ReportCharge::Account(id) => recompute_trust(db, *id, false).await,
        ReportCharge::Guest(seller) => {
            recompute_rank_score_for_seller(db, seller).await;
            Ok(None)
        }
    }
}

/// Moves the points of a storefront: through its owner's ledger, or for a guest on the storefront itself.
pub async fn penalize_seller(
    db: &Db,
    seller_id: &str,
    delta: i32,
    reason: Option<&str>,
    report_id: Option<&str>,
) -> Result<(), Error> {
    let seller: Option<(Option<Uuid>, i32)> =
        sqlx::query_as(r#"SELECT "ownerId", "trustScore" FROM "Seller" WHERE "id" = $1"#)
            .bind(seller_id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    let Some((owner, score)) = seller else {
        return Ok(());
    };
    if let Some(owner) = owner {
        let meta = EventMeta {
            reason,
            actor_id: None,
            report_id,
        };
        apply_trust_event(db, owner, EventKind::ReportConfirmed, delta, meta).await?;
        return Ok(());
    }
    let seller = seller_id.to_owned();
    db.transaction(move |tx| Box::pin(async move { dock_guest(tx, &seller, score, delta).await }))
        .await?;
    recompute_rank_score_for_seller(db, seller_id).await;
    Ok(())
}

/// Why a charge is taken back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    AppealWon,
    Overturned,
}

impl Why {
    fn as_str(self) -> &'static str {
        match self {
            Self::AppealWon => "appeal_won",
            Self::Overturned => "overturned",
        }
    }
}

/// Writes into the ledger that the charges of these reports are taken back, and returns everybody they had charged. The reports must be
/// resolved as no violation already.
///
/// The ledger must say it, because a report goes with its listing and the charge would count again. One marker for a charge: a report
/// confirmed anew after its marker gets another.
pub async fn record_charge_reversals(
    conn: &mut Tx<'_>,
    reports: &[ChargeTarget],
    why: Why,
) -> Result<Vec<Uuid>, DbError> {
    if reports.is_empty() {
        return Ok(Vec::new());
    }
    let sellers = reports.iter().map(|r| r.target_seller_id.as_deref());
    let charges: Vec<(Uuid, String, bool)> = sqlx::query_as(
        r#"SELECT e."subjectProfileId", e."reportId",
             coalesce(max(e."createdAt") FILTER (WHERE e."type" = 'report_confirmed')
                      > max(e."createdAt") FILTER (WHERE e."type" = 'report_dismissed'), true)
           FROM "TrustEvent" e
           WHERE (e."subjectProfileId" = ANY($1)
                  OR e."subjectProfileId" IN (SELECT s."ownerId" FROM "Seller" s WHERE s."id" = ANY($2)))
             AND e."reportId" = ANY($3)
             AND (e."type" = 'report_confirmed' OR (e."type" = 'report_dismissed' AND starts_with(e."reason", $4)))
           GROUP BY e."subjectProfileId", e."reportId"
           HAVING bool_or(e."type" = 'report_confirmed')
           ORDER BY min(e."createdAt"), e."subjectProfileId", e."reportId""#,
    )
    .bind(accounts(reports))
    .bind(sellers.flatten().collect::<Vec<_>>())
    .bind(ids(reports))
    .bind(CHARGE_REVERSAL_PREFIX)
    .fetch_all(&mut **conn)
    .await?;
    let reason = format!("{CHARGE_REVERSAL_PREFIX}{}", why.as_str());
    let mut charged: Vec<Uuid> = Vec::new();
    for (subject, report, stands) in &charges {
        if *stands {
            let meta = EventMeta {
                reason: Some(&reason),
                actor_id: None,
                report_id: Some(report),
            };
            insert_event(&mut **conn, *subject, "report_dismissed", 0, meta).await?;
        }
        if !charged.contains(subject) {
            charged.push(*subject);
        }
    }
    Ok(charged)
}

fn accounts(reports: &[ChargeTarget]) -> Vec<Uuid> {
    reports.iter().filter_map(|r| r.target_profile_id).collect()
}

fn ids(reports: &[ChargeTarget]) -> Vec<&str> {
    reports.iter().map(|r| r.id.as_str()).collect()
}

/// Which of these reports ever charged the one they are about.
pub async fn charged_report_ids(
    db: &Db,
    reports: &[ChargeTarget],
) -> Result<HashSet<String>, DbError> {
    if reports.is_empty() {
        return Ok(HashSet::new());
    }
    let sellers = reports
        .iter()
        .filter(|r| r.target_profile_id.is_none())
        .filter_map(|r| r.target_seller_id.as_deref());
    let rows: Vec<String> = sqlx::query_scalar(
        r#"SELECT DISTINCT e."reportId" FROM "TrustEvent" e
           WHERE (e."subjectProfileId" = ANY($1)
                  OR e."subjectProfileId" IN (SELECT s."ownerId" FROM "Seller" s WHERE s."id" = ANY($2)))
             AND e."reportId" = ANY($3) AND e."type" = 'report_confirmed'"#,
    )
    .bind(accounts(reports))
    .bind(sellers.collect::<Vec<_>>())
    .bind(ids(reports))
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct AppealedRow {
    id: String,
    target_profile_id: Option<Uuid>,
    target_seller_id: Option<String>,
    status: String,
    resolved_by: Option<String>,
}

/// Gives back what these reports took, where an appeal was won, and settles trust and enforcement at once instead of at night. Without the
/// daily cap: getting back what a wrong decision took is not earning.
///
/// Returns how many profiles that were. `held` grows by those of their listings that stay hidden because the identity gate holds them, also
/// when it fails half way: the caller goes on after a failure. ⚠️ The listing a report was about is not published again: only an admin can
/// tell whether something else hid it too.
pub async fn settle_report_charges(
    cx: &Cx,
    report_ids: &[String],
    held: &mut u64,
) -> Result<usize, Error> {
    let db = &cx.db;
    if report_ids.is_empty() {
        return Ok(0);
    }
    let appealed: Vec<AppealedRow> = sqlx::query_as(
        r#"SELECT "id", "targetProfileId", "targetSellerId", "status", "resolvedBy" FROM "Report"
           WHERE "id" = ANY($1) AND "appealedAt" IS NOT NULL ORDER BY "id""#,
    )
    .bind(report_ids)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    let won: Vec<ChargeTarget> = appealed
        .into_iter()
        .filter(|r| report_clears_charge(Some((&r.status, r.resolved_by.as_deref()))))
        .map(|r| ChargeTarget {
            id: r.id,
            target_profile_id: r.target_profile_id,
            target_seller_id: r.target_seller_id,
        })
        .collect();
    if won.is_empty() {
        return Ok(0);
    }
    let charged = db
        .transaction(move |tx| {
            Box::pin(async move { record_charge_reversals(tx, &won, Why::AppealWon).await })
        })
        .await?;
    for profile in &charged {
        if let Some(done) = recompute_trust(db, *profile, true).await? {
            *held += sync(cx, *profile, &done).await;
        }
    }
    Ok(charged.len())
}

async fn sync(cx: &Cx, profile: Uuid, done: &Recomputed) -> u64 {
    let opts = SyncOpts {
        persisted_score: Some(done.score),
        ..SyncOpts::default()
    };
    sync_enforcement(cx, profile, &done.breakdown, opts)
        .await
        .parked
}

/// It shares a minute with the other nightly work. What is left comes another night.
const MAINTENANCE_LIMIT: Duration = Duration::from_secs(40);
/// Half the connections of the pool; each recompute uses one at a time.
const MAINTENANCE_AT_ONCE: usize = 4;

/// Every night: what only time changes, for every profile with a storefront and every restricted one. Returns (recomputed, found).
pub async fn run_trust_maintenance(cx: &Cx) -> Result<(u32, u32), DbError> {
    maintenance(cx, MAINTENANCE_LIMIT).await
}

async fn maintenance(cx: &Cx, limit: Duration) -> Result<(u32, u32), DbError> {
    let db = &cx.db;
    let started = Instant::now();
    // First, so that the recompute below decides anew about a grace that has ended.
    expire_enforcement(cx).await;
    // In random order, so that a night too short for all of them does not leave out the same ones again.
    let ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT t."id" FROM (
             (SELECT "ownerId" AS "id" FROM "Seller" WHERE "ownerId" IS NOT NULL LIMIT 5000)
             UNION (SELECT "id" FROM "Profile" WHERE "trustTier" = 'restricted' LIMIT 2000)
           ) t ORDER BY random()"#,
    )
    .fetch_all(db)
    .await?;
    let found = count_u32(ids.len());
    let mut recomputed = 0;
    let mut running = JoinSet::new();
    for id in ids {
        if started.elapsed() > limit || db.is_stopping() {
            break;
        }
        if running.len() >= MAINTENANCE_AT_ONCE {
            recomputed += ended(running.join_next().await);
        }
        let cx = cx.clone();
        running.spawn(async move { maintain(&cx, id).await });
    }
    while !running.is_empty() {
        recomputed += ended(running.join_next().await);
    }
    Ok((recomputed, found))
}

fn ended(task: Option<Result<bool, JoinError>>) -> u32 {
    match task {
        Some(Ok(done)) => u32::from(done),
        Some(Err(error)) => {
            tracing::error!(%error, "[trust] daily recompute failed");
            0
        }
        None => 0,
    }
}

async fn maintain(cx: &Cx, id: Uuid) -> bool {
    match recompute_trust(&cx.db, id, false).await {
        Ok(Some(done)) => {
            sync(cx, id, &done).await;
            // Only a note for the admins: a sudden rise is most often a good week.
            if velocity_spike(&done.breakdown.inputs.velocity) {
                flag_for_review(&cx.db, id, FlagReason::VelocityReview, false).await;
            }
            true
        }
        Ok(None) => true,
        Err(error) => {
            tracing::error!(profile = %id, %error, "[trust] daily recompute failed");
            false
        }
    }
}

#[cfg(test)]
#[path = "trust_tests.rs"]
mod tests;
