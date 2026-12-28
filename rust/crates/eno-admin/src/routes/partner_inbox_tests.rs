//! The two answers this file writes itself. The whole route is held against TypeScript in
//! `partner_inbox_route_tests.rs`.

use axum::body::to_bytes;
use serde_json::json;

use super::*;

async fn told(answer: Response) -> (u16, Vec<(String, String)>, String) {
    let status = answer.status().as_u16();
    let headers = answer.headers().iter();
    let mut headers: Vec<(String, String)> = headers
        .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
        .collect();
    headers.sort();
    let body = to_bytes(answer.into_body(), 1 << 16).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

fn expected(status: u16, text: &str) -> (u16, Vec<(String, String)>, String) {
    let headers = [
        ("cache-control", "private, no-store"),
        ("content-type", eno_guard::JSON_CONTENT_TYPE),
    ];
    let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned()));
    (status, headers.to_vec(), text.to_owned())
}

#[tokio::test]
async fn a_stranger_is_forbidden_and_the_answer_is_not_kept() {
    assert_eq!(
        told(forbidden()).await,
        expected(403, r#"{"error":"Forbidden"}"#)
    );
}

#[tokio::test]
async fn only_the_number_of_chats_leaves() {
    for chats in [0_i64, 2, 5_000_000_000] {
        let counted =
            json!({ "shops": [{ "name": "a shop" }], "unreadChats": chats, "unreadMessages": 9 });
        let got = told(answer(Ok::<_, String>(counted))).await;
        assert_eq!(got, expected(200, &format!(r#"{{"unreadChats":{chats}}}"#)));
    }
}

#[tokio::test]
async fn a_count_that_fails_is_an_empty_500() {
    let failures = [
        Err("database down".to_owned()),
        Ok(json!({})),
        Ok(json!({ "unreadChats": "2" })),
    ];
    for counted in failures {
        let got = told(answer(counted)).await;
        assert_eq!(got, (500, Vec::new(), String::new()));
    }
}
