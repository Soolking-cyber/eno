#![allow(clippy::unwrap_used)]

use axum::{body::Body, extract::Request};
use js_compat::base64;
use serde_json::{Value, json};

use super::super::ai_rephrase::tests::{
    DATABASE, NO_DATABASE, Prompts, SIGNED_OUT, Visitor, database, model, norm, read,
};
use super::*;

/// As the recording's `sharp`.
struct Sharp;

impl Pixels for Sharp {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        if photo.windows(6).any(|w| w == b"BROKEN") {
            return Err(PhotoError::Refused("corrupt".to_owned()));
        }
        if photo.windows(4).any(|w| w == b"GONE") {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        Ok(format!("JPEG:{}", photo.len()).into_bytes())
    }
}

/// As when no model answers, and not "this is no photo".
#[tokio::test]
async fn without_the_photo_process_the_photo_is_not_called_bad() {
    for (photo, status, said) in [
        ("GONE", 502, r#"{"error":"ai_failed"}"#),
        (
            "BROKEN",
            400,
            r#"{"error":"decode_failed","type":"image/jpeg"}"#,
        ),
    ] {
        let (ai, asked) = model(None);
        let head = "--b\r\ncontent-disposition: form-data; name=\"file\"; filename=\"1\"\r\ncontent-type: image/jpeg\r\n\r\n";
        let end = format!("{photo} and more\r\n--b--\r\n");
        let body = [head.as_bytes(), b"\xff\xd8\xff\xe0", end.as_bytes()].concat();
        let request = Request::builder()
            .method("POST")
            .header("content-type", "multipart/form-data; boundary=b")
            .body(Body::from(body))
            .unwrap();
        let response = answer(&ai, &Sharp, async { Ok(()) }, request).await;
        assert_eq!(read(response).await, (status, said.to_owned()));
        assert!(asked.lock().unwrap().is_empty());
    }
}

const CASES: [&str; 3] = [
    include_str!("../../tests/fixtures/area-ai-1-classify-1.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-classify-2.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-classify-3.jsonl"),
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
        let response = answer(&ai, &Sharp, async { Ok(()) }, request).await;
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
    assert!(n >= 110, "{n}");
}

#[tokio::test]
async fn without_a_model_nobody_is_asked_who_they_are() {
    let visitor = Visitor::new(NO_DATABASE, &[]).await;
    let routes = routes(Sharp, visitor.clients());
    let got = visitor.post(&routes, PATH, true, "").await;
    let expected = r#"{"error":"ai_unavailable"}"#;
    assert_eq!(got, (503, Vec::new(), expected.to_owned()));
}

/// No request of this test gets as far as the model: a body that is no form is the bare 500 of the route.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_guest_may_ask_ten_times_a_day() {
    let _turn = DATABASE.lock().await;
    let visitor = Visitor::new(&database(), &[("GEMINI_API_KEY", "k")]).await;
    let routes = routes(Sharp, visitor.clients());
    for n in 0..10 {
        let got = visitor.post(&routes, PATH, false, "no form").await;
        assert_eq!(got, (500, Vec::new(), String::new()), "{n}");
    }
    let got = visitor.post(&routes, PATH, false, "no form").await;
    assert_eq!(got, (401, Vec::new(), SIGNED_OUT.to_owned()));
    // The account has a limit of its own.
    let got = visitor.post(&routes, PATH, true, "no form").await;
    assert_eq!(got, (500, vec![visitor.fresh.clone()], String::new()));
}
