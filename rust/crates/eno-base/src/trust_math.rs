//! `src/lib/trust-math.ts`: the formulas of the trust score. No database and no clock: callers pass ages in days.
//!
//! Sums depend on the order of the floats, so every function adds in the order it is given. A NaN stays a NaN as in JavaScript, except in
//! [`compose_score`], whose answer is a whole number.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use js_compat::number::round;

pub const DAY_MS: i64 = 86_400_000;

/// Where every account starts.
pub const BASE: i32 = 60;
pub const MAX: i32 = 150;

pub const V_PHONE: i32 = 10;
/// A live verified identity.
pub const V_KYC: i32 = 10;
pub const V_AGE: i32 = 5;
pub const V_AGE_DAYS: f64 = 90.0;

pub const REVIEW_PRIOR_MEAN: f64 = 4.6;
pub const REVIEW_PRIOR_WEIGHT: f64 = 5.0;
pub const REVIEW_MAX: f64 = 25.0;
pub const REVIEW_FLOOR: f64 = 3.5;
pub const REVIEW_SPAN: f64 = 1.5;
pub const REVIEW_SATURATION: f64 = 5.0;
pub const REVIEW_PAIR_DEDUP_DAYS: i64 = 90;

pub const RESPONSE_MAX: f64 = 10.0;
pub const WILSON_Z: f64 = 1.28;
pub const RESPONSE_WINDOW_DAYS: i64 = 90;

pub const FRESH_MAX: f64 = 5.0;
pub const FRESH_DAYS: i64 = 14;

pub const TRACK_MAX: f64 = 25.0;
pub const TRACK_LOG_COEF: f64 = 12.0;
pub const TRACK_WINDOW_DAYS: i64 = 365;

pub const CONDUCT_MAX: f64 = 90.0;
/// A confirmed scam never fully disappears.
pub const SCAM_FLOOR: f64 = 0.4;
/// An admin may release a scam hold no sooner than this after the charge was confirmed.
pub const SCAM_RELEASE_MIN_DAYS: i64 = 14;
/// A confirmed report the seller fixed counts at half weight.
pub const REMEDIATION_FACTOR: f64 = 0.5;
pub const MANUAL_HALF_LIFE_DAYS: f64 = 365.0;

pub const CRED_FULL: f64 = 1.0;
/// Also the weight of an author who cannot be read.
pub const CRED_DEFAULT: f64 = 0.6;
pub const CRED_LOW: f64 = 0.25;
pub const CRED_FULL_TRUST: i32 = 85;
pub const CRED_FULL_AGE_DAYS: f64 = 180.0;
pub const CRED_DEFAULT_AGE_DAYS: f64 = 30.0;
pub const CRED_STRIKE_FACTOR: f64 = 0.5;
pub const CRED_FLOOR: f64 = 0.1;

/// The most a score rises in 24 hours, the identity's own step apart.
pub const DAILY_POSITIVE_CAP: i32 = 6;

pub const TRUSTED_SCORE: i32 = 85;
pub const TRUSTED_TX: u32 = 3;
pub const TRUSTED_AGE_DAYS: f64 = 60.0;
pub const TRUSTED_ALT_REVIEWS: u32 = 3;
pub const TRUSTED_CLEAN_DAYS: i64 = 90;
pub const EXCEPTIONAL_SCORE: i32 = 110;
pub const EXCEPTIONAL_TX: u32 = 10;
pub const EXCEPTIONAL_REVIEWS: u32 = 5;
pub const EXCEPTIONAL_CLEAN_DAYS: i64 = 180;
pub const EXCEPTIONAL_WILSON: f64 = 0.85;
pub const DEMOTE_RATE: f64 = 0.02;
pub const DEMOTE_MIN_REPORTERS: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustTier {
    Restricted,
    Standard,
    Trusted,
    Exceptional,
}

impl TrustTier {
    /// The word stored and sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Restricted => "restricted",
            Self::Standard => "standard",
            Self::Trusted => "trusted",
            Self::Exceptional => "exceptional",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportSeverity {
    Minor,
    Moderate,
    Severe,
}

impl ReportSeverity {
    /// The word stored and sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minor => "minor",
            Self::Moderate => "moderate",
            Self::Severe => "severe",
        }
    }

    /// `None` for any other word: the caller refuses that profile, it never guesses a weight.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        [Self::Minor, Self::Moderate, Self::Severe]
            .into_iter()
            .find(|severity| severity.as_str() == word)
    }

    /// `TRUST.SEVERITY_WEIGHT`
    #[must_use]
    pub fn weight(self) -> i32 {
        match self {
            Self::Minor => 5,
            Self::Moderate => 18,
            Self::Severe => 45,
        }
    }

    /// `TRUST.DECAY_HALF_LIFE_DAYS`
    #[must_use]
    pub fn half_life_days(self) -> f64 {
        match self {
            Self::Minor => 45.0,
            Self::Moderate => 180.0,
            Self::Severe => 365.0,
        }
    }
}

/// `Math.max(floor, n)`; `f64::max` would drop a NaN.
fn at_least(floor: f64, n: f64) -> f64 {
    if n <= floor { floor } else { n }
}

/// `Math.min(limit, n)`; `f64::min` would drop a NaN.
fn at_most(limit: f64, n: f64) -> f64 {
    if n >= limit { limit } else { n }
}

fn clamp01(n: f64) -> f64 {
    at_most(1.0, at_least(0.0, n))
}

/// `Math.pow(2, -max(0, days) / half_life)`. Bun answers `2 ** -0.5` with `1 / sqrt(2)`, one bit below the C library.
fn halved(days: f64, half_life: f64) -> f64 {
    let exponent = -at_least(0.0, days) / half_life;
    if exponent == -0.5 {
        1.0 / 2_f64.sqrt()
    } else {
        2_f64.powf(exponent)
    }
}

/// The mean pulled toward the platform's own by [`REVIEW_PRIOR_WEIGHT`] phantom votes.
#[must_use]
pub fn bayesian_rating(weighted_sum: f64, weight_n: f64) -> f64 {
    (REVIEW_PRIOR_WEIGHT * REVIEW_PRIOR_MEAN + weighted_sum) / (REVIEW_PRIOR_WEIGHT + weight_n)
}

/// 0 to 25 from (rating, weight) pairs.
#[must_use]
pub fn review_score(reviews: &[(f64, f64)]) -> f64 {
    let (mut weighted_sum, mut weight_n) = (0.0, 0.0);
    for (rating, weight) in reviews {
        weighted_sum += weight * rating;
        weight_n += weight;
    }
    if weight_n <= 0.0 {
        return 0.0;
    }
    let quality = clamp01((bayesian_rating(weighted_sum, weight_n) - REVIEW_FLOOR) / REVIEW_SPAN);
    let volume = at_most(1.0, weight_n / REVIEW_SATURATION);
    REVIEW_MAX * quality * volume
}

/// The rate is at least this, at about 80% confidence. No evidence is 0.
#[must_use]
pub fn wilson_lower_bound(successes: f64, n: f64) -> f64 {
    if n <= 0.0 {
        return 0.0;
    }
    let p = clamp01(successes / n);
    let z2 = WILSON_Z * WILSON_Z;
    let denom = 1.0 + z2 / n;
    let center = p + z2 / (2.0 * n);
    let margin = WILSON_Z * ((p * (1.0 - p)) / n + z2 / (4.0 * n * n)).sqrt();
    at_least(0.0, (center - margin) / denom)
}

/// 0 to 10.
#[must_use]
pub fn response_score(wilson: f64) -> f64 {
    RESPONSE_MAX * clamp01(wilson)
}

/// 0 to 5: the share of active listings confirmed lately. A shop with none active is not punished.
#[must_use]
pub fn freshness_score(fresh_active: i64, total_active: i64) -> f64 {
    if total_active <= 0 {
        return FRESH_MAX;
    }
    FRESH_MAX * clamp01(fresh_active as f64 / total_active as f64)
}

/// 0 to 25.
#[must_use]
pub fn verification_score(phone: bool, kyc: bool, age_days: f64) -> f64 {
    let phone = if phone { V_PHONE } else { 0 };
    let kyc = if kyc { V_KYC } else { 0 };
    let age = if age_days >= V_AGE_DAYS { V_AGE } else { 0 };
    f64::from(phone + kyc + age)
}

/// 0 to 25, by the logarithm of the sales of a year.
#[must_use]
pub fn track_record_score(tx365: f64) -> f64 {
    at_most(
        TRACK_MAX,
        TRACK_LOG_COEF * (1.0 + at_least(0.0, tx365)).log10(),
    )
}

/// How much an author's reviews and reports count: 0.1 to 1.
#[must_use]
pub fn credibility_weight(trust_score: i32, age_days: f64, strikes: i32, kyc: bool) -> f64 {
    let base = if trust_score >= CRED_FULL_TRUST && (kyc || age_days >= CRED_FULL_AGE_DAYS) {
        CRED_FULL
    } else if age_days >= CRED_DEFAULT_AGE_DAYS && strikes == 0 {
        CRED_DEFAULT
    } else {
        CRED_LOW
    };
    at_least(
        CRED_FLOOR,
        base * CRED_STRIKE_FACTOR.powf(f64::from(strikes.max(0))),
    )
}

/// What is left of a charge. A severe one stays whole until its dues are paid; nothing pays them today, so callers pass `None`.
#[must_use]
pub fn decay_factor(
    severity: ReportSeverity,
    age_days: f64,
    days_since_dues_paid: Option<f64>,
) -> f64 {
    let half_life = severity.half_life_days();
    if severity != ReportSeverity::Severe {
        return halved(age_days, half_life);
    }
    days_since_dues_paid.map_or(1.0, |days| at_least(SCAM_FLOOR, halved(days, half_life)))
}

#[derive(Clone, Debug)]
pub struct ConductItem {
    pub severity: ReportSeverity,
    /// The reporter's [`credibility_weight`], times [`REMEDIATION_FACTOR`] when the seller put it right: nothing here applies that factor.
    pub credibility: f64,
    /// Days since the report was confirmed.
    pub age_days: f64,
    pub days_since_dues_paid: Option<f64>,
}

/// 0 to 90, over the confirmed reports.
#[must_use]
pub fn conduct_penalty(items: &[ConductItem]) -> f64 {
    let mut sum = 0.0;
    for item in items {
        sum += f64::from(item.severity.weight())
            * item.credibility
            * decay_factor(item.severity, item.age_days, item.days_since_dues_paid);
    }
    at_most(CONDUCT_MAX, sum)
}

/// The admins' own adjustments, decayed: (delta, age in days) pairs.
#[must_use]
pub fn manual_adjust_sum(items: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for (delta, age_days) in items {
        sum += delta * halved(*age_days, MANUAL_HALF_LIFE_DAYS);
    }
    sum
}

/// 0 to 150: `60 + V + Q + T - C + M`, a half rounded up. A NaN, which no typed input can produce, is 0.
#[must_use]
pub fn compose_score(v: f64, q: f64, t: f64, c: f64, m: f64) -> i32 {
    let raw = f64::from(BASE) + v + q + t - c + m;
    round(at_most(f64::from(MAX), at_least(0.0, raw))) as i32
}

/// (score to store, rise granted). A fall is never capped.
#[must_use]
pub fn apply_daily_cap(current: i32, target: i32, lifted_24h: i64) -> (i32, i32) {
    if target <= current {
        return (target, 0);
    }
    let lifted = i32::try_from(lifted_24h.max(0)).unwrap_or(i32::MAX);
    let allowance = (DAILY_POSITIVE_CAP - lifted).max(0);
    let score = target.min(current.saturating_add(allowance));
    (score, score - current)
}

/// The `TrustEvent` that says whether the stored score carries the identity's step: bookkeeping for the cap, never an input of the score.
pub const IDENTITY_GATE_EVENT: &str = "identity_gate";
pub const IDENTITY_GATE_ON: &str = "identity_on";
pub const IDENTITY_GATE_OFF: &str = "identity_off";

/// One `TrustEvent`; `kind` is its `type`.
#[derive(Clone, Debug)]
pub struct LedgerRow<'a> {
    pub kind: &'a str,
    pub reason: Option<&'a str>,
    pub created_at_ms: i64,
}

/// Whether the latest identity marker is on. Of two in one millisecond the later row counts.
#[must_use]
pub fn identity_gate_counted(rows: &[LedgerRow<'_>]) -> bool {
    rows.iter()
        .filter(|row| row.kind == IDENTITY_GATE_EVENT)
        .max_by_key(|row| row.created_at_ms)
        .is_some_and(|row| row.reason == Some(IDENTITY_GATE_ON))
}

/// The stored score without the identity's step: what the cap measures from.
#[must_use]
pub fn identity_cap_base(cached: i32, counted: bool, worth: i32) -> i32 {
    if counted {
        cached.saturating_sub(worth).max(0)
    } else {
        cached
    }
}

/// The confirmed reports of one window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReportWindow {
    pub count: u32,
    pub distinct_reporters: u32,
    /// The severe ones.
    pub scams: u32,
}

/// Any scam, or more than 2% of the sales reported by at least two people: one hostile buyer never sinks a seller.
#[must_use]
pub fn reports_demote(window: &ReportWindow, transactions: u32) -> bool {
    if window.scams > 0 {
        return true;
    }
    let rate = f64::from(window.count) / f64::from(transactions.max(1));
    window.distinct_reporters >= DEMOTE_MIN_REPORTERS && rate > DEMOTE_RATE
}

#[derive(Clone, Debug)]
pub struct TierInputs {
    pub score: i32,
    pub transactions365: u32,
    pub account_age_days: f64,
    pub distinct_buyer_reviews: u32,
    /// [`wilson_lower_bound`] of the replies within 24 hours.
    pub response_wilson: f64,
    pub reports90: ReportWindow,
    pub reports180: ReportWindow,
    /// A confirmed scam no human has released.
    pub has_scam_hold: bool,
}

#[must_use]
pub fn tier_for(i: &TierInputs) -> TrustTier {
    if i.score < BASE || i.has_scam_hold {
        return TrustTier::Restricted;
    }
    if i.score >= EXCEPTIONAL_SCORE
        && i.transactions365 >= EXCEPTIONAL_TX
        && i.distinct_buyer_reviews >= EXCEPTIONAL_REVIEWS
        && i.response_wilson >= EXCEPTIONAL_WILSON
        && !reports_demote(&i.reports180, i.transactions365)
    {
        return TrustTier::Exceptional;
    }
    if i.score >= TRUSTED_SCORE
        && i.transactions365 >= TRUSTED_TX
        && (i.account_age_days >= TRUSTED_AGE_DAYS
            || i.distinct_buyer_reviews >= TRUSTED_ALT_REVIEWS)
        && !reports_demote(&i.reports90, i.transactions365)
    {
        return TrustTier::Trusted;
    }
    TrustTier::Standard
}

/// One review per author in 90 days, counted from the last one kept. Authors stay in the order they first appear, each one's oldest first.
#[must_use]
pub fn dedupe_review_pairs<T>(
    reviews: Vec<T>,
    author: impl Fn(&T) -> &str,
    at_ms: impl Fn(&T) -> i64,
) -> Vec<T> {
    let mut by_author: IndexMap<String, Vec<T>> = IndexMap::new();
    for review in reviews {
        let key = author(&review).to_owned();
        by_author.entry(key).or_default().push(review);
    }
    let mut kept = Vec::new();
    for mut list in by_author.into_values() {
        list.sort_by_key(|review| at_ms(review));
        let mut last: Option<i64> = None;
        for review in list {
            let at = at_ms(&review);
            if last.is_none_or(|last| at.saturating_sub(last) >= REVIEW_PAIR_DEDUP_DAYS * DAY_MS) {
                last = Some(at);
                kept.push(review);
            }
        }
    }
    kept
}

/// The severity of a charge whose report is gone, from the points it took.
#[must_use]
pub fn severity_from_delta(delta: f64) -> ReportSeverity {
    let points = delta.abs();
    if points >= 25.0 {
        ReportSeverity::Severe
    } else if points >= 10.0 {
        ReportSeverity::Moderate
    } else {
        ReportSeverity::Minor
    }
}

/// Decided, and not a violation. `open` is left out on purpose: a charge keeps counting while its appeal is pending.
pub const REPORT_NOT_CONFIRMED_STATUSES: [&str; 3] = ["overturned", "dismissed", "abusive"];

/// `Report.resolvedBy` of a reporter's own withdrawal.
pub const REPORT_WITHDRAWN_BY_REPORTER: &str = "withdrawn-by-reporter";

/// `Report.resolvedBy` of a case closed by removing the listing, before the admin's email. A label for staff: such a case charged nobody.
pub const REPORT_CLOSED_BY_REMOVAL_PREFIX: &str = "listing-removed:";

#[must_use]
pub fn removal_closed_by(admin: &str) -> String {
    format!("{REPORT_CLOSED_BY_REMOVAL_PREFIX}{admin}")
}

/// Whether a report's (status, `resolvedBy`) cancels its charge. A reporter's withdrawal never does.
#[must_use]
pub fn report_clears_charge(standing: Option<(&str, Option<&str>)>) -> bool {
    standing.is_some_and(|(status, resolved_by)| {
        REPORT_NOT_CONFIRMED_STATUSES.contains(&status)
            && resolved_by != Some(REPORT_WITHDRAWN_BY_REPORTER)
    })
}

/// Starts the reason of the `report_dismissed` event that reverses a charge.
pub const CHARGE_REVERSAL_PREFIX: &str = "reversed:";

/// Starts the reason of the `manual_adjust` event by which an admin releases a scam hold; the charge key follows.
pub const SCAM_RELEASE_PREFIX: &str = "scam_release:";

/// The report's id, or the event's own for an old charge without a report.
#[must_use]
pub fn scam_charge_key(event_id: &str, report_id: Option<&str>) -> String {
    report_id.map_or_else(|| format!("event:{event_id}"), str::to_owned)
}

/// The latest release of each charge key.
#[must_use]
pub fn scam_release_markers(rows: &[LedgerRow<'_>]) -> HashMap<String, i64> {
    let mut markers = HashMap::new();
    for row in rows.iter().filter(|row| row.kind == "manual_adjust") {
        let key = row
            .reason
            .and_then(|reason| reason.strip_prefix(SCAM_RELEASE_PREFIX));
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            let latest = markers.entry(key.to_owned()).or_insert(0);
            *latest = row.created_at_ms.max(*latest);
        }
    }
    markers
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScamStage {
    /// No human has released it: listings pulled, posting blocked.
    Held,
    /// The hold is over; the charge keeps its weight.
    Released,
}

impl ScamStage {
    /// The word sent.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Held => "held",
            Self::Released => "released",
        }
    }
}

/// A release only counts for a charge confirmed before it. Sales never end a hold.
#[must_use]
pub fn scam_stage(confirmed_ms: i64, released_ms: Option<i64>) -> ScamStage {
    if released_ms.is_some_and(|released| released >= confirmed_ms) {
        ScamStage::Released
    } else {
        ScamStage::Held
    }
}

/// One severe charge that still stands.
#[derive(Clone, Debug)]
pub struct ScamCharge {
    pub key: String,
    pub report_id: Option<String>,
    pub confirmed_at_ms: i64,
    pub stage: ScamStage,
}

/// When an admin may release charges confirmed at these times. `None` without any: the `-Infinity` of TypeScript, always in the past.
#[must_use]
pub fn scam_release_eligible_at_ms(confirmed: &[i64]) -> Option<i64> {
    confirmed
        .iter()
        .max()
        .map(|latest| latest.saturating_add(SCAM_RELEASE_MIN_DAYS * DAY_MS))
}

/// The confirmations that still count, oldest first: not cleared by the report itself, not reversed at or after their own time, and one per
/// report, the earliest. `clears` is [`report_clears_charge`] of that report. Events without a report always count.
#[must_use]
pub fn standing_conduct_events<E>(
    mut events: Vec<E>,
    report_id: impl Fn(&E) -> Option<&str>,
    at_ms: impl Fn(&E) -> i64,
    clears: impl Fn(&str) -> bool,
    reversed_at_ms: impl Fn(&str) -> Option<i64>,
) -> Vec<E> {
    events.sort_by_key(|event| at_ms(event));
    let mut seen = HashSet::new();
    events.retain(|event| {
        let Some(id) = report_id(event).filter(|id| !id.is_empty()) else {
            return true;
        };
        !clears(id)
            && reversed_at_ms(id).is_none_or(|reversed| reversed < at_ms(event))
            && seen.insert(id.to_owned())
    });
    events
}

/// When a sold listing sold. `updatedAt` is only the fallback, since any write moves it.
#[must_use]
pub fn sale_time_ms(sold_at_ms: Option<i64>, updated_at_ms: i64) -> i64 {
    sold_at_ms.unwrap_or(updated_at_ms)
}

/// The score and tier of a storefront without an account.
pub const GUEST_SELLER_TRUST: (i32, TrustTier) = (BASE, TrustTier::Standard);

#[cfg(test)]
#[path = "trust_math_tests.rs"]
mod tests;
