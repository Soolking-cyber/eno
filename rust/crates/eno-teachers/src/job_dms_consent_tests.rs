//! The recordings of `oracle/pure.ts` and `oracle/db.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Map, Value, json};

use super::*;
use crate::job_dms_desk::tests::{Replay, millis, uuid};

/// The columns a write changes, as `jobDmConsentWrites` gives them.
fn columns(write: Option<Write>) -> Value {
    match write {
        None => Value::Null,
        Some(Write::Grant) => {
            json!({ "optIn": true, "optInAt": "now", "noticeVersion": JOB_DM_NOTICE_VERSION, "pausedAt": null, "updatedAt": "now" })
        }
        Some(Write::LiftPause) => json!({ "optInAt": "now", "pausedAt": null, "updatedAt": "now" }),
        Some(Write::Withdraw) => {
            json!({ "optIn": false, "withdrawnAt": "now", "updatedAt": "now" })
        }
    }
}

#[test]
fn every_row_against_every_act_as_the_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib_teachers_job-dms-1-switch.jsonl");
    let mut compared = 0;
    for line in recorded.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let row = case[0].as_object().map(|row: &Map<String, Value>| {
            let time = |name: &str| row[name].as_i64().map(|_| millis(&row[name]));
            ConsentRow {
                opt_in: row["optIn"].as_bool().unwrap(),
                opt_in_at: time("optInAt"),
                notice_version: row["noticeVersion"].as_str().map(str::to_owned),
                withdrawn_at: time("withdrawnAt"),
                invited_at: time("invitedAt"),
                paused_at: time("pausedAt"),
            }
        });
        let row = row.as_ref();
        let consented = row.is_some_and(|row| {
            let notice = row.notice_version.as_deref();
            job_dm_consented(row.opt_in, notice, row.paused_at.is_some())
        });
        assert_eq!(json!(consented), case[1], "{line}");
        assert_eq!(json!(state_of(row, true, false)), case[2], "{line}");
        assert_eq!(json!(state_of(row, false, true)), case[3], "{line}");
        assert_eq!(columns(write_for(true, row)), case[4], "{line}");
        assert_eq!(columns(write_for(false, row)), case[5], "{line}");
        compared += 1;
    }
    assert_eq!(compared, 81);
}

#[test]
fn the_words_of_the_refusals_and_of_the_lock() {
    assert_eq!(SetConsentError::NoticeChanged.to_string(), "notice_changed");
    let missing = SetConsentError::NoTeacherProfile.to_string();
    assert_eq!(missing, "teacher_profile_missing");
    let id = Uuid::from_u128(0xAB);
    let key = LockKey::text("teacher-job-dm:00000000-0000-0000-0000-0000000000ab");
    assert_eq!(job_dm_lock_key(id), key);
}

/// See [`Replay`].
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_as_the_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib_teachers_job-dms-1-consent.jsonl");
    let mut replay = Replay::new(recorded).await;
    let db = replay.cx.db.clone();
    let mut compared = 0;
    while let Some(case) = replay.next().await {
        let a = &case.args;
        let got = match case.call.as_str() {
            "read" => json!(read_job_dm_state(&db, uuid(&a[0])).await.unwrap()),
            "set" | "lockedSet" => {
                let set = set_job_dm_consent(&db, uuid(&a[0]), a[1] == true, a[2].as_str());
                match set.await {
                    Ok(state) => json!(state),
                    Err(SetConsentError::Db(_)) => json!("THROWS"),
                    Err(refused) => json!(refused.to_string()),
                }
            }
            "enrol" => {
                let not_now = a[1].as_array().unwrap().iter().map(uuid).collect();
                json!(
                    enrol_default_on(&db, millis(&a[0]), &not_now)
                        .await
                        .unwrap()
                )
            }
            call => panic!("{call}"),
        };
        replay.compare(&case, &got).await;
        compared += 1;
    }
    assert_eq!(compared, 227);
}
