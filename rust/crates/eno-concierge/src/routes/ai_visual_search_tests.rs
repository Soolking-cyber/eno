#![allow(clippy::unwrap_used)]

use axum::{body::Body, extract::Request};
use js_compat::base64;
use serde_json::{Value, json};

use super::super::{
    ai_classify::tests::{Sharp, form_with_photo, who},
    ai_rephrase::tests::{
        DATABASE, NO_DATABASE, Prompts, SIGNED_OUT, Visitor, database, model, norm, read,
    },
};
use super::*;

const CASES: [&str; 2] = [
    include_str!("../../tests/fixtures/area-ai-2-visual-search-1.jsonl"),
    include_str!("../../tests/fixtures/area-ai-2-visual-search-2.jsonl"),
];

#[tokio::test]
async fn answers_as_the_typescript() {
    let mut prompts = Prompts::default();
    let mut n = 0;
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let case = js_compat::json::parse(line).unwrap();
        let (ai, asked) = model(case["case"]["model"].as_str());
        let mut request = Request::builder().method("POST");
        let kind = case["case"]["type"].as_str().unwrap();
        if !kind.is_empty() {
            request = request.header("content-type", kind);
        }
        let body = base64::decode_lenient(case["case"]["body"].as_str().unwrap());
        let request = request.body(Body::from(body)).unwrap();
        let response = answer(&ai, &Sharp, async { Ok(()) }, &who(), request).await;
        let (status, out) = read(response).await;
        assert_eq!(json!(status), case["status"], "{line}");
        // Where JavaScript cuts a character in half it writes the half; Rust writes U+FFFD.
        let theirs = case["out"].as_str().unwrap().replace("\\ud835", "\u{fffd}");
        assert_eq!(out, theirs, "{line}");
        let mut calls = Vec::new();
        for call in case["calls"].as_array().unwrap() {
            let mut call = call[1].clone();
            let text = prompts.open(&call["contents"][0]["parts"][1]["text"]);
            call["contents"][0]["parts"][1]["text"] = text.into();
            // The schema was recorded as its text: the order of its keys reaches the model.
            let schema = call["config"]["responseSchema"]
                .as_str()
                .unwrap()
                .to_owned();
            call["config"]["responseSchema"] = serde_json::from_str(&schema).unwrap();
            calls.push((norm(&call), schema));
        }
        let asked: Vec<(Value, String)> = asked
            .lock()
            .unwrap()
            .iter()
            .map(|a| (norm(a), a["config"]["responseSchema"].to_string()))
            .collect();
        assert_eq!(asked, calls, "{line}");
        n += 1;
    }
    assert!(n >= 136, "{n}");
}

fn upload(photo: &str) -> Request {
    let head = "--b\r\ncontent-disposition: form-data; name=\"file\"; filename=\"1\"\r\ncontent-type: image/jpeg\r\n\r\n";
    let end = format!("{photo} and more\r\n--b--\r\n");
    let body = [head.as_bytes(), b"\xff\xd8\xff\xe0", end.as_bytes()].concat();
    Request::builder()
        .method("POST")
        .header("content-type", "multipart/form-data; boundary=b")
        .body(Body::from(body))
        .unwrap()
}

/// As when no model answers, and not "this is no photo".
#[tokio::test]
async fn without_the_photo_process_the_photo_is_not_called_bad() {
    for (photo, status, said) in [
        ("GONE", 502, r#"{"error":"ai_failed"}"#),
        ("BROKEN", 400, r#"{"error":"decode_failed"}"#),
    ] {
        let (ai, asked) = model(None);
        let response = answer(&ai, &Sharp, async { Ok(()) }, &who(), upload(photo)).await;
        assert_eq!(read(response).await, (status, said.to_owned()));
        assert!(asked.lock().unwrap().is_empty());
    }
}

/// An ordinary photo, one of the size the route promises, and one beyond it.
#[tokio::test]
async fn a_photo_may_have_twelve_megabytes() {
    let found = r#"{"query":"a","category":null,"brand":null}"#;
    let (too_big, bad) = (r#"{"error":"too_big"}"#, r#"{"error":"bad_request"}"#);
    for (size, status, said) in [
        (300_000, 200, found),
        (12 << 20, 200, found),
        (13 << 20, 400, too_big),
        ((13 << 20) + 1, 400, bad),
    ] {
        let (ai, _) = model(Some(r#"{"query":"a"}"#));
        let request = form_with_photo(size);
        let response = answer(&ai, &Sharp, async { Ok(()) }, &who(), request).await;
        assert_eq!(read(response).await, (status, said.to_owned()), "{size}");
    }
}

#[tokio::test]
async fn without_a_model_nobody_is_asked_who_they_are() {
    let visitor = Visitor::new(NO_DATABASE, &[]).await;
    let routes = routes(Sharp, visitor.clients());
    let got = visitor.post(&routes, PATH, true, "").await;
    let expected = r#"{"error":"ai_unavailable"}"#;
    assert_eq!(got, (503, Vec::new(), expected.to_owned()));
}

/// No request of this test gets as far as the model.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_an_account_and_ten_times_an_hour() {
    let _turn = DATABASE.lock().await;
    let visitor = Visitor::new(&database(), &[("GEMINI_API_KEY", "k")]).await;
    let routes = routes(Sharp, visitor.clients());
    let got = visitor.post(&routes, PATH, false, "no form").await;
    assert_eq!(got, (401, Vec::new(), SIGNED_OUT.to_owned()));
    let cookies = vec![visitor.fresh.clone()];
    let bad = r#"{"error":"bad_request"}"#.to_owned();
    for n in 0..10 {
        let got = visitor.post(&routes, PATH, true, "no form").await;
        assert_eq!(got, (400, cookies.clone(), bad.clone()), "{n}");
    }
    let got = visitor.post(&routes, PATH, true, "no form").await;
    let limited = r#"{"error":"rate_limited"}"#.to_owned();
    assert_eq!(got, (429, cookies, limited));
}
