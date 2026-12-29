#![allow(clippy::unwrap_used)]

use axum::response::IntoResponse;

use super::*;
use crate::routes::me_cover::tests::bodies;

/// Which bodies are one of the two shapes, and whether the limit is asked.
#[tokio::test]
async fn bodies_as_typescript_takes_them() {
    let cases = bodies("cover-zalo");
    assert!(cases.len() >= 80);
    for (case, body) in cases {
        let read = read_json_within(Request::new(body.clone().into()), MAX_BODY).await;
        let read = read.map_err(|fault| fault.or(code!("bad_request")));
        match read.and_then(|body| asked(&body).ok_or(ApiError::bad_request())) {
            Ok(on) => assert_eq!(
                (on.into(), on),
                (case["save"]["on"].clone(), case["limited"] == true),
                "{body:.200}"
            ),
            Err(error) => {
                assert_eq!(case["save"], Value::Null, "{body:.200}");
                let status = error.into_response().status().as_u16();
                assert_eq!(status, case["status"], "{body:.200}");
            }
        }
    }
}
