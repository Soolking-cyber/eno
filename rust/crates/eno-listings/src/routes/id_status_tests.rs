//! The words of every refusal, against the TypeScript route with its cores mocked (`oracle/words.ts` of the unit). The routes themselves:
//! `eno-browse/src/routes/listings_id_tests.rs`, over a database.
#![allow(clippy::unwrap_used)]

use axum::body::to_bytes;

use super::*;

type Line = (String, Option<String>, (u16, String));

#[tokio::test]
async fn a_refused_status_reads_as_in_typescript() {
    let cases = include_str!("../../tests/fixtures/one-listing-words.jsonl");
    let mut seen = 0;
    for line in cases.lines() {
        let (code, detail, expected): Line = serde_json::from_str(line).unwrap();
        let refused = Refusal {
            code: 409,
            error: code.leak(),
            detail,
        };
        let answer = status_refusal(&refused);
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 1 << 16).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert_eq!((status, body), expected, "{line}");
        seen += 1;
    }
    assert_eq!(seen, 123);
}

#[test]
fn only_a_body_that_is_no_json_stands_for_none() {
    assert_eq!(or_nothing(Err(BodyFault::Broken)).unwrap(), json!({}));
    for nothing in [json!(null), json!(0), json!(""), json!(false)] {
        assert_eq!(or_nothing(Ok(nothing)).unwrap(), json!({}));
    }
    assert_eq!(or_nothing(Ok(json!([]))).unwrap(), json!([]));
    for lost in [
        BodyFault::TooLarge,
        BodyFault::CutOff,
        BodyFault::OnlyJavaScript,
    ] {
        assert!(or_nothing(Err(lost)).is_err());
    }
}

#[test]
fn an_address_is_read_as_next_reads_it() {
    let id = |path: &str| {
        let request = Request::builder().uri(path);
        listing_id(&request.body(axum::body::Body::empty()).unwrap())
    };
    assert_eq!(id("/api/listings/a%2Fb/sold"), Some("a/b".to_owned()));
    assert_eq!(id("/api/listings/%E1%BB%87?x=/1"), Some("ệ".to_owned()));
    assert_eq!(id("/api/listings/a%00"), Some(String::new()));
    assert_eq!(id("/api/listings/%zz"), None);
    assert_eq!(id("/api/listings/%ff/save"), None);
}
