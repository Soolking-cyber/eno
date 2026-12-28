//! What `oracle/pure.ts` recorded: the question, what an answer means, and the timing on a clock of its own.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::AtomicI64;
use std::sync::{Arc, Mutex};

use eno_ai::claude_first::{Candidate, GeminiApi, GenResponse};
use eno_db::BoxFuture;
use futures_util::stream::BoxStream;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use tokio::time::{Instant, sleep};

use super::*;
use crate::bio_context::teacher_bio_request;

fn recorded() -> Value {
    // Half an emoji is U+FFFD in Rust (decision 24).
    js_json::parse(include_str!(
        "../tests/fixtures/area-teachers-3-bio-ask.json"
    ))
    .unwrap()
}

fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn fallback(name: &Value) -> BioFallback {
    match name.as_str().unwrap() {
        "English" => BioFallback::English,
        _ => BioFallback::Vietnamese,
    }
}

#[test]
fn the_instruction_is_the_one_of_the_typescript() {
    let text = &QUESTION.as_ref().unwrap().instruction;
    assert_eq!((text.encode_utf16().count(), text.len()), (5306, 5350));
    let hash: String = Sha256::digest(text)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        hash,
        "0d81a228db710686378847b4bf3b59d45c83f557c8a8e0fce14e3d7b9f94c443"
    );
}

#[test]
fn the_question_is_the_one_of_the_typescript() {
    let recorded = recorded();
    let got = request(&json!("C"), "M", Duration::from_millis(1)).unwrap();
    let got = json!({ "model": got.model, "contents": got.contents, "config": got.config });
    assert_eq!(got.to_string(), recorded["request"][0].to_string());
    let cases = recorded["contents"].as_array().unwrap();
    assert!(cases.len() > 30);
    for case in cases {
        let request = teacher_bio_request(&case[0], 2026);
        let retry: Option<BioRejection> = read(&case[2]);
        let got = contents_with(&request, fallback(&case[1]), retry, &"0".repeat(18));
        assert_eq!(got.to_string(), case[3].to_string());
    }
}

#[test]
fn each_question_has_marks_of_its_own() {
    let request = teacher_bio_request(&json!({}), 2026);
    let mark = || {
        let contents = bio_contents(&request, BioFallback::English, None).unwrap();
        let text = contents[0]["parts"][0]["text"].as_str().unwrap().to_owned();
        let (_, rest) = text.split_once("<BIO-").unwrap();
        rest.split_once('>').unwrap().0.to_owned()
    };
    let (one, two) = (mark(), mark());
    assert_eq!(one.len(), 18);
    assert!(one.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(one, two);
}

/// Gemini on this machine: one answer for every question.
struct Says(GenResponse);

impl GeminiApi for Says {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async { Ok(self.0.clone()) })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        unreachable!()
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        unreachable!()
    }
}

#[tokio::test]
async fn an_answer_means_what_it_means_in_typescript() {
    let recorded = recorded();
    let cases = recorded["answers"].as_array().unwrap();
    assert!(cases.len() > 50);
    for case in cases {
        let finish_reason: Option<String> = read(&case[1]);
        let candidates = finish_reason.into_iter().map(|reason| Candidate {
            finish_reason: Some(reason),
            ..Candidate::default()
        });
        let answer = GenResponse {
            text: case[0].as_str().unwrap().to_owned(),
            candidates: candidates.collect(),
            ..GenResponse::default()
        };
        let ai = Ai::claude_first(None, Some(Arc::new(Says(answer))), "none").unwrap();
        let got = ai.ask(&json!("C"), GEMINI_MODEL, RETRY_LIMIT).await;
        let got = match got {
            Ok(text) => json!({ "ok": text }),
            Err(error) => {
                let status = eno_ai::ai_retry::ai_error_status(&error);
                assert_eq!(is_retryable_ai_error(&error), status.is_none());
                json!({ "name": error.name(), "message": error.to_string(), "status": status })
            }
        };
        assert_eq!(got, case[2], "{case}");
    }
}

/// Answers as planned, and notes when it was asked and when a question was given up.
struct Plan {
    started: Instant,
    steps: Vec<(u64, String)>,
    say: Value,
    asked: Mutex<Vec<Value>>,
    given_up: Arc<Mutex<Vec<Value>>>,
}

struct Open {
    number: usize,
    started: Instant,
    given_up: Option<Arc<Mutex<Vec<Value>>>>,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(given_up) = &self.given_up {
            let at = ms(self.started);
            given_up.lock().unwrap().push(json!([self.number, at]));
        }
    }
}

fn ms(since: Instant) -> u64 {
    since.elapsed().as_millis().try_into().unwrap()
}

impl AskBio for Plan {
    async fn ask(
        &self,
        contents: &Value,
        model: &'static str,
        limit: Duration,
    ) -> Result<String, AiError> {
        let number = {
            let mut asked = self.asked.lock().unwrap();
            let limit: u64 = limit.as_millis().try_into().unwrap();
            let ask = contents[0]["parts"][1]["text"].as_str().unwrap();
            asked.push(json!([
                ms(self.started),
                model,
                limit,
                ask.encode_utf16().count()
            ]));
            asked.len() - 1
        };
        let mut open = Open {
            number,
            started: self.started,
            given_up: Some(Arc::clone(&self.given_up)),
        };
        let (delay, kind) = &self.steps[number];
        let delay = Duration::from_millis(*delay);
        sleep(delay.min(limit)).await;
        open.given_up = None;
        let error = |name: &str, status, message: &str| {
            Err(AiError::Gemini(GeminiError {
                name: name.to_owned(),
                status,
                message: message.to_owned(),
            }))
        };
        if delay > limit {
            return error("TimeoutError", None, "late");
        }
        match kind.as_str() {
            "unread" => error("SyntaxError", None, "unread"),
            failed if failed.starts_with('e') && failed != "empty" => {
                error("Error", failed[1..].parse().ok(), failed)
            }
            text => Ok(self.say[text].as_str().unwrap().to_owned()),
        }
    }
}

/// `AREA_TEACHERS_3_FULL`: the folder with the whole recordings, unpacked.
#[tokio::test(start_paused = true)]
async fn the_timing_is_the_one_of_the_typescript() {
    let text = std::env::var("AREA_TEACHERS_3_FULL").map_or_else(
        |_| include_str!("../tests/fixtures/area-teachers-3-bio-time.jsonl").to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/bio-time.jsonl")).unwrap(),
    );
    let ask = recorded();
    // Its first case is the teacher the plans are about.
    let request = teacher_bio_request(&ask["contents"][0][0], 2026);
    let mut lines = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let say = lines.next().unwrap();
    let mut played = 0;
    for case in lines {
        let plan = Plan {
            started: Instant::now(),
            steps: read(&case["plan"]),
            say: say.clone(),
            asked: Mutex::default(),
            given_up: Arc::default(),
        };
        // The clock jumps after its first reading, as in the recording.
        let extra = case["extra"].as_i64().unwrap();
        let (started, looks) = (plan.started, AtomicI64::new(0));
        let now = move || {
            let jump = extra * looks.fetch_add(1, Ordering::Relaxed).min(1);
            i64::try_from(ms(started)).unwrap() + jump
        };
        let got = rewrite_teacher_bio(&plan, &request, BioFallback::English, now).await;
        assert_eq!(case["done"], ms(plan.started), "{case}");
        let got = match got {
            BioRewrite::Ok { bio, model, calls } => {
                let texts = say.as_object().unwrap();
                let name = texts.iter().find(|(_, text)| **text == bio).unwrap().0;
                json!({ "ok": true, "model": model, "calls": calls, "bio": name })
            }
            BioRewrite::Model { calls, error } => {
                json!({ "ok": false, "failure": "model", "calls": calls, "error": error.to_string() })
            }
            BioRewrite::Rejected { reason, calls } => {
                json!({ "ok": false, "failure": "rejected", "reason": reason, "calls": calls })
            }
        };
        assert_eq!(got, case["result"], "{case}");
        assert_eq!(json!(*plan.asked.lock().unwrap()), case["log"], "{case}");
        assert_eq!(
            json!(*plan.given_up.lock().unwrap()),
            case["cancelled"],
            "{case}"
        );
        played += 1;
    }
    assert!(played > 200);
}

#[test]
fn nothing_prints_the_text() {
    let done = BioRewrite::Ok {
        bio: "secret".into(),
        model: GEMINI_MODEL,
        calls: 1,
    };
    assert!(!format!("{done:?}").contains("secret"));
}
