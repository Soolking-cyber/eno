#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex, OnceLock};

use eno_ai::claude_first::{Candidate, GeminiApi, GeminiError, GenResponse};
use eno_fetch::{Fetch, HangUp};
use futures_util::future::BoxFuture;
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::sleep;

use super::*;

/// What `oracle/record.ts` wrote, one row a line: the committed cases, or the full recording if `ENO_CONCIERGE_BRAIN` names it.
fn recorded() -> &'static [Value] {
    static ROWS: OnceLock<Vec<Value>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let committed = concat!(
            include_str!("../../tests/fixtures/area-concierge-2-guards.jsonl"),
            include_str!("../../tests/fixtures/area-concierge-2-events-1.jsonl"),
            include_str!("../../tests/fixtures/area-concierge-2-events-2.jsonl"),
            include_str!("../../tests/fixtures/area-concierge-2-turns.jsonl"),
        );
        let full = std::env::var("ENO_CONCIERGE_BRAIN").ok();
        let full = full.map(|path| std::fs::read_to_string(path).unwrap());
        let rows = full.as_deref().unwrap_or(committed).lines();
        rows.map(|line| json::parse(line).unwrap()).collect()
    })
}

fn rows(kind: &str) -> Vec<&'static Value> {
    let rows: Vec<_> = recorded().iter().filter(|r| r[0] == kind).collect();
    assert!(!rows.is_empty(), "{kind}");
    rows
}

pub(super) mod stand_in {
    use super::*;

    /// The hedge has its own unit; a turn only needs one of its seats.
    pub fn hedged_deltas<E>(
        mut make: impl FnMut(CancellationToken) -> BoxStream<'static, Result<String, E>>,
        hedge: Duration,
        outer: CancellationToken,
    ) -> BoxStream<'static, Result<String, E>> {
        assert_eq!(hedge, Duration::from_millis(2_500));
        make(outer)
    }
}

/// The guards the turn asks, on every sentence the TypeScript asked them of in these turns.
#[test]
fn the_guards_answer_as_in_typescript() {
    let sentence = |r: &'static Value| r[1].as_str().unwrap();
    for r in rows("speakable") {
        let row = r.as_array().unwrap();
        let teacher = row.len() == 4 && row[2] == true;
        let want = row.last().unwrap().as_bool().unwrap();
        assert_eq!(speakable(sentence(r), teacher), want, "{r}");
    }
    for r in rows("digits") {
        assert_eq!(
            u64::from(spoken_digits(sentence(r))),
            r[2].as_u64().unwrap(),
            "{r}"
        );
    }
    for r in rows("digitize") {
        // `null`: nothing changed.
        let want = r[2].as_str().unwrap_or(sentence(r));
        assert_eq!(digitize_runs(sentence(r)), want, "{r}");
    }
}

fn action(a: &ConciergeAction) -> Value {
    serde_json::to_value(a).unwrap()
}

fn step(s: &Step) -> Value {
    match s {
        Step::Action(a) => json!({ "kind": "action", "action": action(a) }),
        Step::Say(text) => json!({ "kind": "say", "text": text }),
        Step::Spoken => json!({ "kind": "spoken" }),
        Step::Done { said, chips, end } => {
            json!({ "kind": "done", "said": said, "chips": chips, "end": end })
        }
    }
}

fn event(e: &ConciergeEvent) -> Value {
    match e {
        ConciergeEvent::Action { action: a } => step(&Step::Action(a.clone())),
        ConciergeEvent::Say { text } => step(&Step::Say(text.clone())),
        ConciergeEvent::Spoken => step(&Step::Spoken),
        ConciergeEvent::Final {
            said,
            chips,
            model,
            calls,
            end,
        } => {
            json!({ "kind": "final", "said": said, "chips": chips, "model": model, "calls": calls, "end": end })
        }
    }
}

/// Every step at the piece of the answer with which the TypeScript gave it.
#[tokio::test]
async fn an_answer_is_read_as_in_the_typescript() {
    let (mut differ, all) = (0, rows("events"));
    for row in &all {
        let characters: Vec<char> = row[1].as_str().unwrap().chars().collect();
        let size = usize::try_from(row[2].as_u64().unwrap()).unwrap();
        let read = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&read);
        let pieces: Vec<String> = characters
            .chunks(size)
            .map(|c| c.iter().collect())
            .collect();
        let deltas = stream::iter(pieces).map(move |piece| {
            *counter.lock().unwrap() += 1;
            Ok(piece)
        });
        let mut steps = events_of(deltas.boxed(), row[3] == true);
        let (mut got, mut failed) = (Vec::new(), false);
        while let Some(next) = steps.next().await {
            match next {
                Ok(s) => got.push(json!([step(&s), *read.lock().unwrap()])),
                Err(_) => failed = true,
            }
        }
        if (json!(got), failed) != (row[4].clone(), !row[5].is_null()) {
            differ += 1;
            println!("{row}\n  rust: {}, {failed}", json!(got));
        }
    }
    assert_eq!(differ, 0, "of {}", all.len());
}

#[test]
fn an_action_and_a_first_object_are_read_as_in_the_typescript() {
    for row in rows("action") {
        let got = json::stringify(&parse_action(row[1].as_str().unwrap())).unwrap();
        // Half of an emoji is an escape in one and U+FFFD in the other.
        let recorded = json::parse(row[2].as_str().unwrap()).unwrap();
        assert_eq!(got, json::stringify(&recorded).unwrap(), "{row}");
    }
    for row in rows("first") {
        let got = first_object(row[1].as_str().unwrap()).ok();
        let got = got.map(|v| json::stringify(&v).unwrap());
        assert_eq!(json!(got), row[2], "{row}");
    }
}

#[test]
fn the_scripts_are_those_of_bun() {
    let all: Vec<char> = ('\0'..=char::MAX).collect();
    for row in rows("class") {
        let class = [&UNSPACED, &CHINESE_OR_KANA, &LETTER_OR_NUMBER]
            [usize::try_from(row[1].as_u64().unwrap()).unwrap()];
        let mut theirs = Vec::new();
        for run in row[2].as_str().unwrap().split(' ') {
            let (from, to) = run.split_once('-').unwrap();
            let code = |hex| u32::from_str_radix(hex, 16).unwrap();
            theirs.extend((code(from)..=code(to)).filter_map(char::from_u32));
        }
        let text: String = all.iter().collect();
        let ours = class.as_ref().unwrap().find_iter(&text);
        let ours: Vec<char> = ours.flat_map(|m| text[m.range()].chars()).collect();
        let odd = |a: &[char], b: &[char]| {
            let b: std::collections::HashSet<_> = b.iter().collect();
            a.iter()
                .filter(|c| !b.contains(c))
                .copied()
                .collect::<Vec<_>>()
        };
        let (more, fewer) = (odd(&ours, &theirs), odd(&theirs, &ours));
        assert!(more.is_empty() && fewer.is_empty(), "{more:?} {fewer:?}");
    }
}

/// What the stand-in for `OpenAI` answers.
#[derive(Clone, Deserialize)]
struct Reply {
    status: u16,
    body: Vec<String>,
    end: String,
}

/// A stand-in on this machine: its settings, and the bodies it was sent.
async fn open_ai(reply: Reply) -> (OpenAiConfig, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&bodies);
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            serve(socket, &reply, &seen).await;
        }
    });
    let cfg = OpenAiConfig {
        key: "test".to_owned(),
        model: "gpt-6-luna".to_owned(),
        first_token_ms: 30_000,
        tier: "priority".to_owned(),
        fetch: Fetch::inside(HangUp::Fails, &[&url]).unwrap(),
        url,
    };
    (cfg, bodies)
}

async fn serve(mut socket: TcpStream, reply: &Reply, seen: &Mutex<Vec<String>>) {
    let mut got = Vec::new();
    let body = loop {
        let mut more = [0; 16_384];
        let n = socket.read(&mut more).await.unwrap_or(0);
        if n == 0 {
            return;
        }
        got.extend_from_slice(&more[..n]);
        let Some(head) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let names = String::from_utf8_lossy(&got[..head]).to_lowercase();
        let length = names.split("content-length:").nth(1).unwrap();
        let length: usize = length.lines().next().unwrap().trim().parse().unwrap();
        if let Some(body) = got.get(head + 4..head + 4 + length) {
            break String::from_utf8(body.to_vec()).unwrap();
        }
    };
    seen.lock().unwrap().push(plain(&body));
    let head = format!(
        "HTTP/1.1 {} X\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n",
        reply.status
    );
    socket.write_all(head.as_bytes()).await.unwrap();
    for piece in &reply.body {
        let chunk = format!("{:x}\r\n{piece}\r\n", piece.len());
        if socket.write_all(chunk.as_bytes()).await.is_err() {
            return;
        }
        sleep(Duration::from_millis(1)).await;
    }
    if reply.end == "close" {
        let _ = socket.write_all(b"0\r\n\r\n").await;
    }
}

/// The long texts have a test of their own (`brief.rs`).
fn plain(body: &str) -> String {
    let instructions = json::stringify(concierge_instructions()).unwrap();
    let gemini = json::stringify(gemini_concierge_schema()).unwrap();
    body.replace(&instructions, "\"<instructions>\"")
        .replace(concierge_schema().get(), "\"<schema>\"")
        .replace(&gemini, "\"<gemini schema>\"")
}

struct Second {
    script: Value,
    request: Mutex<Option<String>>,
}

type Chunks = BoxStream<'static, Result<GenResponse, GeminiError>>;

impl GeminiApi for Second {
    fn generate_content<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        unreachable!("the turn is streamed")
    }

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        o: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Chunks, GeminiError>> {
        assert!(o.cancel.is_some());
        let asked = json!({ "model": req.model, "contents": req.contents, "config": req.config });
        *self.request.lock().unwrap() = Some(plain(&json::stringify(&asked).unwrap()));
        Box::pin(async {
            if let Some(message) = self.script["fail"].as_str() {
                return Err(GeminiError {
                    name: "Error".to_owned(),
                    status: None,
                    message: message.to_owned(),
                });
            }
            let texts = self.script["chunks"].as_array().unwrap();
            let chunk = |(at, text): (usize, &Value)| {
                let stop = self.script["stop"]
                    .as_str()
                    .filter(|_| at + 1 == texts.len());
                Ok(GenResponse {
                    text: text.as_str().unwrap().to_owned(),
                    candidates: vec![Candidate {
                        finish_reason: stop.map(str::to_owned),
                        ..Candidate::default()
                    }],
                    ..GenResponse::default()
                })
            };
            let chunks: Vec<_> = texts.iter().enumerate().map(chunk).collect();
            Ok(stream::iter(chunks).boxed())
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

/// `OpenAI` first, the second brain after it, and only while nothing went out; and what each was asked.
#[tokio::test]
async fn a_turn_goes_from_brain_to_brain_as_in_the_typescript() {
    let gemini_input = rows("turn")
        .iter()
        .find_map(|r| r[8].as_str())
        .map(|r| json::parse(r).unwrap())
        .unwrap();
    let input = gemini_input["contents"][0]["parts"][0]["text"].as_str();
    for row in rows("turn") {
        let name = &row[1];
        let (cfg, bodies) = if row[2].is_null() {
            (None, Arc::default())
        } else {
            let (cfg, bodies) = open_ai(Reply::deserialize(&row[2]).unwrap()).await;
            (Some(cfg), bodies)
        };
        let second = Arc::new(Second {
            script: row[3].clone(),
            request: Mutex::new(None),
        });
        let gemini = (!row[3].is_null()).then(|| Arc::clone(&second) as Arc<dyn GeminiApi>);
        let ai = Ai::claude_first(None, gemini, "unused");
        let cancel = CancellationToken::new();
        let stopped = row[4] == true;
        if stopped {
            cancel.cancel();
        }
        let input = TurnInput {
            input: input.unwrap().to_owned(),
            teacher_turn: true,
        };
        assert!(!format!("{input:?}").contains("PERSON"));
        let mut turn = concierge_turn_stream(cfg, ai, input, cancel);
        let (mut events, mut error) = (Vec::new(), None);
        while let Some(next) = turn.next().await {
            match next {
                Ok(e) => events.push(event(&e)),
                Err(e) => error = Some(e),
            }
        }
        assert_eq!(json!(events), row[5], "{name}");
        let theirs = &row[6];
        assert_eq!(error.is_some(), !theirs.is_null(), "{name}: {error:?}");
        if let Some(e) = error {
            assert_eq!(json!([e.emitted, e.calls]), json!([theirs[1], theirs[2]]));
            // JavaScript words an unreadable answer in its own way, and `Ai` notices a stop before it asks its client.
            let message = theirs[0].as_str().unwrap();
            if !message.starts_with("JSON") && message != "stopped" {
                assert_eq!(e.message, message, "{name}");
            }
        }
        assert_eq!(json!(*bodies.lock().unwrap()), row[7], "{name}");
        if !stopped {
            assert_eq!(json!(*second.request.lock().unwrap()), row[8], "{name}");
        }
    }
}

#[tokio::test]
async fn the_warm_up_asks_what_the_typescript_asks() {
    warm_concierge_brain(None);
    let reply = json!({ "status": 200, "body": ["data: {}\n\n"], "end": "close" });
    let (cfg, bodies) = open_ai(Reply::deserialize(&reply).unwrap()).await;
    warm_concierge_brain(Some(cfg));
    for _ in 0..200 {
        if !bodies.lock().unwrap().is_empty() {
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(json!(*bodies.lock().unwrap()), rows("warm")[0][1]);
}
