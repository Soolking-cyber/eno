//! `seats.rs` against what `oracle/pure.ts` recorded from the TypeScript. The rows are in `session_start_tests.rs`.
#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

/// What `oracle/pure.ts` recorded. `CLASSROOM_4_PURE`: a file with all of it.
pub(crate) fn recorded() -> String {
    match std::env::var("CLASSROOM_4_PURE") {
        Ok(file) => std::fs::read_to_string(file).unwrap(),
        Err(_) => include_str!("../tests/fixtures/area-classroom-4-pure.jsonl").to_owned(),
    }
}

fn settings(value: &Value) -> SeatSettings {
    let n = |name: &str| i32::try_from(value[name].as_i64().unwrap()).unwrap();
    let text = |name: &str| value[name].as_str().unwrap();
    SeatSettings {
        seat_name: text("seatName").to_owned(),
        level: Level::of(text("level")).unwrap(),
        session_minutes: n("sessionMinutes"),
        sessions_per_week: n("sessionsPerWeek"),
        strictness: Strictness::of(text("strictness")).unwrap(),
        focus_note: text("focusNote").to_owned(),
    }
}

fn row(value: &Value) -> EnrollmentRow {
    let n = |name: &str| i32::try_from(value[name].as_i64().unwrap()).unwrap();
    let text = |name: &str| value[name].as_str().unwrap().to_owned();
    EnrollmentRow {
        id: String::new(),
        avatar_id: String::new(),
        learner_id: None,
        seat_name: text("seatName"),
        invite_code: None,
        invite_expires_at: None,
        status: String::new(),
        level: text("level"),
        session_minutes: n("sessionMinutes"),
        sessions_per_week: n("sessionsPerWeek"),
        strictness: text("strictness"),
        focus_note: text("focusNote"),
        focus_items: Value::Null,
    }
}

#[test]
fn seats_are_as_in_typescript() {
    let mut seen = [0; 4];
    for line in recorded().lines() {
        let case = js_compat::json::parse(line).unwrap();
        let time = |v: &Value| DbTime::from_millis(v.as_i64().unwrap()).unwrap();
        match case[0].as_str().unwrap() {
            "seat" => {
                let current = case[2].as_object().map(|_| settings(&case[2]));
                let raw = case[1].as_object().unwrap();
                let ours = match validate_seat_settings(raw, current.as_ref()) {
                    Ok(value) => json!({ "ok": true, "value": value }),
                    Err(refusal) => {
                        let code = match refusal {
                            SeatRefusal::SeatNameRequired => "seat_name_required",
                            SeatRefusal::BadRequest => "bad_request",
                            SeatRefusal::Publish(code) => code.as_str(),
                        };
                        json!({ "ok": false, "code": code })
                    }
                };
                assert_eq!(ours, case[3], "{line}");
                seen[0] += 1;
            }
            "progress" => {
                let a = &case[1];
                let spoke = a[1].as_i64().map(|_| time(&a[1]));
                let per_week = i32::try_from(a[3].as_i64().unwrap()).unwrap();
                let (status, week) = (a[0].as_str().unwrap(), a[2].as_i64().unwrap());
                let ours = progress_of(status, spoke, week, per_week, time(&a[4]));
                assert_eq!(json!(ours), case[2], "{line}");
                seen[1] += 1;
            }
            "settings" => {
                assert_eq!(json!(settings_of(&row(&case[1]))), case[2], "{line}");
                seen[2] += 1;
            }
            "invite" => {
                let invite = new_invite(time(&case[1]));
                assert_eq!(json!(invite.invite_expires_at.millis()), case[2]);
                assert!(crate::invite_code::is_invite_code_shape(
                    &invite.invite_code
                ));
                assert_ne!(invite.invite_code, new_invite(time(&case[1])).invite_code);
                seen[3] += 1;
            }
            _ => {}
        }
    }
    assert!(
        seen[0] > 60 && seen[1] > 100 && seen[2] == 4 && seen[3] == 7,
        "{seen:?}"
    );
}
