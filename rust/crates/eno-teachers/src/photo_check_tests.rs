#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use eno_ai::claude_first::{AiEnv, claude_first};
use eno_base::gemini_model::CLAUDE_MODEL;
use eno_core::cx::Config;

use super::*;

/// One request to the server below.
pub struct Asked {
    /// Method and path.
    pub line: String,
    pub head: String,
    pub body: Value,
}

/// After how many milliseconds, the status and the body.
pub type Reply = (u64, u16, Vec<u8>);

/// Claude and the storage on this machine. Answers every request in a thread of its own.
pub fn serve(answer: impl Fn(Asked) -> Reply + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let answer = Arc::new(answer);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, answer) = (stream.unwrap(), Arc::clone(&answer));
            thread::spawn(move || {
                let mut got = Vec::new();
                let (head, body) = loop {
                    let mut some = [0; 4096];
                    let n = stream.read(&mut some).unwrap();
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&some[..n]);
                    let text = String::from_utf8_lossy(&got);
                    let Some((head, body)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let head = head.to_lowercase();
                    let length = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "));
                    if body.len() >= length.map_or(0, |n| n.parse().unwrap()) {
                        break (head, body.to_owned());
                    }
                };
                let line = head.lines().next().unwrap().to_owned();
                let body = serde_json::from_str(&body).unwrap_or_default();
                let (wait, status, body) = answer(Asked { line, head, body });
                thread::sleep(Duration::from_millis(wait));
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                // A caller that has its answer already has hung up.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            });
        }
    });
    url
}

/// An answer of Claude, or its refusal of the request.
pub fn says(text: Option<&str>) -> (u16, Vec<u8>) {
    let (status, body) = match text {
        Some(text) => (
            200,
            json!({ "content": [{ "type": "text", "text": text }], "stop_reason": "end_turn", "usage": { "input_tokens": 1, "output_tokens": 1 } }),
        ),
        None => (
            400,
            json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "no" } }),
        ),
    };
    (status, body.to_string().into_bytes())
}

/// Which of the two seats a question to Claude came from.
pub fn seat(asked: &Asked) -> usize {
    usize::from(asked.body["model"] != CLAUDE_MODEL)
}

pub fn client(url: &str) -> GoogleGenAI {
    let set = [("ANTHROPIC_API_KEY", "x"), ("ANTHROPIC_BASE_URL", url)];
    let config = Config::new(set.map(|(name, value)| (name.to_owned(), value.to_owned())));
    claude_first(&AiEnv::new(Arc::new(config)), None, CLAUDE_MODEL).unwrap()
}

/// Recorded by `oracle/pure.ts`.
fn recorded(what: &str) -> Vec<(Value, Value)> {
    include_str!("../tests/fixtures/shared-lib_teachers-5-photo-check.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<(String, Value, Value)>(line).unwrap())
        .filter(|(name, ..)| name == what)
        .map(|(_, given, want)| (given, want))
        .collect()
}

fn shown(verdict: PhotoVerdict) -> Value {
    match verdict {
        PhotoVerdict::Ok { head: None } => json!("ok"),
        PhotoVerdict::Ok { head: Some(head) } => json!([head.top, head.chin]),
        PhotoVerdict::Refused(reason) => json!(reason.as_str()),
    }
}

/// Numbers as JavaScript has them: 10 and 10.0 are one.
fn js(value: Value) -> String {
    js_json::stringify(&value).unwrap()
}

#[test]
fn the_decision_of_the_typescript() {
    let cases = recorded("facts");
    assert!(cases.len() > 30);
    for (facts, want) in cases {
        let got = photo_verdict(&facts).map(shown);
        assert_eq!(js(json!(got)), js(want), "{facts}");
    }
}

#[test]
fn the_questions_of_the_typescript() {
    let [(jpeg, want)] = &recorded("asked")[..] else {
        unreachable!();
    };
    let jpeg: Vec<u8> = serde_json::from_value(jpeg.clone()).unwrap();
    let both = [(PHOTO_MODEL, FIRST_LIMIT), (GEMINI_MODEL, SECOND_LIMIT)];
    let both = both.map(|(model, limit)| {
        let asked = question(&jpeg, model, limit).unwrap();
        json!({ "model": asked.model, "contents": asked.contents, "config": asked.config })
    });
    // As text: the order of the schema's fields is part of the question.
    assert_eq!(js(json!(both)), js(want.clone()));
}

/// Which model is asked when, and whose answer counts. In real time, all at once: seven seconds.
#[tokio::test]
async fn the_first_readable_answer_wins() {
    let races = recorded("race");
    assert!(races.len() > 10);
    let running: Vec<_> = races
        .into_iter()
        .map(|(turns, want)| {
            tokio::spawn(async move {
                let seats = Arc::new(Mutex::new(Vec::new()));
                let (asked, given) = (Arc::clone(&seats), turns.clone());
                let url = serve(move |question| {
                    let seat = seat(&question);
                    asked.lock().unwrap().push(seat);
                    let (status, body) = says(given[seat][1].as_str());
                    (given[seat][0].as_u64().unwrap() * 1000, status, body)
                });
                let started = tokio::time::Instant::now();
                let got = check_teacher_photo(&client(&url), b"x").await;
                let took = started.elapsed().as_secs_f64();
                let got = match got {
                    Ok(checked) => json!([checked.model, shown(checked.verdict)]),
                    Err(both) => json!(format!("both:{}", both.len())),
                };
                let seats = json!(*seats.lock().unwrap());
                assert_eq!(
                    js(json!([seats, got])),
                    js(json!([want[0], want[1]])),
                    "{turns}"
                );
                // Late only on a busy machine; the seats and the winner say the rest.
                let late = took - want[2].as_f64().unwrap();
                assert!((-0.9..5.0).contains(&late), "{turns}: {took}");
            })
        })
        .collect();
    for race in running {
        race.await.unwrap();
    }
}
