//! Against `oracle/pure.ts`: the request to the model and the answers of the TypeScript route for the same text of the model.

use std::sync::{Arc, Mutex};

use axum::{
    body::{Body, to_bytes},
    http::Method,
};
use eno_ai::claude_first::{GeminiApi, GeminiError, GenResponse, claude_first};
use eno_base::gemini_model::CLAUDE_MODEL;
use eno_core::cx::Config;
use eno_db::BoxFuture;
use futures_util::stream::BoxStream;

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-admin-brands-1-ai.jsonl");
const REQUEST: &str = include_str!("../../tests/fixtures/area-admin-brands-1-request.jsonl");

/// Answers every request with one text, or fails, and keeps what was asked.
struct Double {
    text: Option<String>,
    asked: Arc<Mutex<Vec<GenRequest>>>,
}

impl GeminiApi for Double {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(req.clone());
            match &self.text {
                Some(text) => Ok(GenResponse {
                    text: text.clone(),
                    ..GenResponse::default()
                }),
                None => Err(GeminiError {
                    name: "Error".to_owned(),
                    status: None,
                    message: "down".to_owned(),
                }),
            }
        })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        Box::pin(async { panic!("not a stream") })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async { panic!("no count") })
    }
}

fn double(text: Option<&str>) -> (Ai, Arc<Mutex<Vec<GenRequest>>>) {
    let asked = Arc::default();
    let double = Double {
        text: text.map(str::to_owned),
        asked: Arc::clone(&asked),
    };
    let env = AiEnv::new(Arc::new(Config::default()));
    let ai = claude_first(&env, Some(Arc::new(double)), CLAUDE_MODEL).unwrap();
    (ai, asked)
}

async fn send(ai: Option<&Ai>, body: &str) -> (u16, String) {
    let request = Request::builder()
        .method(Method::POST)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let answer = suggest(ai, request).await.into_response();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// The answers that need `normalizeBrand` or the logos, or the others.
async fn replay(with_names: bool) -> usize {
    let mut compared = 0;
    for line in CASES.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if (case["status"] == 200) != with_names {
            continue;
        }
        let body = case["body"].as_str().unwrap();
        let (ai, asked) = double(case["text"].as_str());
        let (status, answer) = send(Some(&ai), body).await;
        assert_eq!(json!(status), case["status"], "{line}");
        // A cut through a pair of surrogates: TypeScript sends the half as an escape, Rust U+FFFD.
        let theirs = case["answer"].as_str().unwrap();
        let theirs = theirs.replace("\\ud83d", "\u{fffd}");
        assert_eq!(answer, theirs, "{line}");
        assert_eq!(
            json!(!asked.lock().unwrap().is_empty()),
            case["asked"],
            "{line}"
        );
        compared += 1;
    }
    compared
}

#[tokio::test]
async fn a_refusal_is_the_one_of_typescript() {
    let compared = replay(false).await;
    assert!(compared > 12, "{compared}");
}

#[tokio::test]
async fn a_suggestion_is_the_one_of_typescript() {
    if !eno_base::brand_icons::has_drawings() {
        eprintln!("built without the package simple-icons: nothing was tested");
        return;
    }
    let compared = replay(true).await;
    assert!(compared > 20, "{compared}");
}

#[tokio::test]
async fn no_model_is_said_before_the_body_is_read() {
    let answer = send(None, "nope").await;
    assert_eq!(answer, (503, r#"{"error":"ai_unavailable"}"#.to_owned()));
}

#[tokio::test]
async fn a_failed_call_is_ai_failed() {
    let (ai, _) = double(None);
    let answer = send(Some(&ai), r#"{"name":"x"}"#).await;
    assert_eq!(answer, (502, r#"{"error":"ai_failed"}"#.to_owned()));
}

#[test]
fn the_model_is_asked_as_typescript_asks() {
    let theirs: Value = serde_json::from_str(REQUEST.trim()).unwrap();
    // The last recording: the name with quotes, a percent sign and braces.
    let ours = request_for(r#"appl "iphone" 100% {x}"#);
    let ours = json!({ "model": ours.model, "contents": ours.contents, "config": ours.config });
    assert_eq!(ours.to_string(), theirs.to_string());
}
