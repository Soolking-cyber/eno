//! `src/app/api/classroom/sessions/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! Start to practise: `{ seatId }` for a learner, `{ test: true, tutorId? }` for a teacher who tries a tutor. A session of the same seat that
//! is still live is given back, not refused.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Limit, exports};
use js_compat::text::utf16_len;
use serde_json::{Map, Value, json};

use super::me::{Asked, Door, HOUR, Refusal, bad_request, has_nul, no_store, plain, too_long};
use crate::{
    http::read_capped,
    refusal::NextAtRefusal,
    session_start::{StartError, StartTarget, start_learner_session, start_teacher_test},
    session_voice::SessionVoice,
};

const LIMIT: Limit = plain("classroom-start", 30, HOUR);
const MAX_BODY: usize = 1_000;
const SEAT_ID_MAX: usize = 40;

/// `lines`: the voice lines the process keeps, where the opening may be made already.
pub fn routes(lines: SessionVoice) -> Router<Cx> {
    let door = Door::new("/api/classroom/sessions");
    let post = door.profile(Some(&LIMIT), move |asked| start(lines.clone(), asked));
    Router::new().route(door.path, exports().post(post).done())
}

/// Who practises. None where TypeScript answers `bad_request`: a bad tutor also refuses a learner, who names none.
fn target(body: &Map<String, Value>) -> Option<StartTarget> {
    let tutor_id = match body.get("tutorId") {
        None => None,
        Some(Value::String(id)) if !id.is_empty() && !too_long(id) && !has_nul(id) => {
            Some(id.clone())
        }
        Some(_) => return None,
    };
    if body.get("test") == Some(&Value::Bool(true)) {
        return Some(StartTarget::Test { tutor_id });
    }
    let seat = body.get("seatId")?.as_str()?;
    (utf16_len(seat) <= SEAT_ID_MAX && !has_nul(seat)).then(|| StartTarget::Seat(seat.to_owned()))
}

/// "Not before": the one refusal that says when.
fn later(refusal: &NextAtRefusal) -> Response {
    let refused = json!({ "error": refusal.code, "nextAt": refusal.next_at });
    no_store(StatusCode::CONFLICT, refused)
}

async fn start(lines: SessionVoice, asked: Asked) -> Result<Response, Refusal> {
    let body = read_capped(asked.request, MAX_BODY).await?;
    let target = target(&body).ok_or(bad_request())?;
    let (cx, me, now) = (asked.cx, asked.me.id, DbTime::now());
    let db = cx.db.clone();
    let started = db.run_to_end(async move {
        let started = match &target {
            StartTarget::Seat(seat) => start_learner_session(&cx, &lines, seat, me, now).await,
            StartTarget::Test { tutor_id } => {
                start_teacher_test(&cx, &lines, me, tutor_id.as_deref(), now).await
            }
        };
        match started {
            Ok(session) => Ok(no_store(StatusCode::OK, json!({ "session": session }))),
            Err(StartError::NextAt(refusal)) => Ok(later(&refusal)),
            Err(StartError::Api(error)) => Err(Refusal::from(error)),
        }
    });
    started.await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        extract::Request,
        http::header,
    };

    use super::*;
    use crate::refusal::NextAtCode;

    const CASES: [&str; 2] = [
        include_str!("../../tests/fixtures/area-classroom-2-heard-1.jsonl"),
        include_str!("../../tests/fixtures/area-classroom-2-heard-2.jsonl"),
    ];

    /// Which start TypeScript called with a body, or its refusal.
    #[tokio::test]
    async fn who_practises_as_in_typescript() {
        let mut seen = [0; 2];
        for line in CASES.iter().flat_map(|file| file.lines()) {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] != "start" {
                continue;
            }
            let body = case[1].as_str().unwrap().to_owned();
            let ours = match read_capped(Request::new(Body::from(body)), MAX_BODY).await {
                Err(error) => json!([null, error.status.as_u16()]),
                Ok(body) => match target(&body) {
                    None => json!([null, 400]),
                    Some(StartTarget::Seat(seat)) => json!([["seat", seat], 200]),
                    Some(StartTarget::Test { tutor_id }) => json!([["test", tutor_id], 200]),
                },
            };
            assert_eq!(ours, json!([case[2], case[3]]), "{line}");
            seen[usize::from(ours[1] == 200)] += 1;
        }
        assert!(seen[0] > 50 && seen[1] > 20, "{seen:?}");
    }

    #[test]
    fn a_nul_names_nobody() {
        for body in [
            json!({ "seatId": "a\0" }),
            json!({ "test": true, "tutorId": "\0" }),
        ] {
            assert_eq!(target(body.as_object().unwrap()), None);
        }
    }

    #[tokio::test]
    async fn not_before_as_in_typescript() {
        let mut seen = 0;
        for line in CASES.iter().flat_map(|file| file.lines()) {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] != "later" {
                continue;
            }
            let refusal = NextAtRefusal {
                code: NextAtCode::of(case[1].as_str().unwrap()).unwrap(),
                next_at: DbTime::from_millis(case[2].as_i64().unwrap()).unwrap(),
            };
            let (head, body) = later(&refusal).into_parts();
            let body = to_bytes(body, 999).await.unwrap();
            let kept = head.headers[header::CACHE_CONTROL].to_str().unwrap();
            let ours = json!([head.status.as_u16(), kept, str::from_utf8(&body).unwrap()]);
            assert_eq!(ours, json!([case[3], case[4], case[5]]));
            seen += 1;
        }
        assert_eq!(seen, 3);
    }
}
