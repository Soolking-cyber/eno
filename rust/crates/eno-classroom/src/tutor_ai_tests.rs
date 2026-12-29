#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_ai::claude_first::{Candidate, GeminiApi, GeminiError, GenResponse};
use eno_db::BoxFuture;
use eno_fetch::{Fetch, HangUp};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

use super::*;

/// The kept cases, or all of them from `ORACLE_FULL` (the unpacked `oracle/full`).
fn cases(name: &str, kept: &'static str) -> Vec<Value> {
    let all = std::env::var("ORACLE_FULL")
        .ok()
        .map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    all.as_deref()
        .unwrap_or(kept)
        .lines()
        .map(|line| json::parse(line).unwrap())
        .collect()
}

macro_rules! recorded {
    ($name:literal) => {
        cases(
            $name,
            include_str!(concat!(
                "../tests/fixtures/shared-lib_classroom-8-",
                $name,
                ".jsonl"
            )),
        )
    };
}

fn text_of(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(text_of).collect()
}

fn band(v: &Value) -> AgeBand {
    let word = v.as_str().unwrap();
    [
        AgeBand::ChildYoung,
        AgeBand::Child,
        AgeBand::Teen,
        AgeBand::Adult,
    ]
    .into_iter()
    .find(|b| band_word(*b) == word)
    .unwrap()
}

fn context(c: &Value) -> TutorContext {
    let focus = &c["plan"]["focus"];
    TutorContext {
        avatar_name: text_of(&c["avatarName"]),
        persona: text_of(&c["persona"]),
        level: text_of(&c["level"]),
        band: band(&c["band"]),
        strictness: serde_json::from_value(c["strictness"].clone()).unwrap(),
        focus_note: text_of(&c["focusNote"]),
        plan_brief: text_of(&c["plan"]["brief"]),
        focus: PlanFocus {
            goals: texts(&focus["goals"]),
            focus_words: texts(&focus["focusWords"]),
            recycle: texts(&focus["recycle"]),
            drill: texts(&focus["drill"]),
        },
        working_on: texts(&c["workingOn"]),
        history: c["history"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| HistoryLine {
                who: serde_json::from_value(h["who"].clone()).unwrap(),
                text: text_of(&h["text"]),
                support: h["support"].as_str().map(str::to_owned),
            })
            .collect(),
        learner_text: text_of(&c["learnerText"]),
        seconds_left: c["secondsLeft"].as_f64().unwrap(),
        drill_left: texts(&c["drillLeft"]),
        pace: PaceOptions {
            now: VoicePace::of(c["pace"]["now"].as_str().unwrap()).unwrap(),
            slower: c["pace"]["slower"] == true,
            faster: c["pace"]["faster"] == true,
        },
    }
}

fn pace_word(pace: PaceChange) -> Value {
    serde_json::to_value(pace).unwrap()
}

fn reply_json(r: &TutorReply) -> Value {
    let mut v = json!({
        "reply": r.reply, "hint": r.hint, "hintVi": r.hint_vi, "expect": r.expect,
        "heardAs": r.heard_as, "safety": r.safety, "pace": r.pace.map(pace_word),
    });
    if let Some(support) = &r.support {
        v["support"] = json!(support);
    }
    v
}

fn event_json(e: &TutorEvent) -> Value {
    match e {
        TutorEvent::Safety { harm } => json!({ "kind": "safety", "harm": harm }),
        TutorEvent::Pace { change } => json!({ "kind": "pace", "change": pace_word(*change) }),
        TutorEvent::Say { text, vi, help } => {
            let mut v = json!({ "kind": "say", "text": text });
            if *vi {
                v["lang"] = json!("vi");
            }
            if *help {
                v["help"] = json!(true);
            }
            v
        }
        TutorEvent::Spoken { expect } => json!({ "kind": "spoken", "expect": expect }),
        TutorEvent::Final {
            reply,
            model,
            calls,
        } => json!({ "kind": "final", "reply": reply_json(reply), "model": model, "calls": calls }),
    }
}

#[test]
fn the_texts_are_those_of_the_typescript() {
    let contract = read().unwrap();
    assert!(contract.instruction.len() > 2_000);
    assert_eq!(contract.band_rule.len(), 4);
    assert_eq!(contract.strictness_rule.len(), 3);
    assert_eq!(contract.support_rule.len(), 2);
    assert_eq!(contract.pace_words.len(), 4);
    assert_eq!(contract.schema["propertyOrdering"][0], "safety");
    let order: Vec<&String> = contract.json_schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    assert_eq!(order[..4], ["safety", "pace", "support", "reply"]);
    assert!(Regex::new(CUE).is_ok());
    assert!(DIGIT.is_some());
}

#[test]
fn a_reply_is_accepted_as_in_the_typescript() {
    let all = recorded!("accept");
    assert!(all.len() > 100);
    for case in all {
        let got = accept_tutor_reply(
            &case["v"],
            &band(&case["band"]),
            case["level"].as_str().unwrap(),
        );
        assert_eq!(json!(got.as_ref().map(reply_json)), case["out"], "{case}");
    }
}

fn unmarked(part: &str) -> String {
    let mut out = String::new();
    let mut rest = part;
    while let Some(at) = rest.find("DATA-") {
        out.push_str(&rest[..at]);
        out.push_str("DATA-M");
        rest = &rest[at + 5 + 18..];
    }
    out + rest
}

#[test]
fn the_question_is_that_of_the_typescript() {
    for case in recorded!("ask") {
        let ask = tutor_ask(&context(&case["c"]));
        let parts: Vec<String> = ask.contents[0].parts.iter().map(|p| unmarked(p)).collect();
        assert_eq!(json!(parts), case["parts"], "{case}");
        assert_eq!(json!(ask.max_output_tokens), case["max"]);
        assert_eq!(json!(ask.thinking.as_str()), case["thinking"]);
    }
}

#[test]
fn the_help_caps_are_those_of_the_typescript() {
    let mut seen = 0;
    for case in recorded!("small") {
        if case[0] == "limits" {
            let (sentences, words) = support_limits(case[1].as_str().unwrap(), &band(&case[2]));
            assert_eq!(json!({ "sentences": sentences, "words": words }), case[3]);
            seen += 1;
        }
    }
    assert_eq!(seen, 20);
}

/// The fake Gemini: one entry of the script a call.
struct Script {
    calls: Mutex<std::vec::IntoIter<Value>>,
    asked: Mutex<usize>,
}

impl GeminiApi for Script {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        panic!("not asked by the tutor")
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        *self.asked.lock().unwrap() += 1;
        let call = self
            .calls
            .lock()
            .unwrap()
            .next()
            .unwrap_or_else(|| json!({ "fail": 400 }));
        Box::pin(async move {
            let down = |status: &Value, message: &str| GeminiError {
                name: "Error".to_owned(),
                status: status.as_u64().map(|s| u16::try_from(s).unwrap()),
                message: message.to_owned(),
            };
            if !call["fail"].is_null() {
                return Err(down(&call["fail"], "down"));
            }
            let chunk = |text: &str, finish: Option<&str>| {
                Ok(GenResponse {
                    text: text.to_owned(),
                    candidates: vec![Candidate {
                        finish_reason: finish.map(str::to_owned),
                        ..Candidate::default()
                    }],
                    ..GenResponse::default()
                })
            };
            let mut chunks: Vec<Result<GenResponse, GeminiError>> = call["chunks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|t| chunk(t.as_str().unwrap(), None))
                .collect();
            if let Some(finish) = call["finish"].as_str() {
                chunks.push(chunk("tail", Some(finish)));
            }
            if !call["then"].is_null() {
                chunks.push(Err(down(&call["then"], "broke")));
            }
            Ok(stream::iter(chunks).boxed())
        })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        panic!("not asked by the tutor")
    }
}

async fn answer_openai(mut socket: TcpStream, turn: Value) {
    // The whole question first: closing with unread bytes would reset the connection.
    let mut asked = Vec::new();
    loop {
        assert_ne!(socket.read_buf(&mut asked).await.unwrap(), 0);
        let text = String::from_utf8_lossy(&asked);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length: usize = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length: ")
                        .map(str::to_owned)
                })
                .unwrap()
                .parse()
                .unwrap();
            if body.len() >= length {
                break;
            }
        }
    }
    if !turn["status"].is_null() {
        let head = format!(
            "HTTP/1.1 {} No\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            turn["status"]
        );
        socket.write_all(head.as_bytes()).await.unwrap();
        return;
    }
    socket
        .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut events: Vec<Value> = turn["deltas"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| json!({ "type": "response.output_text.delta", "delta": d }))
        .collect();
    let end = turn["end"].as_str().unwrap_or("completed");
    match end {
        "completed" => events.push(json!({ "type": "response.completed" })),
        "failed" => events.push(json!({ "type": "response.failed" })),
        "incomplete" => events.push(json!({
            "type": "response.incomplete",
            "response": { "incomplete_details": { "reason": "max_output_tokens" } },
        })),
        _ => {}
    }
    for event in events {
        let data = format!("data: {event}\n\n");
        let chunk = format!("{:x}\r\n{data}\r\n", data.len());
        socket.write_all(chunk.as_bytes()).await.unwrap();
    }
    if end == "reset" {
        sleep(Duration::from_millis(40)).await;
        return;
    }
    let _ = socket.write_all(b"0\r\n\r\n").await;
}

/// The stand-in for `OpenAI`, and how often it was asked.
async fn openai(turns: Vec<Value>) -> (OpenAiConfig, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(0));
    let count = Arc::clone(&asked);
    tokio::spawn(async move {
        let mut turns = turns.into_iter();
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            *count.lock().unwrap() += 1;
            let turn = turns.next().unwrap_or_else(|| json!({ "status": 500 }));
            tokio::spawn(answer_openai(socket, turn));
        }
    });
    let cfg = OpenAiConfig {
        key: "k".to_owned(),
        model: "gpt-6-luna".to_owned(),
        fetch: Fetch::inside(HangUp::Fails, &[&url]).unwrap(),
        url,
        first_token_ms: 30_000,
        tier: "priority".to_owned(),
    };
    (cfg, asked)
}

async fn turn(case: &Value) {
    let script = case["gemini"].as_array().map(|calls| {
        Arc::new(Script {
            calls: Mutex::new(calls.clone().into_iter()),
            asked: Mutex::new(0),
        })
    });
    let ai = script
        .as_ref()
        .and_then(|s| Ai::claude_first(None, Some(s.clone()), "unused"));
    let (cfg, asked) = match case["openai"].as_array() {
        Some(turns) => {
            let (cfg, asked) = openai(turns.clone()).await;
            (Some(cfg), Some(asked))
        }
        None => (None, None),
    };
    let mut stream = tutor_turn_stream(cfg, ai, context(&case["c"]), CancellationToken::new());
    let mut events = Vec::new();
    let mut error = None;
    while let Some(item) = stream.next().await {
        match item {
            Ok(event) => events.push(event_json(&event)),
            Err(e) => error = Some(e),
        }
    }
    let name = &case["name"];
    assert_eq!(Value::Array(events), case["events"], "{name}");
    let want = &case["error"];
    assert_eq!(error.is_none(), want.is_null(), "{name} {error:?}");
    if let Some(e) = error {
        let message = want["message"].as_str().unwrap();
        // The words of a client library are not kept.
        if message.starts_with("classroom_") || message.starts_with("llm_") {
            assert_eq!(e.message, message, "{name}");
        } else {
            assert_eq!(e.message, "classroom_brain_failed", "{name}");
        }
        assert_eq!(json!(e.safety), want["safety"], "{name}");
        assert_eq!(json!(e.calls), want["calls"], "{name}");
        assert_eq!(json!(e.status), want["status"], "{name}");
    }
    let gemini = script.map_or(0, |s| *s.asked.lock().unwrap());
    assert_eq!(json!(gemini), case["geminiAsks"], "{name}");
    let openai = asked.map_or(0, |a| *a.lock().unwrap());
    assert_eq!(json!(openai), case["openaiAsks"], "{name}");
}

#[tokio::test]
async fn a_turn_is_that_of_the_typescript() {
    let mut all = recorded!("stream-1");
    all.extend(recorded!("stream-2"));
    all.extend(recorded!("stream-random"));
    assert!(all.len() > 80, "{}", all.len());
    for case in &all {
        turn(case).await;
    }
}

/// A stream that writes (or fails) after `at` ms, and says when it is opened and stopped.
fn fake(
    at: u64,
    deltas: &'static [&'static str],
    name: &'static str,
    log: Arc<Mutex<Vec<String>>>,
    stop: CancellationToken,
) -> Deltas<&'static str> {
    log.lock().unwrap().push(format!("{name} opened"));
    let seen = Arc::clone(&log);
    tokio::spawn({
        let stop = stop.clone();
        async move {
            stop.cancelled().await;
            seen.lock().unwrap().push(format!("{name} stopped"));
        }
    });
    let first = async move {
        sleep(Duration::from_millis(at)).await;
        let items: Vec<Result<String, &str>> = if deltas.is_empty() {
            vec![Err(name)]
        } else {
            deltas.iter().map(|d| Ok((*d).to_owned())).collect()
        };
        stream::iter(items)
    };
    stream::once(first).flatten().boxed()
}

type Plan = (u64, &'static [&'static str]);

async fn race(a: Plan, b: Plan) -> (Vec<String>, Vec<String>, u128) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let started = Instant::now();
    let kept = Arc::clone(&log);
    let mut n = 0;
    let make = move |stop| {
        n += 1;
        let (plan, name) = if n == 1 { (a, "A") } else { (b, "B") };
        fake(plan.0, plan.1, name, Arc::clone(&kept), stop)
    };
    let mut stream = hedged_deltas(make, Duration::from_millis(50), CancellationToken::new());
    let mut out = Vec::new();
    while let Some(item) = stream.next().await {
        out.push(item.unwrap_or_else(|e| format!("threw {e}")));
    }
    let took = started.elapsed().as_millis();
    drop(stream);
    sleep(Duration::from_millis(1)).await;
    let log = log.lock().unwrap().clone();
    (out, log, took)
}

#[tokio::test(start_paused = true)]
async fn the_second_request_is_hedged_as_in_the_typescript() {
    let (out, log, _) = race((5, &["a", "b"]), (0, &["x"])).await;
    assert_eq!(out, ["a", "b"]);
    assert_eq!(log, ["A opened", "A stopped"]);
    let (out, log, took) = race((200, &["a"]), (10, &["x", "y"])).await;
    assert_eq!((out, took), (vec!["x".to_owned(), "y".to_owned()], 60));
    assert!(log.starts_with(&[
        "A opened".to_owned(),
        "B opened".to_owned(),
        "A stopped".to_owned()
    ]));
    let (out, _, took) = race((1, &[]), (5, &["x"])).await;
    assert_eq!((out, took), (vec!["x".to_owned()], 6));
    let (out, _, _) = race((150, &["a"]), (5, &[])).await;
    assert_eq!(out, ["a"]);
    // A failed early: its error, whatever the second one says.
    let (out, _, _) = race((1, &[]), (1, &[])).await;
    assert_eq!(out, ["threw A"]);
    // Both in the race: the one that failed second.
    let (out, _, _) = race((60, &[]), (90, &[])).await;
    assert_eq!(out, ["threw B"]);
    let (out, _, _) = race((200, &[]), (10, &[])).await;
    assert_eq!(out, ["threw A"]);
}

#[tokio::test]
async fn a_warm_up_asks_once_and_needs_a_key() {
    warm_tutor_brain(None);
    let (cfg, asked) = openai(vec![json!({ "deltas": ["{}"] })]).await;
    warm_tutor_brain(Some(cfg));
    for _ in 0..200 {
        if *asked.lock().unwrap() == 1 {
            return;
        }
        sleep(Duration::from_millis(5)).await;
    }
    panic!("not asked");
}
