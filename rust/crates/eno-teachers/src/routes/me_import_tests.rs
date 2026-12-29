//! What needs no database. The route itself is played by `me_tests.rs`.
#![allow(clippy::unwrap_used)]

use axum::{body::Body, response::IntoResponse};
use eno_ai::claude_first::GeminiError;

use super::*;

#[test]
fn the_notice_has_the_hash_of_the_typescript() {
    assert_eq!(*NOTICE_SHA, "996a28c72b8f5dd4");
}

#[test]
fn there_are_six_places() {
    let count = AtomicUsize::new(0);
    let mut places: Vec<_> = std::iter::from_fn(|| Place::take(&count)).collect();
    assert_eq!(places.len(), 6);
    places.pop();
    assert!(Place::take(&count).is_some());
    drop(places);
    assert_eq!(count.into_inner(), 0);
}

/// The cases of `route.test.ts`: a status decides, a name or a message never.
#[test]
fn a_failure_of_the_model_as_the_next_step() {
    let failed = |status, message: &str| {
        let error = AiError::Gemini(GeminiError {
            name: "SyntaxError".to_owned(),
            status,
            message: message.to_owned(),
        });
        let error = model_failure(&error);
        let said = format!("{error:?}");
        assert!(!said.contains("secret"), "{said}");
        (error.status.as_u16(), error)
    };
    for (status, code, text) in [
        (Some(400), 422, "import_unreadable"),
        (Some(422), 422, "import_unreadable"),
        (Some(413), 413, "import_too_long"),
        (Some(503), 502, "import_failed"),
        (Some(429), 502, "import_failed"),
        (None, 502, "import_failed"),
    ] {
        let (got, error) = failed(status, "a secret of the CV");
        assert_eq!(got, code);
        assert_eq!(error.code, ApiError::new(error.code, error.status).code);
        assert!(format!("{:?}", error.code).contains(text));
        assert_eq!(error.into_response().status().as_u16(), code);
    }
}

/// The answers keep the order of the form, and only those the import found.
#[test]
fn only_what_was_found_is_answered() {
    let now = OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000);
    assert!(answers(&json!({ "isCv": false }), now).is_none());
    let (_, fields) = answers(&json!({ "isCv": true }), now).unwrap();
    assert!(fields.is_empty());
    let raw = json!({ "isCv": true, "subjects": ["ielts"], "ageGroups": ["kids"], "nationalityCode": "gb" });
    let (_, fields) = answers(&raw, now).unwrap();
    let names: Vec<&String> = fields.keys().collect();
    assert_eq!(names, ["subjects", "ageGroups", "nationality"]);
}

fn status(refused: Result<Bytes, Refusal>) -> u16 {
    match refused {
        Err(Refusal::Code(error)) => error.status.as_u16(),
        _ => 0,
    }
}

#[tokio::test(start_paused = true)]
async fn a_body_that_trickles_in_has_a_minute() {
    let started = tokio::time::Instant::now();
    let silent =
        Body::from_stream(futures_util::stream::pending::<Result<Bytes, std::io::Error>>());
    assert_eq!(status(body_in_time(Request::new(silent)).await), 408);
    assert_eq!(started.elapsed().as_secs(), 60);
    let large = Body::from(vec![0; MAX_BODY + 1]);
    assert_eq!(status(body_in_time(Request::new(large)).await), 413);
    let fits = Body::from(vec![0; MAX_BODY]);
    let read = body_in_time(Request::new(fits)).await;
    assert_eq!(read.ok().map(|body| body.len()), Some(MAX_BODY));
}

/// After its time a lock can be another request's.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_lock_is_taken_off_by_its_own_token_only() {
    let url = std::env::var("AREA_TEACHERS_2_DB").unwrap();
    let mine = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(mine, "not a throwaway database");
    let config = eno_db::DbConfig::new(&url).unwrap();
    let db = Db::open(&config.role_check(eno_db::RoleCheck::Off)).unwrap();
    let key = format!("teacher-import:busy:{}", random_id().unwrap());
    let set = db.kv().set_if_absent(&key, &"another", Some(BUSY)).await;
    assert!(set.unwrap());
    unlock(&db, &key, "mine").await.unwrap();
    assert_eq!(db.kv().get(&key).await.unwrap(), Some(json!("another")));
    unlock(&db, &key, "another").await.unwrap();
    assert_eq!(db.kv().get::<Value>(&key).await.unwrap(), None);
}
