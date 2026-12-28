//! Against `tests/fixtures/shared-lib_identity-1.json`, which the TypeScript wrote.
#![allow(clippy::unwrap_used, reason = "test code")]

use serde::Deserialize;

use super::*;

type Outcome = (String, Option<String>, usize, String, Option<String>);
type DecideRow = (
    String,
    bool,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    i64,
    Outcome,
);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    limitations: Vec<String>,
    decide: Vec<DecideRow>,
    parse: Vec<(String, Option<i64>)>,
    dates: Vec<(i64, Option<f64>, Option<f64>)>,
    fold: Vec<(u32, String)>,
    folds: Vec<(String, String)>,
    lenient_split: Vec<u32>,
    strict_split: Vec<u32>,
    strict_drop: Vec<u32>,
    strict_alone: Vec<u32>,
    names: Vec<(String, String, String, bool, bool)>,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib_identity-1.json")).unwrap()
}

#[test]
fn decisions() {
    let f = fixture();
    assert_eq!(LIMITATIONS, f.limitations);
    assert!(f.decide.len() > 100);
    for row in &f.decide {
        let (tier, mrz_valid, review, surname, given_names, account_name, expiry, now, expected) =
            row;
        let d = decide_tier_b(&TierBInput {
            tier: if tier == "A" { Tier::A } else { Tier::B },
            surname,
            given_names,
            document_expiry: expiry.as_deref(),
            mrz_valid: *mrz_valid,
            account_name,
            human_review: review.as_deref().map(|r| match r {
                "approved" => HumanReview::Approved,
                _ => HumanReview::Rejected,
            }),
            now: *now,
        });
        assert_eq!(d.limitations, &LIMITATIONS[..d.limitations.len()]);
        let got: Outcome = (
            d.status.as_str().into(),
            d.assurance.map(|a| a.as_str().into()),
            d.limitations.len(),
            d.checks_passed.join(","),
            d.reject_reason.map(|r| r.as_str().into()),
        );
        assert_eq!(&got, expected, "{row:?}");
    }
}

#[test]
fn iso_dates() {
    assert_eq!(parse_iso_date(None), None);
    for (text, expected) in fixture().parse {
        assert_eq!(parse_iso_date(Some(&text)), expected, "{text:?}");
    }
}

#[test]
fn vietnamese_days_and_the_six_month_floor() {
    let known = |ms: f64| (!ms.is_nan()).then_some(ms);
    for (now, today, floor) in fixture().dates {
        assert_eq!(known(ict_today(now)), today, "today at {now}");
        assert_eq!(known(minimum_validity_date(now)), floor, "floor at {now}");
    }
}

#[test]
fn every_character_folds_splits_and_drops_alike() {
    let f = fixture();
    let (mut fold, mut lenient_split, mut strict_split, mut strict_drop, mut strict_alone) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Every character of the first three planes: none above them folds, splits or passes in the fixture.
    for c in '\0'..='\u{2ffff}' {
        let folded = fold_name(c.encode_utf8(&mut [0; 4]));
        if !folded.is_empty() {
            fold.push((u32::from(c), folded));
        }
        let name = format!("ab{c}ab");
        if names_correspond("AB", "", &name) {
            lenient_split.push(u32::from(c));
        }
        if name_within_document("AB<AB", "", &name) {
            strict_split.push(u32::from(c));
        }
        if name_within_document("ABAB", "", &name) {
            strict_drop.push(u32::from(c));
        }
        if name_within_document("AB<AB", "", &format!("ab {c} ab")) {
            strict_alone.push(u32::from(c));
        }
    }
    assert_eq!(fold, f.fold);
    assert_eq!(lenient_split, f.lenient_split);
    assert_eq!(strict_split, f.strict_split);
    assert_eq!(strict_drop, f.strict_drop);
    assert_eq!(strict_alone, f.strict_alone);
    for (name, expected) in f.folds {
        assert_eq!(fold_name(&name), expected, "{name:?}");
    }
}

#[test]
fn names() {
    for (surname, given, shown, lenient, strict) in fixture().names {
        let case = format!("{surname:?} {given:?} {shown:?}");
        assert_eq!(
            names_correspond(&surname, &given, &shown),
            lenient,
            "{case}"
        );
        assert_eq!(
            name_within_document(&surname, &given, &shown),
            strict,
            "{case}"
        );
    }
}

#[test]
fn the_input_never_prints_a_name() {
    let input = TierBInput {
        tier: Tier::B,
        surname: "ERIKSSON",
        given_names: "ANNA",
        document_expiry: None,
        mrz_valid: false,
        account_name: "Anna Eriksson",
        human_review: None,
        now: 0,
    };
    assert_eq!(format!("{input:?}"), "TierBInput { .. }");
}
