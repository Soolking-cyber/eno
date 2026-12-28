//! `src/lib/enforcement-machine.ts`; unit `shared:lib#13`, note `shared-lib-13.md`.
//!
//! The enforcement ladder without its database: what the system derives from a trust breakdown, and what it may then do. All times are
//! milliseconds since 1970, and the caller says what time it is.

use serde::{Deserialize, Serialize};

use crate::trust_math::{DAY_MS, ReportWindow, reports_demote};

const HOUR_MS: i64 = 3_600_000;

/// In order of severity, which is also the order of `<`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnforcementState {
    GoodStanding,
    Warned,
    Throttled,
    Held,
    Suspended,
}

/// `ENFORCEMENT_STATES`
pub const ENFORCEMENT_STATES: [EnforcementState; 5] = [
    EnforcementState::GoodStanding,
    EnforcementState::Warned,
    EnforcementState::Throttled,
    EnforcementState::Held,
    EnforcementState::Suspended,
];

impl EnforcementState {
    /// As stored in `Profile.enforcementState` and sent to the browser.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GoodStanding => "good_standing",
            Self::Warned => "warned",
            Self::Throttled => "throttled",
            Self::Held => "held",
            Self::Suspended => "suspended",
        }
    }

    /// `ENFORCEMENT_SEVERITY`
    pub fn severity(self) -> u8 {
        match self {
            Self::GoodStanding => 0,
            Self::Warned => 1,
            Self::Throttled => 2,
            Self::Held => 3,
            Self::Suspended => 4,
        }
    }
}

/// `ENFORCEMENT_REASON`: what `EnforcementAction.reason` holds. The browser has the words.
pub mod enforcement_reason {
    /// A confirmed scam that no person has released. The system may lift it: only a person's marker in the ledger clears the derived hold.
    pub const SCAM_HOLD: &str = "scam_hold";
    pub const CONDUCT_RESTRICTED: &str = "conduct_restricted";
    pub const CONDUCT_WARNING: &str = "conduct_warning";
    /// 72 hours of notice for a seller long in good standing.
    pub const INSURANCE_GRACE: &str = "insurance_grace";
    pub const ADMIN_MANUAL: &str = "admin_manual";
    /// The verified phone is that of a suspended account. A person decides: families share numbers.
    pub const BAN_EVASION_REVIEW: &str = "ban_evasion_review";
    pub const BAN_EVASION_EMAIL: &str = "ban_evasion_email";
    pub const VELOCITY_REVIEW: &str = "velocity_review";
    /// Buyers said that confirmed deals did not happen.
    pub const DEAL_DECLINES: &str = "deal_declines";
}
use enforcement_reason as reason;

/// Silent notes for an admin, no step of the ladder. Every query about the ladder leaves these reasons out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlagReason {
    VelocityReview,
    BanEvasionEmail,
    DealDeclines,
}

impl FlagReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VelocityReview => reason::VELOCITY_REVIEW,
            Self::BanEvasionEmail => reason::BAN_EVASION_EMAIL,
            Self::DealDeclines => reason::DEAL_DECLINES,
        }
    }
}

/// `FLAG_REASONS`, as the queries bind them.
pub const FLAG_REASONS: [&str; 3] = [
    FlagReason::VelocityReview.as_str(),
    FlagReason::BanEvasionEmail.as_str(),
    FlagReason::DealDeclines.as_str(),
];

/// `HUMAN_ONLY_REASONS`: only a person ends these, even where the system began them. It may still go above them.
pub const HUMAN_ONLY_REASONS: [&str; 2] = [reason::BAN_EVASION_REVIEW, reason::ADMIN_MANUAL];

/// `ENFORCEMENT.WARN_EXPIRES_DAYS`
pub const WARN_EXPIRES_DAYS: i64 = 30;
/// `ENFORCEMENT.INSURANCE_GRACE_HOURS`
pub const INSURANCE_GRACE_HOURS: i64 = 72;
/// `ENFORCEMENT.INSURANCE_MIN_GOOD_DAYS`
pub const INSURANCE_MIN_GOOD_DAYS: i64 = 180;
/// `ENFORCEMENT.GRACE_REUSE_DAYS`: one grace for each episode.
pub const GRACE_REUSE_DAYS: i64 = 30;
/// `ENFORCEMENT.RESTRICTED_SCORE`
pub const RESTRICTED_SCORE: i32 = 60;
/// `ENFORCEMENT.PROBATION`: caps for a new account.
pub mod probation {
    pub const MIN_ACCOUNT_AGE_DAYS: f64 = 30.0;
    pub const MIN_TRANSACTIONS: i64 = 3;
    pub const MAX_ACTIVE_LISTINGS: i64 = 30;
    pub const MAX_NEW_CONVERSATIONS_PER_DAY: i64 = 15;
}
/// `ENFORCEMENT.SCAM_RELEASED`: the cap while a released charge still stands.
pub mod scam_released {
    pub const MAX_ACTIVE_LISTINGS: i64 = 10;
}
/// `VELOCITY`
pub mod velocity {
    pub const REVIEWS_24H_MIN: f64 = 5.0;
    pub const TX_24H_MIN: f64 = 8.0;
    pub const SPIKE_FACTOR: f64 = 3.0;
    pub const WINDOW_DAYS: i64 = 30;
}
/// `REPORTER_LADDER`
pub mod reporter_ladder {
    pub const PRESCREEN_STRIKES: i32 = 2;
    pub const BLOCKED_STRIKES: i32 = 3;
}

/// What `apply_enforcement` carries out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnforcementDecision {
    pub state: EnforcementState,
    pub reason: String,
    pub expires_at: Option<i64>,
}

impl EnforcementDecision {
    fn new(state: EnforcementState, reason: &str, expires_at: Option<i64>) -> Self {
        Self {
            state,
            reason: reason.to_owned(),
            expires_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemMove {
    pub decision: EnforcementDecision,
    pub decided_by: String,
    pub admin_note: Option<String>,
    /// The move puts a person's superseded action back in force; its old row is then retired.
    pub reinstates_floor: bool,
}

/// `EnforcementInputs`, from the trust breakdown.
#[derive(Clone, Debug)]
pub struct Inputs {
    /// The stored score, after the daily cap.
    pub score: i32,
    /// A confirmed scam that no person has released.
    pub has_scam_hold: bool,
    /// Above 0 while confirmed reports still count.
    pub conduct_penalty: f64,
    pub reports90: ReportWindow,
    pub transactions365: u32,
}

/// Reviews and deals of the last day and of the last 30 days, that day included.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VelocityInputs {
    pub reviews24h: f64,
    pub reviews30d: f64,
    pub tx24h: f64,
    pub tx30d: f64,
}

/// Where the account stands. Without an active action: `system` and no reason.
#[derive(Clone, Debug)]
pub struct Current<'a> {
    pub state: EnforcementState,
    pub decided_by: &'a str,
    pub reason: Option<&'a str>,
}

/// A person's action that a system escalation set aside. The system may come back down to it, never below.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HumanFloor {
    pub state: EnforcementState,
    pub reason: String,
    pub decided_by: String,
    pub admin_note: Option<String>,
    pub expires_at_ms: Option<i64>,
}

/// `normalizeEnforcementState`: a stored state; anything unknown is good standing.
pub fn normalize_state(v: Option<&str>) -> EnforcementState {
    ENFORCEMENT_STATES
        .into_iter()
        .find(|state| v == Some(state.as_str()))
        .unwrap_or(EnforcementState::GoodStanding)
}

pub fn is_flag_reason(reason: &str) -> bool {
    FLAG_REASONS.contains(&reason)
}

pub fn is_human_only_reason(reason: Option<&str>) -> bool {
    reason.is_some_and(|reason| HUMAN_ONLY_REASONS.contains(&reason))
}

/// An action the system may not end: an admin's, or one whose reason leaves it to a person.
pub fn is_human_protected(decided_by: &str, reason: Option<&str>) -> bool {
    decided_by != "system" || is_human_only_reason(reason)
}

/// The most severe floor still in force; of two equal ones the first.
pub fn strongest_floor(floors: &[HumanFloor], now_ms: i64) -> Option<&HumanFloor> {
    let in_force = |f: &&HumanFloor| f.expires_at_ms.is_none_or(|at| at > now_ms);
    floors
        .iter()
        .filter(in_force)
        .reduce(|best, f| if f.state > best.state { f } else { best })
}

/// Up is always allowed, even over an admin; down only from an action that no person has to end.
pub fn can_system_transition(current: &Current<'_>, derived: EnforcementState) -> bool {
    derived > current.state
        || (derived < current.state && !is_human_protected(current.decided_by, current.reason))
}

/// What the sync may do with the derived state. A way down stops at the floor and puts the person's own action back in force.
pub fn plan_system_move(
    c: &Current<'_>,
    eff: EnforcementDecision,
    floor: Option<&HumanFloor>,
) -> Option<SystemMove> {
    if let Some(floor) = floor.filter(|floor| eff.state <= floor.state) {
        return can_system_transition(c, floor.state).then(|| SystemMove {
            decision: EnforcementDecision::new(floor.state, &floor.reason, floor.expires_at_ms),
            decided_by: floor.decided_by.clone(),
            admin_note: floor.admin_note.clone(),
            reinstates_floor: true,
        });
    }
    can_system_transition(c, eff.state).then(|| SystemMove {
        decision: eff,
        decided_by: "system".to_owned(),
        admin_note: None,
        reinstates_floor: false,
    })
}

/// The state the trust breakdown asks for: held for a scam, throttled for a low score that reports caused, warned for the reports of
/// the last 90 days, else good standing.
pub fn derive_state(i: &Inputs, now_ms: i64) -> EnforcementDecision {
    derive_with(i, now_ms, reports_demote)
}

fn derive_with(
    i: &Inputs,
    now_ms: i64,
    demotes: impl FnOnce(&ReportWindow, u32) -> bool,
) -> EnforcementDecision {
    use EnforcementState::{GoodStanding, Held, Throttled, Warned};
    if i.has_scam_hold {
        return EnforcementDecision::new(Held, reason::SCAM_HOLD, None);
    }
    if i.score < RESTRICTED_SCORE && i.conduct_penalty > 0.0 {
        return EnforcementDecision::new(Throttled, reason::CONDUCT_RESTRICTED, None);
    }
    if demotes(&i.reports90, i.transactions365) {
        let until = now_ms + WARN_EXPIRES_DAYS * DAY_MS;
        return EnforcementDecision::new(Warned, reason::CONDUCT_WARNING, Some(until));
    }
    EnforcementDecision::new(GoodStanding, "good_standing", None)
}

/// 180 days of good standing without a break.
pub fn is_insured(good_standing_since_ms: Option<i64>, now_ms: i64) -> bool {
    good_standing_since_ms.is_some_and(|since| now_ms - since >= INSURANCE_MIN_GOOD_DAYS * DAY_MS)
}

#[derive(Clone, Copy, Debug)]
pub struct InsuranceContext {
    pub insured: bool,
    pub current_state: EnforcementState,
    pub grace_used_recently: bool,
}

fn is_mild(s: EnforcementState) -> bool {
    matches!(s, EnforcementState::Warned | EnforcementState::Throttled)
}

/// An insured seller in good standing gets 72 hours of notice before a warning or a throttle, once in each episode. Never before a hold.
pub fn apply_insurance(
    derived: EnforcementDecision,
    ctx: InsuranceContext,
    now_ms: i64,
) -> EnforcementDecision {
    let in_good_standing = ctx.current_state == EnforcementState::GoodStanding;
    if !ctx.insured || ctx.grace_used_recently || !in_good_standing || !is_mild(derived.state) {
        return derived;
    }
    EnforcementDecision::new(
        EnforcementState::Warned,
        reason::INSURANCE_GRACE,
        Some(now_ms + INSURANCE_GRACE_HOURS * HOUR_MS),
    )
}

/// The active action of the ladder, as far as `hold_for_grace` reads it.
#[derive(Clone, Copy, Debug)]
pub struct ActiveAction<'a> {
    pub reason: Option<&'a str>,
    pub expires_at_ms: Option<i64>,
}

/// A grace that still runs holds a warning or a throttle back.
pub fn hold_for_grace(
    active: Option<ActiveAction<'_>>,
    derived_state: EnforcementState,
    now_ms: i64,
) -> bool {
    active.is_some_and(|active| {
        active.reason == Some(reason::INSURANCE_GRACE)
            && active.expires_at_ms.is_some_and(|at| at > now_ms)
    }) && is_mild(derived_state)
}

/// A new account, until it is 30 days old or has 3 finished deals.
pub fn is_probation(account_age_days: f64, transactions: i64) -> bool {
    account_age_days < probation::MIN_ACCOUNT_AGE_DAYS && transactions < probation::MIN_TRANSACTIONS
}

pub fn blocks_posting(s: EnforcementState) -> bool {
    matches!(s, EnforcementState::Held | EnforcementState::Suspended)
}

/// Messages, offers, reviews and new conversations.
pub fn blocks_messaging(s: EnforcementState) -> bool {
    s == EnforcementState::Suspended
}

/// Whether an admin should look: a day with at least 5 reviews or 8 deals that is also above 3 times the daily average of 30 days.
pub fn velocity_spike(v: &VelocityInputs) -> bool {
    use velocity::{REVIEWS_24H_MIN, SPIKE_FACTOR, TX_24H_MIN, WINDOW_DAYS};
    let spikes = |day: f64, month: f64, min: f64| {
        day >= min && day > SPIKE_FACTOR * (month / WINDOW_DAYS as f64)
    };
    spikes(v.reviews24h, v.reviews30d, REVIEWS_24H_MIN) || spikes(v.tx24h, v.tx30d, TX_24H_MIN)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReporterStanding {
    Ok,
    /// Reports are taken, and read last.
    Prescreen,
    Blocked,
}

/// From `Profile.falseReportStrikes`.
pub fn reporter_standing(false_report_strikes: i32) -> ReporterStanding {
    if false_report_strikes >= reporter_ladder::BLOCKED_STRIKES {
        ReporterStanding::Blocked
    } else if false_report_strikes >= reporter_ladder::PRESCREEN_STRIKES {
        ReporterStanding::Prescreen
    } else {
        ReporterStanding::Ok
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    type State = EnforcementState;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Decision {
        state: State,
        reason: String,
        expires_at: Option<i64>,
    }

    impl From<Decision> for EnforcementDecision {
        fn from(d: Decision) -> Self {
            Self::new(d.state, &d.reason, d.expires_at)
        }
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Floor {
        state: State,
        reason: String,
        decided_by: String,
        admin_note: Option<String>,
        expires_at_ms: Option<i64>,
    }

    impl From<Floor> for HumanFloor {
        fn from(f: Floor) -> Self {
            Self {
                state: f.state,
                reason: f.reason,
                decided_by: f.decided_by,
                admin_note: f.admin_note,
                expires_at_ms: f.expires_at_ms,
            }
        }
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Window {
        count: u32,
        distinct_reporters: u32,
        scams: u32,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Derive {
        score: i32,
        has_scam_hold: bool,
        conduct_penalty: f64,
        reports90: Window,
        transactions365: u32,
    }

    impl From<Derive> for Inputs {
        fn from(i: Derive) -> Self {
            Self {
                score: i.score,
                has_scam_hold: i.has_scam_hold,
                conduct_penalty: i.conduct_penalty,
                reports90: ReportWindow {
                    count: i.reports90.count,
                    distinct_reporters: i.reports90.distinct_reporters,
                    scams: i.reports90.scams,
                },
                transactions365: i.transactions365,
            }
        }
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Grace {
        reason: Option<String>,
        expires_at_ms: Option<i64>,
    }

    /// State, reason, end, author, note, whether it puts a floor back.
    type Moved = (State, String, Option<i64>, String, Option<String>, bool);
    type MoveCase = (
        State,
        String,
        Option<String>,
        State,
        Option<usize>,
        bool,
        Option<Moved>,
    );

    /// Answers of the TypeScript, made by `oracle/enforcement.ts`.
    #[derive(Deserialize)]
    struct Recorded {
        now: i64,
        constants: Value,
        derive: Vec<(Derive, bool, Decision)>,
        floors: Vec<Floor>,
        moves: Vec<MoveCase>,
        strongest: Vec<(Vec<Floor>, Option<Floor>)>,
        reasons: Vec<(Option<String>, bool, bool, bool, bool)>,
        normalize: Vec<(Option<String>, State)>,
        insured: Vec<(Option<i64>, bool)>,
        insurance: Vec<(State, State, bool, bool, Decision)>,
        grace: Vec<(State, Option<Grace>, bool)>,
        probation: Vec<(f64, i64, bool)>,
        blocks: Vec<(State, bool, bool)>,
        velocity: Vec<(VelocityInputs, bool)>,
        standing: Vec<(i32, ReporterStanding)>,
    }

    fn recorded() -> Recorded {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/shared-lib-13-enforcement.json"
        );
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    #[test]
    fn constants_are_those_of_typescript() {
        let severity: serde_json::Map<_, _> = ENFORCEMENT_STATES
            .iter()
            .map(|s| (s.as_str().to_owned(), json!(s.severity())))
            .collect();
        let ours = json!({
            "states": ENFORCEMENT_STATES,
            "severity": severity,
            "reason": {
                "SCAM_HOLD": reason::SCAM_HOLD,
                "CONDUCT_RESTRICTED": reason::CONDUCT_RESTRICTED,
                "CONDUCT_WARNING": reason::CONDUCT_WARNING,
                "INSURANCE_GRACE": reason::INSURANCE_GRACE,
                "ADMIN_MANUAL": reason::ADMIN_MANUAL,
                "BAN_EVASION_REVIEW": reason::BAN_EVASION_REVIEW,
                "BAN_EVASION_EMAIL": reason::BAN_EVASION_EMAIL,
                "VELOCITY_REVIEW": reason::VELOCITY_REVIEW,
                "DEAL_DECLINES": reason::DEAL_DECLINES,
            },
            "flags": FLAG_REASONS,
            "humanOnly": HUMAN_ONLY_REASONS,
            "enforcement": {
                "WARN_EXPIRES_DAYS": WARN_EXPIRES_DAYS,
                "INSURANCE_GRACE_HOURS": INSURANCE_GRACE_HOURS,
                "INSURANCE_MIN_GOOD_DAYS": INSURANCE_MIN_GOOD_DAYS,
                "GRACE_REUSE_DAYS": GRACE_REUSE_DAYS,
                "RESTRICTED_SCORE": RESTRICTED_SCORE,
                "PROBATION": {
                    "MIN_ACCOUNT_AGE_DAYS": probation::MIN_ACCOUNT_AGE_DAYS as i64,
                    "MIN_TRANSACTIONS": probation::MIN_TRANSACTIONS,
                    "MAX_ACTIVE_LISTINGS": probation::MAX_ACTIVE_LISTINGS,
                    "MAX_NEW_CONVERSATIONS_PER_DAY": probation::MAX_NEW_CONVERSATIONS_PER_DAY,
                },
                "SCAM_RELEASED": { "MAX_ACTIVE_LISTINGS": scam_released::MAX_ACTIVE_LISTINGS },
            },
            "velocity": {
                "REVIEWS_24H_MIN": velocity::REVIEWS_24H_MIN as i64,
                "TX_24H_MIN": velocity::TX_24H_MIN as i64,
                "SPIKE_FACTOR": velocity::SPIKE_FACTOR as i64,
                "WINDOW_DAYS": velocity::WINDOW_DAYS,
            },
            "ladder": {
                "PRESCREEN_STRIKES": reporter_ladder::PRESCREEN_STRIKES,
                "BLOCKED_STRIKES": reporter_ladder::BLOCKED_STRIKES,
            },
        });
        assert_eq!(ours, recorded().constants);
        for s in ENFORCEMENT_STATES {
            assert_eq!(json!(s), json!(s.as_str()));
        }
        assert!(ENFORCEMENT_STATES.is_sorted_by_key(|s| s.severity()));
        assert!(ENFORCEMENT_STATES.is_sorted());
    }

    #[test]
    fn states_are_derived_as_in_typescript() {
        let cases = recorded();
        for (inputs, demotes, expected) in cases.derive {
            // `reports_demote` has its own tests; here its recorded answer.
            let got = derive_with(&inputs.into(), cases.now, |_, _| demotes);
            assert_eq!(got, expected.into());
        }
        for (stored, expected) in cases.normalize {
            assert_eq!(normalize_state(stored.as_deref()), expected, "{stored:?}");
        }
    }

    #[test]
    fn states_are_derived_with_the_real_threshold() {
        let cases = recorded();
        for (inputs, _, expected) in cases.derive {
            assert_eq!(derive_state(&inputs.into(), cases.now), expected.into());
        }
    }

    #[test]
    fn moves_are_those_of_typescript() {
        let cases = recorded();
        let floors: Vec<HumanFloor> = cases.floors.into_iter().map(Into::into).collect();
        for (state, decided_by, why, to, floor, may, expected) in cases.moves {
            let current = Current {
                state,
                decided_by: &decided_by,
                reason: why.as_deref(),
            };
            assert_eq!(
                can_system_transition(&current, to),
                may,
                "{current:?} {to:?}"
            );
            let until = (to == State::Warned).then_some(cases.now + 1);
            let next = EnforcementDecision::new(to, &format!("r-{}", to.as_str()), until);
            let floor = floor.map(|i| &floors[i]);
            let got = plan_system_move(&current, next, floor).map(|m| {
                let d = m.decision;
                let (note, back) = (m.admin_note, m.reinstates_floor);
                (d.state, d.reason, d.expires_at, m.decided_by, note, back)
            });
            assert_eq!(got, expected, "{current:?} {to:?} {floor:?}");
        }
        for (list, expected) in cases.strongest {
            let list: Vec<HumanFloor> = list.into_iter().map(Into::into).collect();
            let expected: Option<HumanFloor> = expected.map(Into::into);
            assert_eq!(strongest_floor(&list, cases.now), expected.as_ref());
        }
        for (why, flag, human_only, by_system, by_admin) in cases.reasons {
            let why = why.as_deref();
            assert_eq!(why.is_some_and(is_flag_reason), flag, "{why:?}");
            assert_eq!(is_human_only_reason(why), human_only, "{why:?}");
            assert_eq!(is_human_protected("system", why), by_system, "{why:?}");
            assert_eq!(is_human_protected("mod-1", why), by_admin, "{why:?}");
        }
    }

    #[test]
    fn insurance_and_caps_are_those_of_typescript() {
        let cases = recorded();
        for (since, expected) in cases.insured {
            assert_eq!(is_insured(since, cases.now), expected, "{since:?}");
        }
        for (state, current_state, insured, grace_used_recently, expected) in cases.insurance {
            let ctx = InsuranceContext {
                insured,
                current_state,
                grace_used_recently,
            };
            let got = apply_insurance(
                EnforcementDecision::new(state, "why", Some(7)),
                ctx,
                cases.now,
            );
            assert_eq!(got, expected.into(), "{state:?} {ctx:?}");
        }
        for (state, active, expected) in &cases.grace {
            let active = active.as_ref().map(|a| ActiveAction {
                reason: a.reason.as_deref(),
                expires_at_ms: a.expires_at_ms,
            });
            assert_eq!(
                hold_for_grace(active, *state, cases.now),
                *expected,
                "{active:?}"
            );
        }
        for (age, deals, expected) in cases.probation {
            assert_eq!(is_probation(age, deals), expected, "{age} {deals}");
        }
        for (state, posting, messaging) in cases.blocks {
            assert_eq!(blocks_posting(state), posting);
            assert_eq!(blocks_messaging(state), messaging);
        }
        for (v, expected) in cases.velocity {
            assert_eq!(velocity_spike(&v), expected, "{v:?}");
        }
        for (strikes, expected) in cases.standing {
            assert_eq!(reporter_standing(strikes), expected, "{strikes}");
        }
    }
}
