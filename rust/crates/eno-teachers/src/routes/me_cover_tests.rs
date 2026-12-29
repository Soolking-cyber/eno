//! `oracle/bodies.ts`: the three routes whose save was a stand-in. What the other two read of the recording stands here too.
#![allow(clippy::unwrap_used)]

use axum::body::to_bytes;
use eno_base::publish_guard::PublishBlockCode;
use eno_db::DbTime;

use super::*;
use crate::{profile::Errors, publish::Notice};

fn recorded(route: &str) -> Vec<Value> {
    include_str!("../../tests/fixtures/area-teachers-1-bodies.jsonl")
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .filter(|case| case["route"] == route)
        .collect()
}

/// `{Y<n>}` in a body: so many "y".
fn body(case: &Value) -> Option<String> {
    let body = case["body"].as_str()?;
    let Some((before, after)) = body.split_once("{Y") else {
        return Some(body.to_owned());
    };
    let (count, after) = after.split_once('}').unwrap();
    let many = "y".repeat(count.parse().unwrap());
    Some(format!("{before}{many}{after}"))
}

/// The bodies of a switch, with what the save got.
pub(in crate::routes) fn bodies(route: &str) -> Vec<(Value, String)> {
    let cases = recorded(route).into_iter();
    let cases = cases.filter(|case| case.get("limited").is_some());
    cases
        .map(|case| {
            let body = body(&case).unwrap();
            (case, body)
        })
        .collect()
}

/// The ends of a save by their names.
pub(in crate::routes) fn ends(route: &str) -> Vec<(Value, String)> {
    let cases = recorded(route).into_iter();
    let cases: Vec<_> = cases
        .filter_map(|case| {
            let end = case["end"].as_str()?.to_owned();
            Some((case, end))
        })
        .collect();
    assert!(cases.len() >= 4);
    cases
}

/// The status and the body the visitor gets.
pub(in crate::routes) async fn read(answer: Result<Response, Refusal>) -> (Value, Value) {
    let answer = answer.unwrap_or_else(|refusal| match refusal {
        Refusal::Code(error) => error.into_response(),
        Refusal::Fault(_) => ApiError::internal().into_response(),
    });
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (status.into(), body.into())
}

fn saved(on: bool) -> CoverSaved {
    let some = |text: &str| {
        if on {
            vec![text.to_owned()]
        } else {
            Vec::new()
        }
    };
    CoverSaved {
        cover_open: on,
        confirmed_at: DbTime::from_millis(1_792_026_123_004).filter(|_| on),
        cover_slots: some("mon_am"),
        cover_areas: some("q1"),
        cover_rate_vnd: on.then_some(100_000),
        hidden: !on,
        live: on,
    }
}

#[tokio::test]
async fn the_ends_of_a_save() {
    let fields = |list: &[(&str, &'static str)]| {
        let list = list.iter().map(|(key, code)| ((*key).to_owned(), *code));
        Err(SaveError::Validation(Errors(list.collect())))
    };
    let code = |name: &str| {
        let codes = [
            PublishBlockCode::IdentityUnverified,
            PublishBlockCode::IdentityPending,
            PublishBlockCode::IdentityExpired,
            PublishBlockCode::IdentitySuspended,
            PublishBlockCode::IdentitySignInRequired,
            PublishBlockCode::AccountRestricted,
            PublishBlockCode::ReleasedChargeListingCap,
            PublishBlockCode::PhotoRequired,
            PublishBlockCode::BannedWords,
            PublishBlockCode::ContactInText,
        ];
        let mut codes = codes.into_iter();
        codes.find(|code| code.as_str() == name).unwrap()
    };
    for (case, end) in ends("cover") {
        let done = match end.split_once(' ').unwrap_or((&end, "")) {
            ("saved", _) => Ok(Some(saved(true))),
            ("off", _) => Ok(Some(saved(false))),
            ("none", _) => Ok(None),
            ("fields", _) => fields(&[("coverOpen", "incomplete")]),
            ("fields2", _) => fields(&[("coverSlots", "required"), ("coverRateVnd", "range")]),
            ("conflict", _) => Err(SaveError::CoverConflict),
            ("notice", _) => Err(SaveError::NoticeChanged(Notice::Cover)),
            ("block", name) => Err(SaveError::Blocked(code(name).into())),
            ("detail", name) => {
                let blocked = PublishBlocked::with(code(name), "why \"x\"");
                Err(SaveError::Blocked(blocked))
            }
            _ => Err(SaveError::Other("boom".to_owned())),
        };
        let expected = (case["status"].clone(), case["text"].clone());
        assert_eq!(read(answer(done)).await, expected, "{end}");
    }
}

/// Which bodies are read at all, and what the save would get.
#[tokio::test]
async fn any_json_goes_on() {
    let mut count = 0;
    for case in recorded("cover") {
        let Some(body) = body(&case) else { continue };
        let read = read_json_within(Request::new(body.clone().into()), MAX_BODY).await;
        // A page from before the redesign is refused after the reading.
        let expected = match (&case["save"], case["status"].as_u64()) {
            (Value::Array(got), _) => Some(&got[0]),
            (_, Some(409)) => {
                assert!(read.is_ok(), "{body}");
                continue;
            }
            _ => None,
        };
        assert_eq!(read.ok().as_ref(), expected, "{body}");
        count += 1;
    }
    assert!(count >= 11, "{count}");
}
