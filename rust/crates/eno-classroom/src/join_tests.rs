//! `join.rs` against what `oracle/pure.ts` and `oracle/db.ts` recorded. See `report_tests.rs`.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use super::*;
use crate::limits::tests::recorded;
use crate::report::tests::{Bench, refusal, time};

#[test]
fn a_body_is_read_as_in_typescript() {
    let sample = include_str!("../tests/fixtures/area-classroom-3-join.jsonl");
    let cases = recorded("join", sample);
    assert!(cases.len() > 150);
    for case in cases {
        let ours = match parse_join(case[0].as_object().unwrap()) {
            Err(JoinError::BadRequest) => json!({ "error": "bad_request" }),
            Err(JoinError::NoticeChanged) => json!({ "error": "notice_changed" }),
            Ok(JoinBody { who, assent }) => match who {
                // A yes that was sent along changes nothing here, and TypeScript drops it at once.
                JoinWho::SelfLearner => json!({ "who": "self", "assent": false }),
                JoinWho::Child {
                    display_name,
                    birth_year,
                } => {
                    let year =
                        js_compat::json::parse(&js_compat::json::stringify(&birth_year).unwrap());
                    json!({ "who": "child", "assent": assent, "displayName": display_name, "birthYear": year.unwrap() })
                }
                JoinWho::Existing {
                    learner_id,
                    guardian,
                    adult,
                } => {
                    json!({ "who": "existing", "assent": assent, "learnerId": learner_id, "guardian": guardian, "adult": adult })
                }
            },
        };
        assert_eq!(ours, case[1], "{case}");
    }
}

fn child(name: &str) -> Map<String, Value> {
    let body = json!({
        "practice": PRACTICE_NOTICE_VERSION, "teacherView": TEACHER_VIEW_NOTICE_VERSION, "guardian": GUARDIAN_NOTICE_VERSION,
        "assent": ASSENT_VERSION, "who": "child", "displayName": name, "birthYear": 2016,
    });
    body.as_object().unwrap().clone()
}

#[test]
fn a_name_the_database_cannot_hold_is_a_bad_request() {
    assert!(parse_join(&child("Minh\0")) == Err(JoinError::BadRequest));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_seat_is_claimed_as_in_typescript() {
    let sample = concat!(
        include_str!("../tests/fixtures/area-classroom-3-claim.jsonl"),
        include_str!("../tests/fixtures/area-classroom-3-claim-one.jsonl"),
        include_str!("../tests/fixtures/area-classroom-3-claim-one-2.jsonl")
    );
    let (mut bench, cases) = Bench::new("claim", sample).await;
    assert!(cases.len() > 5);
    for case in cases {
        bench.fill(&case).await;
        let raw = case["raw"].as_str().unwrap();
        let clock = DbTime::now();
        let preview = invite_preview(&bench.cx.db, raw, clock).await.unwrap();
        let hour = |at: DbTime| (at.millis() - clock.millis() - 3_600_000).abs() < 60_000;
        let fresh = preview.as_ref().is_some_and(|p| hour(p.expires_at));
        let mut preview = json!(preview);
        if fresh {
            preview["expiresAt"] = "fresh".into();
        }
        assert_eq!(preview, case["preview"], "{case}");

        let text = |name: &str| case["account"][name].as_str().map(str::to_owned);
        let account = JoinAccount {
            id: text("id").unwrap().parse().unwrap(),
            account_type: text("accountType"),
            display_name: text("displayName"),
            tos_version: text("tosVersion"),
        };
        let Ok(body) = parse_join(case["body"].as_object().unwrap()) else {
            unreachable!("{case}")
        };
        let ours = match claim_seat(&bench.cx, raw, &account, body, time(&case["now"])).await {
            Ok(done) => {
                let made = done.learner_id.len() == 25;
                let learner = if made { "new" } else { &done.learner_id };
                json!({ "seatId": done.seat_id, "learnerId": learner, "onboarded": done.onboarded })
            }
            Err(error) => refusal(error).await,
        };
        assert_eq!(ours, case["out"], "{case}");
        assert_eq!(bench.state().await, case["state"], "{case}");
    }
}

/// Two invites of one class at once, and one invite at once for two accounts.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn joins_at_the_same_moment_end_well() {
    let sample = include_str!("../tests/fixtures/area-classroom-3-claim.jsonl");
    let (mut bench, cases) = Bench::new("claim", sample).await;
    let case = cases.iter().find(|case| {
        let out = &case["out"];
        out["learnerId"] == "new"
            && case["rows"]["TeacherProfile"][0]["profileId"].as_str()
                == Some("00000000-0000-4000-8000-000000000001")
            && case["rows"]["ClassroomLearner"].as_array().unwrap().len() == 1
    });
    let case = case.unwrap();
    let account = |n: u128| JoinAccount {
        id: Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000 + n),
        account_type: Some("individual".to_owned()),
        display_name: None,
        tos_version: None,
    };
    let own = || JoinBody {
        who: JoinWho::SelfLearner,
        assent: false,
    };
    let code = "abcdefghjkmn";
    let cx = bench.cx.clone();
    let now = DbTime::now();

    for _ in 0..20 {
        bench.fill(case).await;
        let (parent, other) = (account(2), account(3));
        let (one, two) = tokio::join!(
            claim_seat(&cx, code, &parent, own(), now),
            claim_seat(&cx, code, &other, own(), now)
        );
        let lost = if one.is_ok() { two } else { one };
        assert_eq!(refusal(lost.unwrap_err()).await["error"], "invite_invalid");
        let state = bench.state().await;
        assert_eq!(state["audit"].as_array().unwrap().len(), 1);

        bench.fill(case).await;
        let second = r#"INSERT INTO "ClassroomEnrollment" (id, "avatarId", "seatName", "inviteCode", "inviteExpiresAt", "updatedAt")
            VALUES ('e9', 'a2', 'S', 'zzzzzzzzzzzz', now() + interval '1 day', now())"#;
        bench.raw(second).await;
        let (one, two) = tokio::join!(
            claim_seat(&cx, code, &parent, own(), now),
            claim_seat(&cx, "zzzzzzzzzzzz", &parent, own(), now)
        );
        assert!(one.is_ok() != two.is_ok());
        let lost = if one.is_ok() { two } else { one };
        assert_eq!(
            refusal(lost.unwrap_err()).await["error"],
            "already_enrolled"
        );
        let state = bench.state().await;
        let own = state["learners"].as_array().unwrap().iter();
        assert_eq!(own.filter(|learner| learner[2] == "self").count(), 1);
    }

    // The expiry is asked by the clock after the locks: this claim waits longer than its invite lives.
    bench.fill(case).await;
    bench
        .raw(r#"UPDATE "ClassroomEnrollment" SET "inviteExpiresAt" = (now() at time zone 'UTC') + interval '1 second' WHERE id = 'e1'"#)
        .await;
    bench.raw("BEGIN").await;
    bench
        .raw(r#"SELECT 1 FROM "ClassroomEnrollment" WHERE id = 'e1' FOR UPDATE"#)
        .await;
    let parent = account(2);
    let waiting = claim_seat(&cx, code, &parent, own(), now);
    let release = async {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        bench.raw("COMMIT").await;
    };
    let (late, ()) = tokio::join!(waiting, release);
    assert_eq!(refusal(late.unwrap_err()).await["error"], "invite_invalid");
}
