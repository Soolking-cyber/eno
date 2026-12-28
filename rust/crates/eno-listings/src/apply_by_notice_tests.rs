//! Expected values from `oracle/lib.ts`: the TypeScript's `pastApplyBy`. The runs on a database are in `job_post_expiry_tests.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::job_post_expiry::tests::written_out;

/// `[status, verified, affiliateUrl, listingType, attributes, category, owner, today, answer]`
#[test]
fn finds_a_past_day_as_typescript() {
    let cases = written_out(include_str!(
        "../tests/fixtures/area-cron-daily-reminders-1-past-0.jsonl"
    ));
    let (mut read, mut past) = (0, 0);
    for line in cases.lines() {
        let case: Vec<Value> = serde_json::from_str(line).unwrap();
        let text = |at: usize| case[at].as_str().map(str::to_owned);
        let row = NoticeRow {
            id: "l".into(),
            title: "t".into(),
            status: text(0).unwrap(),
            verified: case[1].as_bool().unwrap(),
            affiliate_url: text(2),
            listing_type: text(3).unwrap(),
            attributes: text(4),
            category_slug: text(5).unwrap(),
            owner_id: text(6).map(|id| id.parse().unwrap()),
            locale: None,
        };
        let day = past_apply_by(&row, case[7].as_str().unwrap());
        assert_eq!(day, text(8), "{line}");
        read += 1;
        past += u32::from(day.is_some());
    }
    assert_eq!(read, 400);
    assert!(past > 60, "{past}");
}

/// Decision 21: a number beyond a double and nesting over 128 are broken JSON here, where TypeScript reads them.
#[test]
fn json_that_only_javascript_reads_names_no_day() {
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    for (x, day) in [("1", Some("2026-12-01")), ("1e400", None), (&deep, None)] {
        let row = NoticeRow {
            id: "l".into(),
            title: "t".into(),
            status: "active".into(),
            verified: true,
            affiliate_url: None,
            listing_type: "job".into(),
            attributes: Some(format!(r#"{{"x":{x},"applyBy":"2026-12-01"}}"#)),
            category_slug: "jobs".into(),
            owner_id: Some(Uuid::nil()),
            locale: None,
        };
        assert_eq!(past_apply_by(&row, "2026-12-10").as_deref(), day, "{x}");
    }
}
