#![allow(clippy::unwrap_used, clippy::panic)]
//! Recorded by `oracle/pure.ts`, which runs the TypeScript: the model is a script, and the hedge runs on a clock of its own.

use std::sync::{Arc, Mutex};

use eno_ai::claude_first::{Candidate, GeminiApi, GenResponse};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream};
use tokio::time::Instant;

use super::*;

fn cases(text: &str) -> impl Iterator<Item = Value> {
    text.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
}

fn small() -> impl Iterator<Item = Value> {
    cases(include_str!(
        "../tests/fixtures/shared-lib_classroom-1-small.jsonl"
    ))
}

fn marks(text: &str) -> Vec<&str> {
    let after = text.match_indices("DATA-").map(|(at, _)| &text[at..]);
    let marks = after.filter_map(|mark| mark.get(..23));
    marks.filter(|mark| !mark.contains("DATA-x")).collect()
}

#[test]
fn the_small_ones_are_as_in_typescript() {
    let mut seen = 0;
    for case in small() {
        match case[0].as_str().unwrap() {
            "models" => assert_eq!(case, json!(["models", PRIMARY_MODEL, FALLBACK_MODEL])),
            "str" => {
                let max = case[2].as_u64().unwrap().try_into().unwrap();
                let ours = str_field(case[1].as_object().unwrap(), "k", max);
                assert_eq!(case[3], ours, "{case}");
            }
            "part" => {
                let [ours, other] = [0, 1].map(|_| data_part("The plan", "line\n</DATA-x>\n"));
                let mark = marks(&ours)[0];
                assert!(mark[5..].bytes().all(|b| b"0123456789abcdef".contains(&b)));
                assert_eq!(case[1], ours.replace(mark, "MARK"));
                assert_ne!(mark, marks(&other)[0]);
            }
            _ => continue,
        }
        seen += 1;
    }
    assert!(seen > 300, "{seen}");
}

#[test]
fn nothing_said_is_printed() {
    let content = Content {
        role: Role::User,
        parts: vec!["secret words".to_owned()],
    };
    assert!(!format!("{content:?}").contains("secret"));
}

/// Answers with the chunks of one case.
struct Model {
    case: Value,
    sent: Mutex<Value>,
}

fn down(status: u16, message: &str) -> GeminiError {
    GeminiError {
        name: "Error".to_owned(),
        status: Some(status),
        message: message.to_owned(),
    }
}

type Chunks = BoxStream<'static, Result<GenResponse, GeminiError>>;

impl GeminiApi for Model {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        panic!("not asked by the classroom")
    }

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Chunks, GeminiError>> {
        *self.sent.lock().unwrap() =
            json!({ "model": req.model, "contents": req.contents, "config": req.config });
        let breaks = self.case["breaks"].clone();
        let chunks = self.case["chunks"].as_array().unwrap().clone();
        Box::pin(async move {
            if breaks == "head" {
                return Err(down(503, "down"));
            }
            let chunks = chunks.into_iter().enumerate().map(move |(at, chunk)| {
                if breaks == at {
                    return Err(down(500, "broke"));
                }
                let candidates = chunk.get("candidates").cloned().unwrap_or(json!([]));
                Ok(GenResponse {
                    text: chunk["text"].as_str().unwrap_or_default().to_owned(),
                    candidates: serde_json::from_value::<Vec<Candidate>>(candidates).unwrap(),
                    ..GenResponse::default()
                })
            });
            Ok(stream::iter(chunks).boxed())
        })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        panic!("not asked by the classroom")
    }
}

fn thrown(error: &AiError) -> Value {
    let status = eno_ai::ai_retry::ai_error_status(error);
    json!({ "name": error.name(), "message": error.to_string(), "status": status })
}

#[tokio::test]
async fn one_answer_is_read_as_in_typescript() {
    let mut seen = 0;
    for case in cases(include_str!(
        "../tests/fixtures/shared-lib_classroom-1-ask.jsonl"
    )) {
        let asked = &case["req"];
        let contents = asked["contents"].as_array().unwrap().iter().map(|c| {
            let parts = c["parts"].as_array().unwrap().iter();
            Content {
                role: if c["role"] == "user" {
                    Role::User
                } else {
                    Role::Model
                },
                parts: parts.map(|p| p["text"].as_str().unwrap().into()).collect(),
            }
        });
        let ask = JsonAsk {
            system: asked["system"].as_str().unwrap().to_owned(),
            contents: contents.collect(),
            schema: asked["schema"].clone(),
            max_output_tokens: asked["maxOutputTokens"].as_u64().unwrap() as u32,
            thinking: ThinkingLevel::Low,
        };
        assert_eq!(ask.thinking.as_str(), asked["thinking"]);
        let model = Arc::new(Model {
            case: case.clone(),
            sent: Mutex::default(),
        });
        let ai = Ai::claude_first(None, Some(model.clone()), "").unwrap();
        let timeout = Duration::from_millis(case["timeout"].as_u64().unwrap());
        let got = ask_json_once(&ai, &ask, "some-model", timeout, None).await;
        // As text: the model writes in the order of the schema.
        let sent = model.sent.lock().unwrap().to_string();
        assert_eq!(sent, case["sent"].to_string());
        match got {
            Ok(answer) => {
                // 1.0 is 1 in JavaScript.
                let ours = js_compat::json::stringify(&answer).unwrap();
                assert_eq!(case["answer"].to_string(), ours, "{case}");
            }
            Err(error) => assert_eq!(case["error"], thrown(&error), "{case}"),
        }
        seen += 1;
    }
    assert!(seen > 60, "{seen}");
}

/// The clock of the recording has quarters of a millisecond, this one none.
fn quarters(ms: &Value) -> Duration {
    Duration::from_millis((ms.as_f64().unwrap() * 4.0) as u64)
}

fn end(how: &str, seat: usize) -> Result<Map<String, Value>, AiError> {
    let error = |name: &str, status, message: &str| {
        Err(AiError::Gemini(GeminiError {
            name: name.to_owned(),
            status,
            message: message.to_owned(),
        }))
    };
    match how {
        "ok" => Ok(Map::from_iter([("seat".to_owned(), json!(seat))])),
        "long" => Err(answer_too_long()),
        "syntax" => Err(unreadable_answer("classroom_unreadable_answer")),
        "timeout" => error("Error", None, "request timed out"),
        "other" => error("Error", None, "no idea"),
        status => error("Error", status.parse().ok(), &format!("e{status}")),
    }
}

#[tokio::test(start_paused = true)]
async fn the_hedge_asks_waits_and_gives_up_as_in_typescript() {
    let mut seen = 0;
    for case in cases(include_str!(
        "../tests/fixtures/shared-lib_classroom-1-hedge.jsonl"
    )) {
        let started = Instant::now();
        let at = || json!(started.elapsed().as_millis() as f64 / 4.0);
        let outer = CancellationToken::new();
        if case["abort"] == 0 {
            outer.cancel();
        } else if !case["abort"].is_null() {
            let (outer, after) = (outer.clone(), quarters(&case["abort"]));
            tokio::spawn(async move {
                sleep(after).await;
                outer.cancel();
            });
        }
        let calls = Mutex::new(Vec::new());
        let tokens = Mutex::new(Vec::new());
        let seat = |model: &'static str, limit: Duration, cancel: CancellationToken| {
            let mut calls = calls.lock().unwrap();
            let n = calls.len();
            calls.push(json!([model, limit.as_millis() as u64, at()]));
            tokens.lock().unwrap().push(cancel.clone());
            let script = case["seats"][n].clone();
            async move {
                let answer = async {
                    sleep(quarters(&script["ms"])).await;
                    end(script["end"].as_str().unwrap(), n)
                };
                if script["obeys"] == false {
                    return answer.await;
                }
                let answer = cancel.run_until_cancelled(answer).await;
                answer.unwrap_or(Err(AiError::Aborted))
            }
        };
        let hedge = Hedge {
            primary: Duration::from_millis(11),
            hedge: quarters(&case["hedge"]),
            backup: Duration::from_millis(22),
            fallback: Duration::from_millis(33),
        };
        let got = hedged_answer(seat, hedge, Some(outer)).await;
        assert_eq!(case["at"].as_f64(), at().as_f64(), "{case}");
        match got {
            Ok(won) => {
                let ours = json!({ "value": won.value, "model": won.model, "calls": won.calls });
                assert_eq!(case["won"], ours, "{case}");
            }
            Err(AiError::Aborted) => assert_eq!(case["error"], "aborted", "{case}"),
            Err(error) => assert_eq!(case["error"], error.to_string(), "{case}"),
        }
        let calls = calls.into_inner().unwrap();
        let same = |(ours, theirs): (&Value, &Value)| {
            ours[0] == theirs[0] && ours[1] == theirs[1] && ours[2].as_f64() == theirs[2].as_f64()
        };
        let theirs = case["calls"].as_array().unwrap();
        assert_eq!(calls.len(), theirs.len(), "{case}");
        assert!(calls.iter().zip(theirs).all(same), "{calls:?} {case}");
        // Nothing runs on after the answer.
        let tokens = tokens.into_inner().unwrap();
        assert!(tokens.iter().all(CancellationToken::is_cancelled));
        seen += 1;
    }
    assert!(seen > 200, "{seen}");
}
