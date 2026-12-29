//! `persona_ai.rs` against what `oracle/pure.ts` recorded.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eno_ai::claude_first::{CallOpts, Candidate, GeminiApi, GeminiError, GenRequest, GenResponse};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, StreamExt};
use serde_json::json;
use tokio::time::{Instant, sleep};

use super::*;
use crate::limits::tests::recorded;
use crate::persona::parse_traits;

#[test]
fn the_gate_is_as_in_typescript() {
    let sample = include_str!("../tests/fixtures/area-classroom-3-persona.jsonl");
    let cases = recorded("persona", sample);
    assert!(cases.len() > 100);
    for case in cases {
        let ours = match accept_persona(case[1].as_object().unwrap()) {
            Ok((persona, greeting)) => {
                json!({ "ok": true, "persona": persona, "greeting": greeting })
            }
            Err(reason) => json!({ "ok": false, "reason": reason }),
        };
        assert_eq!(ours, case[2], "{case}");
    }
}

#[test]
fn the_contract_is_read() {
    let contract = read().unwrap();
    assert!(
        contract
            .instruction
            .starts_with("You write the CHARACTER NOTE")
    );
    assert_eq!(contract.schema["required"], json!(["persona", "greeting"]));
}

/// Each call is answered with a status or a text, the last one again and again.
#[derive(Clone)]
struct Script {
    answers: Vec<Value>,
    asked: Arc<Mutex<Vec<Value>>>,
}

type Chunks = BoxStream<'static, Result<GenResponse, GeminiError>>;

/// The mark of a call is made by chance.
fn unmark(text: &str) -> String {
    let mark = text
        .split(['<', '>'])
        .find(|part| part.starts_with("DATA-") && part.len() == 23);
    mark.map_or_else(|| text.to_owned(), |mark| text.replace(mark, "DATA-M"))
}

impl GeminiApi for Script {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        unreachable!("it is streamed")
    }

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        opts: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Chunks, GeminiError>> {
        assert!(opts.cancel.is_some());
        let mut config = req.config.clone();
        assert_eq!(config["systemInstruction"], CONTRACT.instruction.as_str());
        assert_eq!(config["responseSchema"], CONTRACT.schema);
        config["systemInstruction"] = "I".into();
        config["responseSchema"] = "S".into();
        let mut contents = req.contents.clone();
        let data = &mut contents[0]["parts"][0]["text"];
        *data = unmark(data.as_str().unwrap()).into();
        let mut asked = self.asked.lock().unwrap();
        asked.push(json!({ "model": req.model, "contents": contents, "config": config }));
        let answer = self.answers[asked.len().min(self.answers.len()) - 1].clone();
        Box::pin(async move {
            let text = match answer {
                Value::Number(status) => {
                    return Err(GeminiError {
                        name: "ApiError".to_owned(),
                        status: status.as_u64().and_then(|s| u16::try_from(s).ok()),
                        message: "down".to_owned(),
                    });
                }
                Value::String(text) => text,
                answer => answer.to_string(),
            };
            let end = Candidate {
                finish_reason: Some("STOP".to_owned()),
                ..Candidate::default()
            };
            let last = GenResponse {
                text,
                candidates: vec![end],
                ..GenResponse::default()
            };
            Ok(stream::iter([Ok(last)]).boxed())
        })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        unreachable!("nothing is counted")
    }
}

/// Each call is answered after some seconds or never; the last one again and again. `asked`: when, on the clock of the test, and which model.
#[derive(Clone)]
struct Slow {
    script: Vec<Value>,
    begun: Instant,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl GeminiApi for Slow {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        unreachable!("it is streamed")
    }

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        opts: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Chunks, GeminiError>> {
        let mut asked = self.asked.lock().unwrap();
        asked.push(json!([self.begun.elapsed().as_secs_f64(), req.model]));
        let step = self.script[asked.len().min(self.script.len()) - 1].clone();
        let limit = req.config["httpOptions"]["timeout"].as_u64().unwrap();
        let gone = opts.cancel.clone().unwrap();
        let failed = |name: &str, status, message: &str| GeminiError {
            name: name.to_owned(),
            status,
            message: message.to_owned(),
        };
        Box::pin(async move {
            let answer = async {
                match step[0].as_f64() {
                    Some(seconds) => sleep(Duration::from_secs_f64(seconds)).await,
                    None => std::future::pending().await,
                }
            };
            let late = "exception AbortError: The operation was aborted. sending request";
            tokio::select! {
                () = answer => {}
                () = sleep(Duration::from_millis(limit)) => return Err(failed("Error", None, late)),
                () = gone.cancelled() => return Err(failed("AbortError", None, "aborted")),
            }
            if let Some(status) = step[1].as_u64() {
                return Err(failed("ApiError", u16::try_from(status).ok(), "down"));
            }
            let end = Candidate {
                finish_reason: Some("STOP".to_owned()),
                ..Candidate::default()
            };
            let last = GenResponse {
                text: step[1].to_string(),
                candidates: vec![end],
                ..GenResponse::default()
            };
            Ok(stream::iter([Ok(last)]).boxed())
        })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        unreachable!("nothing is counted")
    }
}

/// `oracle/hedge.ts` ran on the real clock; here it is the clock of the test.
#[tokio::test(start_paused = true)]
async fn another_model_is_asked_when_typescript_asks_it() {
    let sample = include_str!("../tests/fixtures/area-classroom-3-hedge.jsonl");
    let near = |ours: &Value, theirs: &Value| {
        let (ours, theirs) = (ours.as_f64().unwrap(), theirs.as_f64().unwrap());
        (ours - theirs).abs() < 0.3
    };
    let mut seen = 0;
    for line in sample.lines() {
        let case: Value = js_compat::json::parse(line).unwrap();
        let slow = Slow {
            script: case["script"].as_array().unwrap().clone(),
            begun: Instant::now(),
            asked: Arc::default(),
        };
        let ai = Ai::claude_first(None, Some(Arc::new(slow.clone())), "unused").unwrap();
        let req = PersonaRequest {
            avatar_name: String::new(),
            traits: parse_traits(&json!({})),
            facts: Vec::new(),
            own_text: String::new(),
        };
        let draft = draft_persona(&ai, &req).await;
        let ends = json!(slow.begun.elapsed().as_secs_f64());
        let ours = match draft {
            PersonaDraft::Ok { .. } => json!([true, null, null]),
            PersonaDraft::Model { calls } => json!([false, "model", calls]),
            PersonaDraft::Rejected { calls, .. } => json!([false, "rejected", calls]),
        };
        let asked = slow.asked.lock().unwrap().clone();
        let theirs = case["asked"].as_array().unwrap();
        let mut both = asked.iter().zip(theirs);
        let same = asked.len() == theirs.len()
            && both.all(|(ours, theirs)| near(&ours[0], &theirs[0]) && ours[1] == theirs[1]);
        assert!(
            same && near(&ends, &case["ends"]),
            "{line}\n{asked:?} {ends}"
        );
        let theirs = json!([case["ok"], case["failure"], case["calls"]]);
        assert_eq!(ours, theirs, "{line}");
        seen += 1;
    }
    assert!(seen > 10, "{seen}");
}

#[tokio::test]
async fn a_draft_asks_and_ends_as_in_typescript() {
    let sample = include_str!("../tests/fixtures/area-classroom-3-drafts.jsonl");
    let cases = recorded("drafts", sample);
    assert!(cases.len() > 25);
    for case in cases {
        let (req, want) = (&case[1]["req"], &case[2]);
        let facts = req["facts"].as_array().unwrap();
        let req = PersonaRequest {
            avatar_name: req["avatarName"].as_str().unwrap().to_owned(),
            traits: parse_traits(&req["traits"]),
            facts: facts
                .iter()
                .map(|f| f.as_str().unwrap().to_owned())
                .collect(),
            own_text: req["ownText"].as_str().unwrap().to_owned(),
        };
        let script = Script {
            answers: case[1]["script"].as_array().unwrap().clone(),
            asked: Arc::default(),
        };
        let ai = Ai::claude_first(None, Some(Arc::new(script.clone())), "unused").unwrap();
        let ours = match draft_persona(&ai, &req).await {
            // How many calls it took is seen in `asked`.
            PersonaDraft::Ok { persona, greeting } => {
                json!({ "ok": true, "persona": persona, "greeting": greeting, "calls": want["draft"]["calls"] })
            }
            PersonaDraft::Model { calls } => {
                json!({ "ok": false, "failure": "model", "calls": calls })
            }
            PersonaDraft::Rejected { reason, calls } => {
                json!({ "ok": false, "failure": "rejected", "reason": reason, "calls": calls })
            }
        };
        assert_eq!(ours, want["draft"], "{}", case[1]["script"]);
        let asked = Value::from(script.asked.lock().unwrap().clone());
        assert_eq!(asked, want["asked"], "{}", case[1]["script"]);
    }
}
