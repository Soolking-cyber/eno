//! Against `tests/fixtures/shared-lib-61.json`, which the TypeScript wrote in the live image's Bun on Linux. `null` there is NaN or -Infinity.
#![allow(clippy::unwrap_used, clippy::panic, clippy::type_complexity)]

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::*;

type N = Option<f64>;
type Window = (u32, u32, u32);
type Conduct = Vec<(String, f64, N, N)>;
type Ledger = Vec<(String, Option<String>, i64)>;

fn recorded() -> Map<String, Value> {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib-61.json")).unwrap()
}

fn cases<T: DeserializeOwned>(name: &str) -> Vec<T> {
    let list: Vec<T> = serde_json::from_value(recorded()[name].clone()).unwrap();
    assert!(list.len() >= 30, "{name}");
    list
}

fn n(value: N) -> f64 {
    value.unwrap_or(f64::NAN)
}

/// The same bits.
#[track_caller]
fn same(ours: f64, theirs: N, case: &impl std::fmt::Debug) {
    let theirs = n(theirs);
    assert!(
        ours == theirs || (ours.is_nan() && theirs.is_nan()),
        "{ours} not {theirs}: {case:?}"
    );
}

/// `pow` and `log10` are the C library's: the same bits on Linux, the last one can differ on a Mac. `size` is the largest number added up.
#[track_caller]
fn near(ours: f64, theirs: N, size: f64, case: &impl std::fmt::Debug) {
    let theirs = n(theirs);
    assert!(
        (ours - theirs).abs() <= size * 1e-15 || (ours.is_nan() && theirs.is_nan()),
        "{ours} not {theirs}: {case:?}"
    );
}

fn severity(word: &str) -> ReportSeverity {
    ReportSeverity::parse(word).unwrap()
}

fn window((count, distinct_reporters, scams): Window) -> ReportWindow {
    ReportWindow {
        count,
        distinct_reporters,
        scams,
    }
}

fn rows(ledger: &Ledger) -> Vec<LedgerRow<'_>> {
    ledger
        .iter()
        .map(|(kind, reason, created_at_ms)| LedgerRow {
            kind,
            reason: reason.as_deref(),
            created_at_ms: *created_at_ms,
        })
        .collect()
}

fn conduct(items: &Conduct) -> Vec<ConductItem> {
    items
        .iter()
        .map(|(word, credibility, age, dues)| ConductItem {
            severity: severity(word),
            credibility: *credibility,
            age_days: n(*age),
            days_since_dues_paid: *dues,
        })
        .collect()
}

fn pairs(list: &[(N, N)]) -> Vec<(f64, f64)> {
    list.iter().map(|(a, b)| (n(*a), n(*b))).collect()
}

#[test]
fn constants_and_words() {
    let all = recorded();
    let int = |n: i32| f64::from(n);
    let long = |n: i64| n as f64;
    let ours = [
        ("BASE", int(BASE)),
        ("MAX", int(MAX)),
        ("V_PHONE", int(V_PHONE)),
        ("V_KYC", int(V_KYC)),
        ("V_AGE", int(V_AGE)),
        ("V_AGE_DAYS", V_AGE_DAYS),
        ("REVIEW_PRIOR_MEAN", REVIEW_PRIOR_MEAN),
        ("REVIEW_PRIOR_WEIGHT", REVIEW_PRIOR_WEIGHT),
        ("REVIEW_MAX", REVIEW_MAX),
        ("REVIEW_FLOOR", REVIEW_FLOOR),
        ("REVIEW_SPAN", REVIEW_SPAN),
        ("REVIEW_SATURATION", REVIEW_SATURATION),
        ("REVIEW_PAIR_DEDUP_DAYS", long(REVIEW_PAIR_DEDUP_DAYS)),
        ("RESPONSE_MAX", RESPONSE_MAX),
        ("WILSON_Z", WILSON_Z),
        ("RESPONSE_WINDOW_DAYS", long(RESPONSE_WINDOW_DAYS)),
        ("FRESH_MAX", FRESH_MAX),
        ("FRESH_DAYS", long(FRESH_DAYS)),
        ("TRACK_MAX", TRACK_MAX),
        ("TRACK_LOG_COEF", TRACK_LOG_COEF),
        ("TRACK_WINDOW_DAYS", long(TRACK_WINDOW_DAYS)),
        ("CONDUCT_MAX", CONDUCT_MAX),
        ("SCAM_FLOOR", SCAM_FLOOR),
        ("SCAM_RELEASE_MIN_DAYS", long(SCAM_RELEASE_MIN_DAYS)),
        ("REMEDIATION_FACTOR", REMEDIATION_FACTOR),
        ("MANUAL_HALF_LIFE_DAYS", MANUAL_HALF_LIFE_DAYS),
        ("CRED_FULL", CRED_FULL),
        ("CRED_DEFAULT", CRED_DEFAULT),
        ("CRED_LOW", CRED_LOW),
        ("CRED_FULL_TRUST", int(CRED_FULL_TRUST)),
        ("CRED_FULL_AGE_DAYS", CRED_FULL_AGE_DAYS),
        ("CRED_DEFAULT_AGE_DAYS", CRED_DEFAULT_AGE_DAYS),
        ("CRED_STRIKE_FACTOR", CRED_STRIKE_FACTOR),
        ("CRED_FLOOR", CRED_FLOOR),
        ("DAILY_POSITIVE_CAP", int(DAILY_POSITIVE_CAP)),
        ("TIER.TRUSTED_SCORE", int(TRUSTED_SCORE)),
        ("TIER.TRUSTED_TX", f64::from(TRUSTED_TX)),
        ("TIER.TRUSTED_AGE_DAYS", TRUSTED_AGE_DAYS),
        ("TIER.TRUSTED_ALT_REVIEWS", f64::from(TRUSTED_ALT_REVIEWS)),
        ("TIER.TRUSTED_CLEAN_DAYS", long(TRUSTED_CLEAN_DAYS)),
        ("TIER.EXCEPTIONAL_SCORE", int(EXCEPTIONAL_SCORE)),
        ("TIER.EXCEPTIONAL_TX", f64::from(EXCEPTIONAL_TX)),
        ("TIER.EXCEPTIONAL_REVIEWS", f64::from(EXCEPTIONAL_REVIEWS)),
        ("TIER.EXCEPTIONAL_CLEAN_DAYS", long(EXCEPTIONAL_CLEAN_DAYS)),
        ("TIER.EXCEPTIONAL_WILSON", EXCEPTIONAL_WILSON),
        ("TIER.DEMOTE_RATE", DEMOTE_RATE),
        ("TIER.DEMOTE_MIN_REPORTERS", f64::from(DEMOTE_MIN_REPORTERS)),
        ("DAY_MS", long(DAY_MS)),
    ];
    let mut ours: HashMap<String, f64> = ours.map(|(name, n)| (name.to_owned(), n)).into();
    for s in ["minor", "moderate", "severe"].map(severity) {
        let word = s.as_str();
        ours.insert(format!("SEVERITY_WEIGHT.{word}"), int(s.weight()));
        ours.insert(format!("DECAY_HALF_LIFE_DAYS.{word}"), s.half_life_days());
    }
    let theirs: HashMap<String, f64> = serde_json::from_value(all["constants"].clone()).unwrap();
    assert_eq!(ours, theirs);
    assert_eq!(ReportSeverity::parse("Severe"), None);

    let words = serde_json::json!({
        "event": IDENTITY_GATE_EVENT,
        "on": IDENTITY_GATE_ON,
        "off": IDENTITY_GATE_OFF,
        "cleared": REPORT_NOT_CONFIRMED_STATUSES,
        "withdrawn": REPORT_WITHDRAWN_BY_REPORTER,
        "removal": REPORT_CLOSED_BY_REMOVAL_PREFIX,
        "reversal": CHARGE_REVERSAL_PREFIX,
        "release": SCAM_RELEASE_PREFIX,
        "guest": { "trustScore": GUEST_SELLER_TRUST.0, "trustTier": GUEST_SELLER_TRUST.1.as_str() },
        "removed": removal_closed_by("a@example.com"),
    });
    assert_eq!(words, all["words"]);
}

#[test]
fn parts_of_the_score() {
    for c in cases::<(N, N, N)>("bayesian") {
        same(bayesian_rating(n(c.0), n(c.1)), c.2, &c);
    }
    for c in cases::<(Vec<(N, N)>, N)>("review") {
        same(review_score(&pairs(&c.0)), c.1, &c);
    }
    for c in cases::<(N, N, N)>("wilson") {
        same(wilson_lower_bound(n(c.0), n(c.1)), c.2, &c);
    }
    for c in cases::<(N, N)>("response") {
        same(response_score(n(c.0)), c.1, &c);
    }
    for c in cases::<(i64, i64, N)>("freshness") {
        same(freshness_score(c.0, c.1), c.2, &c);
    }
    for c in cases::<(bool, bool, N, N)>("verification") {
        same(verification_score(c.0, c.1, n(c.2)), c.3, &c);
    }
    for c in cases::<(N, N)>("track") {
        near(track_record_score(n(c.0)), c.1, n(c.1), &c);
    }
    for c in cases::<(i32, N, i32, bool, N)>("credibility") {
        same(credibility_weight(c.0, n(c.1), c.2, c.3), c.4, &c);
    }
}

#[test]
fn charges_decay() {
    for c in cases::<(String, N, N, N)>("decay") {
        near(decay_factor(severity(&c.0), n(c.1), c.2), c.3, n(c.3), &c);
    }
    let exact = halved(182.5, 365.0);
    assert_eq!(exact.to_bits(), 0.7071067811865475_f64.to_bits());
    for c in cases::<(Conduct, N)>("conduct") {
        near(conduct_penalty(&conduct(&c.0)), c.1, 90.0, &c);
    }
    for c in cases::<(Vec<(N, N)>, N)>("manual") {
        near(manual_adjust_sum(&pairs(&c.0)), c.1, 180.0, &c);
    }
}

#[test]
fn composite_and_cap() {
    for c in cases::<(f64, f64, f64, f64, f64, i32)>("compose") {
        assert_eq!(compose_score(c.0, c.1, c.2, c.3, c.4), c.5, "{c:?}");
    }
    for c in cases::<(i32, i32, i64, i32, i32)>("cap") {
        assert_eq!(apply_daily_cap(c.0, c.1, c.2), (c.3, c.4), "{c:?}");
    }
    assert_eq!(apply_daily_cap(80, 95, i64::MAX), (80, 0));
    for c in cases::<(Ledger, bool)>("gate") {
        assert_eq!(identity_gate_counted(&rows(&c.0)), c.1, "{c:?}");
    }
    for c in cases::<(i32, bool, i32, i32)>("capBase") {
        assert_eq!(identity_cap_base(c.0, c.1, c.2), c.3, "{c:?}");
    }
    type Whole = (
        bool,
        bool,
        f64,
        Vec<(N, N)>,
        f64,
        f64,
        i64,
        i64,
        f64,
        Conduct,
        Vec<(N, N)>,
        i32,
    );
    for case in cases::<Whole>("whole") {
        let (phone, kyc, age, reviews, replied, asked, fresh, active, tx, charges, manual, score) =
            &case;
        let q = review_score(&pairs(reviews))
            + response_score(wilson_lower_bound(*replied, *asked))
            + freshness_score(*fresh, *active);
        let ours = compose_score(
            verification_score(*phone, *kyc, *age),
            q,
            track_record_score(*tx),
            conduct_penalty(&conduct(charges)),
            manual_adjust_sum(&pairs(manual)),
        );
        assert_eq!(ours, *score, "{case:?}");
    }
}

#[test]
fn tiers() {
    for c in cases::<(Window, u32, bool)>("demote") {
        assert_eq!(reports_demote(&window(c.0), c.1), c.2, "{c:?}");
    }
    type Tier = (i32, u32, N, u32, N, Window, Window, bool, String);
    let mut seen = HashSet::new();
    for c in cases::<Tier>("tier") {
        let tier = tier_for(&TierInputs {
            score: c.0,
            transactions365: c.1,
            account_age_days: n(c.2),
            distinct_buyer_reviews: c.3,
            response_wilson: n(c.4),
            reports90: window(c.5),
            reports180: window(c.6),
            has_scam_hold: c.7,
        });
        assert_eq!(tier.as_str(), c.8, "{c:?}");
        seen.insert(tier.as_str());
    }
    assert_eq!(seen.len(), 4);
}

#[test]
fn reviews_and_reports() {
    for c in cases::<(Vec<(String, i64)>, Vec<usize>)>("dedupe") {
        let list = c.0.iter().enumerate().collect();
        let kept = dedupe_review_pairs(list, |r| &r.1.0, |r| r.1.1);
        let kept: Vec<_> = kept.iter().map(|r| r.0).collect();
        assert_eq!(kept, c.1, "{c:?}");
    }
    for c in cases::<(N, String)>("severity") {
        assert_eq!(severity_from_delta(n(c.0)).as_str(), c.1, "{c:?}");
    }
    for c in cases::<(Option<String>, Option<String>, bool)>("clears") {
        let standing = c.0.as_deref().map(|status| (status, c.1.as_deref()));
        assert_eq!(report_clears_charge(standing), c.2, "{c:?}");
    }
    type Reports = HashMap<String, (String, Option<String>)>;
    type Standing = (
        Vec<(Option<String>, i64)>,
        Reports,
        HashMap<String, i64>,
        Vec<usize>,
    );
    for c in cases::<Standing>("standing") {
        let (events, reports, reversed, expected) = &c;
        let kept = standing_conduct_events(
            events.iter().enumerate().collect(),
            |e| e.1.0.as_deref(),
            |e| e.1.1,
            |id| {
                let report = reports.get(id);
                report_clears_charge(report.map(|(status, by)| (status.as_str(), by.as_deref())))
            },
            |id| reversed.get(id).copied(),
        );
        let kept: Vec<_> = kept.iter().map(|e| e.0).collect();
        assert_eq!(&kept, expected, "{c:?}");
    }
}

#[test]
fn scam_holds_and_sales() {
    for c in cases::<(String, Option<String>, String)>("key") {
        assert_eq!(scam_charge_key(&c.0, c.1.as_deref()), c.2, "{c:?}");
    }
    for c in cases::<(Ledger, HashMap<String, i64>)>("markers") {
        assert_eq!(scam_release_markers(&rows(&c.0)), c.1, "{c:?}");
    }
    for c in cases::<(i64, Option<i64>, String)>("stage") {
        assert_eq!(scam_stage(c.0, c.1).as_str(), c.2, "{c:?}");
    }
    for c in cases::<(Vec<i64>, Option<i64>)>("eligible") {
        assert_eq!(scam_release_eligible_at_ms(&c.0), c.1, "{c:?}");
    }
    for c in cases::<(Option<i64>, i64, i64)>("sale") {
        assert_eq!(sale_time_ms(c.0, c.1), c.2, "{c:?}");
    }
}
