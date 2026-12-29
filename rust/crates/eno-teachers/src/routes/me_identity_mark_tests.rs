#![allow(clippy::unwrap_used)]

use eno_trust::teachers_identity_mark::MarkState;
use serde_json::json;

use super::*;
use crate::routes::me_cover::tests::{bodies, ends, read};

/// What reaches the save, and what the visitor reads where nothing does.
#[tokio::test]
async fn bodies_as_typescript_takes_them() {
    let cases = bodies("identity-mark");
    assert!(cases.len() >= 120);
    for (case, body) in cases {
        let request = Request::new(body.clone().into());
        let read = read_json_within(request, MAX_BODY).await;
        let read = read.map_err(|fault| fault.or(code!("bad_request")));
        let found = read.and_then(|body| asked(&body).ok_or(ApiError::bad_request()));
        match found {
            Ok(asked) => {
                let mut save = json!({ "on": asked.on });
                if let Some(base) = asked.base {
                    save["base"] = serde_json::to_value(base).unwrap();
                }
                assert_eq!(save, case["save"], "{body:.200}");
                assert_eq!(asked.on, case["limited"], "{body:.200}");
            }
            Err(error) => {
                assert_eq!(case["save"], Value::Null, "{body:.200}");
                let status = error.into_response().status().as_u16();
                assert_eq!(status, case["status"], "{body:.200}");
            }
        }
    }
}

#[test]
fn the_pattern_compiles() {
    assert!(INSTANT.is_some());
}

#[tokio::test]
async fn the_ends_of_a_save() {
    for (case, end) in ends("identity-mark") {
        let done = match end.as_str() {
            "saved" => Ok(Some(MarkSaved {
                identity_mark: MarkState {
                    shown: true,
                    reason: None,
                },
                stamps: Stamps {
                    at: Some("2026-10-15T01:02:03.004Z".to_owned()),
                    withdrawn_at: None,
                },
            })),
            "none" => Ok(None),
            "conflict" => Err(SaveError::IdentityMarkConflict),
            _ => Err(SaveError::Other("boom".to_owned())),
        };
        assert_eq!(
            read(answer(done)).await,
            (case["status"].clone(), case["text"].clone())
        );
    }
}
