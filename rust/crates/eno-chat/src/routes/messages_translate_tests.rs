//! Answers, rows, questions to the translator and log lines recorded from TypeScript by `oracle/translate.ts`, with the same stand-in for
//! the translator on both sides. One test asks the real one, with a box model on this machine.

use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};

use axum::http::{Method, header};
use serde::Deserialize;

use super::*;
use crate::routes::messages_id_reactions::tests::{
    BASE, NOWHERE, P, Q, auth_server, buyer, cx, database, run, send, signed_in, state,
};

const HERE: &str = "/api/messages/translate";
const ASK: &str = r#"{"conversationId":"k1","messageIds":["m1"],"target":"vi","v":2}"#;

/// What the stand-in does, from the setting `TEST_ENGINE`.
#[derive(Clone, Debug, Default, Deserialize)]
struct Fake {
    #[serde(default)]
    dict: HashMap<String, String>,
    #[serde(default)]
    outage: Vec<String>,
    #[serde(default)]
    refused: Vec<String>,
    #[serde(default)]
    mode: String,
}

thread_local! {
    static CALLS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
}

impl Engine for Fake {
    async fn translate(
        self,
        texts: Vec<String>,
        target: Language,
        hints: HashMap<String, String>,
    ) -> (Option<Vec<String>>, Stats) {
        let hints: Vec<&String> = texts.iter().map(|text| &hints[text]).collect();
        // `true` and `chat` are what the real one is called with; its own test sees to that.
        let call = json!([texts, target.as_str(), true, "chat", hints]);
        CALLS.with(|calls| calls.borrow_mut().push(call));
        if self.mode == "slow" {
            tokio::time::sleep(Duration::from_millis(8700)).await;
        }
        let mut stats = Stats {
            provider_failed: self.mode == "down",
            ..Stats::default()
        };
        if self.mode == "throws" {
            return (None, stats);
        }
        let mut out = Vec::new();
        for text in texts {
            let refused = self.refused.contains(&text);
            if refused || self.outage.contains(&text) {
                stats.provider_failed = true;
                stats.failed.insert(text.clone());
                if refused {
                    stats.refused.insert(text.clone());
                }
                out.push(text);
            } else {
                out.push(self.dict.get(&text).unwrap_or(&text).clone());
            }
        }
        if self.mode == "short" {
            out.remove(0);
        }
        (Some(out), stats)
    }
}

fn fake(cx: &Cx) -> Fake {
    serde_json::from_str(cx.config.get("TEST_ENGINE").unwrap()).unwrap()
}

#[test]
fn the_patterns() {
    assert!(PATTERNS.is_some());
    // The key that the TypeScript test names.
    assert_eq!(
        cache_key(Language::Vi, "c1", "see you at the school gate"),
        "chat-tr:vi:c1:7feb01116cb50b85ff3a202968f21934d270b7ec"
    );
}

#[test]
fn a_hostile_line_is_quick() {
    for piece in ["@", "-", "ngươi", "n", "\u{301}", "😀", " "] {
        let text = piece.repeat(5000 / piece.chars().count());
        let started = Instant::now();
        plan(&text, "vi");
        plan(&text, "en");
        polish_vi(&text);
        same_text(&text, &text);
        assert!(started.elapsed().as_secs() < 3, "{piece:?}");
    }
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, &auth_server(), &[]);
    for method in [Method::GET, Method::PUT, Method::PATCH, Method::DELETE] {
        let (status, _, body) = send(routes(), &cx, method, HERE, None, "").await;
        assert_eq!((status, &*body), (405, ""));
    }
    let (status, head, _) = send(routes(), &cx, Method::OPTIONS, HERE, None, "").await;
    assert_eq!(status, 204);
    assert_eq!(head[header::ALLOW], "OPTIONS, POST");
    let own = || Some(signed_in(P, false));
    let long = " ".repeat(BODY_CAP + 1 - ASK.len()) + ASK;
    let bad = (400, r#"{"error":"bad_request"}"#);
    let failed = (500, r#"{"error":"internal_error"}"#);
    for (who, body, expected) in [
        (None, ASK, (401, r#"{"error":"auth_required"}"#)),
        (own(), "{", bad),
        (own(), &*long, bad),
        (own(), &long[1..], failed),
        (own(), ASK, failed),
    ] {
        let body = body.to_owned();
        let (status, _, body) = send(routes(), &cx, Method::POST, HERE, who, body).await;
        assert_eq!((status, &*body), expected);
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: String,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    /// Where this service answers otherwise on purpose (decisions 21 and 27).
    #[serde(default)]
    own: Vec<(u16, String)>,
    answers: Vec<Recorded>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// Not there: P, who buys. `null`: nobody.
    #[serde(default = "buyer")]
    who: Option<String>,
    #[serde(default)]
    cookie: bool,
    body: String,
    #[serde(default)]
    engine: Value,
}

#[derive(Deserialize)]
struct Recorded {
    got: (u16, String),
    traced: Vec<String>,
    calls: Vec<Value>,
    state: String,
}

const STATE: &str = include_str!("../../tests/fixtures/messages-translate-state.sql");
const CASES: &str = concat!(
    include_str!("../../tests/fixtures/messages-translate-1.jsonl"),
    include_str!("../../tests/fixtures/messages-translate-2.jsonl"),
    include_str!("../../tests/fixtures/messages-translate-3.jsonl"),
);

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let (url, mut owner) = database().await;
    let auth = auth_server();
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in CASES.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut owner, &format!("{BASE}{}", case.sql)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (i, (step, recorded)) in case.steps.iter().zip(&case.answers).enumerate() {
            let engine = if step.engine.is_null() {
                json!({})
            } else {
                step.engine.clone()
            };
            let cx = cx(&url, &auth, &[("TEST_ENGINE", &engine.to_string())]);
            if let Some([away, _]) = &case.away {
                run(&mut owner, away).await;
            }
            let who = step.who.as_deref().map(|who| signed_in(who, step.cookie));
            let body = step.body.clone();
            let (status, head, body) =
                send(with_engine(fake), &cx, Method::POST, HERE, who, body).await;
            if engine["mode"] == "slow" {
                tokio::time::sleep(Duration::from_millis(1700)).await;
            }
            if let Some([_, back]) = &case.away {
                run(&mut owner, back).await;
            }
            assert!(
                head[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .starts_with("application/json")
            );
            assert!(!head.contains_key(header::RETRY_AFTER));
            let traced = TRACED.with(RefCell::take);
            let calls = CALLS.with(RefCell::take);
            let what = format!("{}: {step:?}", case.name);
            let got = (status, body);
            if let Some(own) = case.own.get(i) {
                assert_eq!((&got, calls.len()), (own, 0), "{what}");
            } else {
                let expected = &recorded.got;
                if got != *expected {
                    wrong.push(format!("{what}: {got:?}, not {expected:?}"));
                }
                if traced != recorded.traced || calls != recorded.calls {
                    let (t, c) = (&recorded.traced, &recorded.calls);
                    wrong.push(format!("{what}: {traced:?} {calls:?}, not {t:?} {c:?}"));
                }
                let state = state(&mut owner, STATE).await;
                if state != recorded.state {
                    wrong.push(format!("{what}:\n{state}\nnot\n{}", recorded.state));
                }
            }
            steps += 1;
        }
    }
    println!("{steps} answers");
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(steps > 110);
}

/// An Azure on this machine that refuses the key, and counts who asks.
fn refusing_azure() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked: Arc<AtomicUsize> = Arc::default();
    let count = asked.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            // One question fits into it; the answer does not depend on it.
            let _ = stream.read(&mut [0; 16_384]).unwrap();
            stream
                .write_all(b"HTTP/1.1 401 Unauthorized\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}")
                .unwrap();
        }
    });
    (base, asked)
}

/// Recorded by `oracle/bench.ts`. With a bench of its own the chat asks Azure again and answers 503.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_provider_benched_elsewhere_is_not_asked() {
    let (url, mut owner) = database().await;
    let (azure, asked) = refusing_azure();
    let settings = [
        ("AZURE_TRANSLATOR_KEY", "k"),
        ("AZURE_TRANSLATOR_ENDPOINT", &*azure),
    ];
    let cx = cx(&url, &auth_server(), &settings);
    let row = format!(
        r#"{BASE}INSERT INTO "Message"(id,"conversationId","senderProfileId",body) VALUES ('m1','k1','{Q}','see you at the school gate')"#
    );
    run(&mut owner, &row).await;
    let elsewhere = Translator::shared(cx.db.clone(), &cx.config);
    let opts = BatchOpts {
        source: Some("api"),
        ..BatchOpts::default()
    };
    let text = ["the kitchen is quite small".to_owned()];
    let same = elsewhere.translate_batch(&text, "vi", opts, None).await;
    assert_eq!(same.unwrap(), text);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
    let who = Some(signed_in(P, false));
    let (status, _, body) = send(routes(), &cx, Method::POST, HERE, who, ASK).await;
    let original =
        r#"{"items":[{"id":"m1","text":"see you at the school gate","translated":false}]}"#;
    assert_eq!((status, &*body), (200, original));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

/// A box model on this machine: it tells what it was asked, and knows one sentence.
fn box_model() -> (String, mpsc::Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tell, asked) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let mut size = 0;
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).unwrap();
                if line.trim_end().is_empty() {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
                    size = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; size];
            stream.read_exact(&mut body).unwrap();
            let question: Value = serde_json::from_slice(&body).unwrap();
            let known = |text: &Value| match text.as_str().unwrap() {
                "phòng có máy lạnh không" => "Does the room have air conditioning?",
                _ => "",
            };
            let answers = question["texts"].as_array().unwrap();
            let answers: Vec<&str> = answers.iter().map(known).collect();
            let body = json!({ "translations": answers }).to_string();
            let size = body.len();
            write!(
                stream.get_mut(),
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {size}\r\n\r\n{body}"
            )
            .unwrap();
            tell.send(question).unwrap();
        }
    });
    (base, asked)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_real_translator_saves_no_private_text() {
    let (url, mut owner) = database().await;
    let (mt, asked) = box_model();
    let cx = cx(&url, &auth_server(), &[("MT_LOCAL_URL", &mt)]);
    let rows = format!(
        r#"{BASE}INSERT INTO "Message"(id,"conversationId","senderProfileId",body) VALUES
           ('m1','k1','{Q}','phong co may lanh khong'), ('m2','k1','{Q}','nha nay co cho nuoi meo khong')"#
    );
    run(&mut owner, &rows).await;
    let body = r#"{"conversationId":"k1","messageIds":["m1","m2"],"target":"en","v":2}"#;
    let who = Some(signed_in(P, false));
    let (status, _, body) = send(routes(), &cx, Method::POST, HERE, who, body).await;
    assert_eq!(status, 200, "{body}");
    let answer: Value = serde_json::from_str(&body).unwrap();
    let first =
        json!({ "id": "m1", "text": "Does the room have air conditioning?", "translated": true });
    assert_eq!(answer["items"][0], first);
    // Refused, and nobody else to ask: final.
    let second =
        json!({ "id": "m2", "text": "nha nay co cho nuoi meo khong", "translated": false });
    assert_eq!(answer["items"][1], second);
    let question = asked.recv().unwrap();
    assert_eq!(
        (&question["source"], &question["target"]),
        (&json!("vi"), &json!("en"))
    );
    let saved = r#"SELECT (SELECT count(*) FROM "Translation") || ' ' || (SELECT count(*) FROM kv_store WHERE key LIKE 'chat-tr:en:k1:%')"#;
    assert_eq!(state(&mut owner, saved).await, "0 1");
}
