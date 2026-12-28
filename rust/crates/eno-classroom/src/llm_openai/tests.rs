#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use futures_util::TryStreamExt;
use serde::Deserialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::sleep;

use super::*;
use crate::own_voice_script::tests::{recorded, with_keys};

fn internet() -> Fetch {
    Fetch::public().unwrap()
}

#[test]
fn the_settings_are_read_as_in_the_typescript() {
    const NAMES: [&str; 4] = [
        "OPENAI_API_KEY",
        "CLASSROOM_TUTOR_MODEL",
        "CLASSROOM_OPENAI_TIER",
        "CLASSROOM_TUTOR_STANDIN_URL",
    ];
    for row in recorded("config") {
        let values = NAMES
            .iter()
            .zip(row[1].as_array().unwrap())
            .filter_map(|(name, value)| Some(((*name).to_owned(), value.as_str()?.to_owned())));
        let got = open_ai_config(&Config::new(values), &internet());
        if let Some(c) = &got {
            assert!(!format!("{c:?}").contains(&c.key));
        }
        let got = got.map(|c| json!([c.key, c.model, c.url, c.first_token_ms, c.tier]));
        assert_eq!(json!(got), row[2], "{row:?}");
    }
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    log.listen();
    for address in ["a", "a", "b", "b", "a"] {
        warn_once(address);
    }
    let lines = log.0.lock().unwrap().clone();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("WARN message=[classroom] CLASSROOM_TUTOR_STANDIN_URL is not"));
}

#[test]
fn a_field_of_unfinished_json_is_read_as_in_the_typescript() {
    for row in recorded("partial") {
        let got = partial_string(row[1].as_str().unwrap(), row[2].as_str().unwrap());
        let got = got.map(|p| json!([p.text, p.complete]));
        assert_eq!(json!(got), row[3], "{row:?}");
    }
}

/// What the server does; `head` and `pieces` hold one byte in each character.
#[derive(Clone, Deserialize)]
struct Script {
    head: String,
    pieces: Vec<String>,
    end: String,
}

/// One run of the TypeScript against such a server, recorded by `oracle/stream.ts`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    name: String,
    script: Script,
    tier: String,
    schema: String,
    input: String,
    first: Option<u64>,
    cfg_first: u64,
    cancel_ms: Option<i64>,
    stop_after: Option<usize>,
    deltas: Vec<String>,
    status: Option<u16>,
    asked: usize,
    body: Option<String>,
    line: Option<String>,
    headers: [Option<String>; 3],
}

#[derive(Default)]
struct Seen {
    questions: Vec<String>,
    /// How long after its last bytes the other side closed the connection.
    held: Option<Duration>,
}

fn bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).unwrap())
        .collect()
}

async fn question(stream: &mut TcpStream) -> Option<String> {
    let mut got = Vec::new();
    loop {
        let mut piece = [0; 4096];
        let size = stream.read(&mut piece).await.ok().filter(|n| *n > 0)?;
        got.extend_from_slice(&piece[..size]);
        let text = String::from_utf8_lossy(&got).into_owned();
        let Some((head, _)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let size = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "));
        if got.len() >= head.len() + 4 + size.map_or(0, |size| size.parse().unwrap()) {
            return Some(text);
        }
    }
}

async fn play(mut stream: TcpStream, script: Script, seen: Arc<Mutex<Seen>>) -> Option<()> {
    let question = question(&mut stream).await?;
    seen.lock().unwrap().questions.push(question);
    if script.end == "hangup" {
        return None;
    }
    stream.write_all(&bytes(&script.head)).await.ok()?;
    if script.end == "raw" {
        return None;
    }
    let pause = if script.pieces.len() > 40 { 1 } else { 20 };
    for piece in &script.pieces {
        let mut chunk = format!("{:x}\r\n", piece.chars().count()).into_bytes();
        chunk.extend(bytes(piece));
        chunk.extend(b"\r\n");
        stream.write_all(&chunk).await.ok()?;
        sleep(Duration::from_millis(pause)).await;
    }
    match script.end.as_str() {
        "cut" => return None,
        "end" => stream.write_all(b"0\r\n\r\n").await.ok()?,
        _ => {}
    }
    let last = Instant::now();
    while let Ok(1..) = stream.read(&mut [0; 64]).await {}
    seen.lock().unwrap().held = Some(last.elapsed());
    None
}

async fn serve(script: Script) -> (String, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Seen::default()));
    let kept = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(play(stream, script.clone(), kept.clone()));
        }
    });
    (url, seen)
}

fn config(url: &str, first_token_ms: u64, tier: &str) -> OpenAiConfig {
    OpenAiConfig {
        key: format!("sk-{}", "a".repeat(40)),
        model: "gpt \"ế\"".into(),
        url: url.into(),
        first_token_ms,
        tier: tier.into(),
        fetch: Fetch::inside(HangUp::Fails, &[url]).unwrap(),
    }
}

fn request(input: &str, schema: &str) -> StreamReq {
    StreamReq {
        instructions: "i\n".into(),
        input: input.into(),
        schema: serde_json::from_str(schema).unwrap(),
        schema_name: "s",
        max_output_tokens: 10,
        cancel: None,
        first_token_ms: None,
    }
}

async fn run(case: Case) {
    let name = case.name.clone();
    let kept_open = case.script_holds();
    let (url, seen) = serve(case.script).await;
    let cancel = CancellationToken::new();
    match case.cancel_ms.map(u64::try_from) {
        None => {}
        Some(Err(_)) => cancel.cancel(),
        Some(Ok(ms)) => {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                sleep(Duration::from_millis(ms)).await;
                cancel.cancel();
            });
        }
    }
    let req = StreamReq {
        cancel: Some(cancel),
        first_token_ms: case.first,
        ..request(&case.input, &case.schema)
    };
    let mut answer = stream_json(&config(&url, case.cfg_first, &case.tier), req);
    let mut deltas = Vec::new();
    let mut status = None;
    while let Some(piece) = answer.next().await {
        match piece {
            Ok(delta) => deltas.push(delta),
            Err(error) => {
                assert_eq!(error.to_string(), format!("llm_{}", error.status));
                status = Some(error.status);
            }
        }
        if Some(deltas.len()) == case.stop_after {
            break;
        }
    }
    drop(answer);
    assert_eq!((deltas, status), (case.deltas, case.status), "{name}");
    sleep(Duration::from_millis(if kept_open { 2_600 } else { 60 })).await;
    let seen = seen.lock().unwrap();
    // Without any time it is chance whether the question still left.
    if case.first != Some(0) {
        assert_eq!(seen.questions.len(), case.asked, "{name}");
    }
    if let (Some(asked), Some(body)) = (seen.questions.first(), &case.body) {
        let (head, sent) = asked.split_once("\r\n\r\n").unwrap();
        assert_eq!(sent, body, "{name}");
        assert_eq!(head.lines().next(), case.line.as_deref(), "{name}");
        for (key, value) in ["authorization", "content-type", "accept"]
            .iter()
            .zip(&case.headers)
        {
            let line = format!("{key}: {}", value.as_deref().unwrap());
            assert!(head.lines().any(|l| l == line), "{name}: {line}");
        }
    }
    if kept_open {
        // A finished answer is read to its end for two seconds; any other is let go at once.
        let held = seen.held.unwrap().as_millis();
        let finished = name.contains("never closed");
        assert_eq!((1_500..2_500).contains(&held), finished, "{name}: {held}");
        assert!(finished || held < 500, "{name}: {held}");
    }
}

impl Case {
    fn script_holds(&self) -> bool {
        matches!(
            self.name.as_str(),
            "cancelled in the middle" | "finished, but never closed" | "failed, but never closed"
        ) || self.name.starts_with("left after")
            || self.name.starts_with("head, but")
    }
}

#[tokio::test]
async fn an_answer_is_streamed_as_in_the_typescript() {
    let cases: Vec<Case> = include_str!("../../tests/fixtures/shared-lib_classroom-3-stream.jsonl")
        .lines()
        .map(|line| serde_json::from_str(&with_keys(line)).unwrap())
        .collect();
    assert_eq!(cases.len(), 59);
    let runs = futures_util::stream::iter(cases).map(run);
    runs.buffer_unordered(8).collect::<Vec<()>>().await;
}

/// Decision 7: the pause between two words has a limit of its own.
#[tokio::test]
async fn silence_after_the_first_word_ends_the_answer() {
    let (url, _) = serve(Script {
        head: "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".into(),
        pieces: vec!["data: {\"type\":\"response.output_text.delta\",\"delta\":\"a\"}\n\n".into()],
        end: "hold".into(),
    })
    .await;
    let idle = Duration::from_millis(100);
    let cfg = config(&url, 2_000, "priority");
    let mut answer = stream_with(cfg, request("x", "{}"), idle);
    assert_eq!(answer.next().await, Some(Ok("a".into())));
    assert_eq!(answer.next().await, Some(Err(llm(504))));
    assert_eq!(answer.next().await, None);
}

/// A port that is none, and one where nobody listens.
#[tokio::test]
async fn nobody_there_is_a_502() {
    for port in ["99999", "09"] {
        let env = [
            ("OPENAI_API_KEY", format!("sk-{}", "a".repeat(40))),
            (
                "CLASSROOM_TUTOR_STANDIN_URL",
                format!("http://localhost:{port}"),
            ),
        ];
        let env = Config::new(env.map(|(name, value)| (name.to_owned(), value)));
        let cfg = open_ai_config(&env, &internet()).unwrap();
        let got = stream_json(&cfg, request("x", "{}")).try_collect::<Vec<_>>();
        assert_eq!(got.await, Err(llm(502)), "{port}");
    }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    /// Starts empty. A line that a test without a log wrote first stays switched off in `tracing` until this: so write it once before.
    fn listen(&self) {
        tracing::callsite::rebuild_interest_cache();
        self.0.lock().unwrap().clear();
    }
}

struct Line(String);

impl tracing::field::Visit for Line {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let value = format!("{value:?}");
        let value = if field.name() == "ms" { "_" } else { &value };
        self.0.push_str(&format!("{field}={value};"));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("eno_classroom")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut line = Line(format!("{} ", event.metadata().level()));
        event.record(&mut line);
        self.0.lock().unwrap().push(line.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[tokio::test]
async fn the_log_has_the_first_word_once() {
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    let delta = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"word\"}\n\n";
    let (url, _) = serve(Script {
        head: "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".into(),
        pieces: vec![delta.into(), delta.into()],
        end: "end".into(),
    })
    .await;
    let cfg = config(&url, 2_000, "priority");
    let ask = async || {
        let got = stream_json(&cfg, request("x", "{}")).try_collect::<Vec<_>>();
        assert_eq!(got.await.unwrap(), ["word", "word"]);
    };
    ask().await;
    log.listen();
    ask().await;
    let lines = log.0.lock().unwrap().clone();
    assert_eq!(lines.len(), 1, "{lines:?}");
    for part in [
        "INFO ",
        "message=[classroom] tutor first words;",
        "ms=_;",
        "newConnection=true;",
        "retried=false;",
    ] {
        assert!(lines[0].contains(part), "{lines:?}");
    }
}
