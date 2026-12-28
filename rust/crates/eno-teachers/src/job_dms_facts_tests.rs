//! The cases come from `oracle/facts.ts`, which runs the TypeScript functions.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use serde::de::DeserializeOwned;
use serde_json::json;

use super::*;
use crate::job_dms_extract::{Need, Requirements, Schedule};

/// One recorded case a line. `JOB_DMS_FULL` names a folder with the whole recording, unpacked.
pub(crate) fn recorded(name: &str, small: &str) -> Vec<Value> {
    let full = std::env::var("JOB_DMS_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let text = full.as_deref().unwrap_or(small);
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub(crate) fn from<T: DeserializeOwned>(v: &Value) -> T {
    serde_json::from_value(v.clone()).unwrap_or_else(|why| panic!("{why}: {v}"))
}

pub(crate) fn time(v: &Value) -> DbTime {
    DbTime::from_millis(v.as_i64().unwrap()).unwrap()
}

pub(crate) fn schedule(v: &Value) -> Option<Schedule> {
    (!v.is_null()).then(|| Schedule {
        date: from(&v["date"]),
        day: from(&v["day"]),
        part: from(&v["part"]),
        hour: from(&v["hour"]),
        label: String::new(),
    })
}

fn facts(v: &Value) -> RuleFacts {
    RuleFacts {
        version: String::new(),
        kind: from(&v["kind"]),
        employment: Vec::new(),
        poster: from(&v["poster"]),
        places: from(&v["places"]),
        city_only: from(&v["cityOnly"]),
        pay: None,
        schedule: schedule(&v["schedule"]),
        age_groups: Vec::new(),
        subjects: Vec::new(),
        languages: Vec::new(),
        requirements: Requirements {
            native: Need::None,
            degree: Need::None,
            tefl: Need::None,
            min_years: None,
            proficiency: None,
            in_vietnam: false,
            abroad_ok: false,
        },
        deny: from(&v["deny"]),
        mention: from(&v["mention"]),
    }
}

fn meta(v: &Value) -> PostMeta<'_> {
    PostMeta {
        source: from(&v["source"]),
        posted_at: (!v["postedAt"].is_null()).then(|| time(&v["postedAt"])),
        received_at: time(&v["receivedAt"]),
        group_public: v["groupPublic"].as_bool(),
        url: v["url"].as_str(),
        apply_text: v["applyText"].as_str(),
    }
}

#[test]
fn as_the_typescript_decides() {
    let small = include_str!("../tests/fixtures/job_dms_facts.jsonl");
    let mut seen = 0;
    for case in recorded("job_dms_facts", small) {
        let at = |i: usize| &case[i];
        match at(0).as_str().unwrap() {
            "lesson" => {
                let (posted, part, hour) = (time(at(1)), from(at(2)), from(at(3)));
                let date = lesson_date_of(posted, part, hour);
                assert_eq!(json!(date), *at(4), "{case}");
                let day = lesson_day_of(posted, part, hour);
                assert_eq!(json!(day), *at(5), "{case}");
            }
            "at" => {
                let got = vn_at(at(1).as_str().unwrap(), from(at(2)));
                assert_eq!(json!(got.map(DbTime::millis)), *at(3), "{case}");
            }
            _ => {
                let got = decide(&facts(at(1)), &meta(at(2)), time(at(3)));
                assert_eq!(got.status.as_str(), *at(4), "{case}");
                assert_eq!(json!(got.reason), *at(5), "{case}");
                assert_eq!(got.expires_at.millis(), *at(6), "{case}");
            }
        }
        seen += 1;
    }
    assert!(seen > 200, "{seen}");
}

/// Such a row could not be stored.
#[test]
fn a_date_that_is_none_counts_as_none() {
    let now = 1_792_548_000_000_i64;
    let v = json!({
        "kind": "cover_request", "poster": "school", "places": ["d7"], "cityOnly": false, "deny": null, "mention": null,
        "schedule": { "date": "2026-13-01", "day": null, "part": null, "hour": 18 },
    });
    let m = json!({ "source": "fb", "postedAt": now, "receivedAt": now, "groupPublic": true, "url": "x", "applyText": null });
    let got = decide(&facts(&v), &meta(&m), time(&json!(now)));
    assert_eq!((got.status, got.reason), (Verdict::Ready, None));
    assert_eq!(got.expires_at.millis(), now + 30 * HOUR_MS);
}
