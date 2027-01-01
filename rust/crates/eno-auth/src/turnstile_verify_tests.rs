//! The cases come from `oracle/cases.ts`, which runs the TypeScript function against a server on the same machine.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
};

use eno_fetch::HangUp;
use serde::Deserialize;
use serde_json::json;

use super::*;

#[derive(Deserialize)]
struct Case {
    /// Left out: `a-secret`. Empty: not configured.
    secret: Option<String>,
    #[serde(default, deserialize_with = "present")]
    token: Option<Value>,
    /// The token is this text, so many times.
    repeat: Option<(String, usize)>,
    ip: Option<String>,
    host: Option<String>,
    /// Left out: 200.
    status: Option<u16>,
    #[serde(default)]
    answer: String,
    /// The answer, where it is not UTF-8.
    bytes: Option<Vec<u8>>,
    /// The body Cloudflare got; none when it was not asked.
    sent: Option<String>,
    out: bool,
    log: Vec<(String, String)>,
    /// What `isProductionEnoHost` said of each name it was asked about.
    #[serde(default)]
    hosts: Vec<(Option<String>, bool)>,
    /// `JSON.parse` takes the answer, `js_compat::json` does not (decision 21).
    #[serde(default)]
    only_javascript: bool,
}

/// `null` is a token too, unlike a field that is not there.
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

fn cfg(secret: Option<&str>) -> TurnstileCfg {
    let secret = secret.map(|s| ("TURNSTILE_SECRET_KEY".to_owned(), s.to_owned()));
    TurnstileCfg::new(&Config::new(secret))
}

/// The lines of this file's code, without a subscriber crate.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<(String, String)>>>);

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("eno_auth")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                if f.name() == "message" {
                    self.0 = format!("{v:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        let level = event.metadata().level().as_str().to_lowercase();
        self.0.lock().unwrap().push((level, message.0));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

fn question(stream: &mut TcpStream) -> (String, String) {
    let mut got = Vec::new();
    loop {
        let mut piece = [0; 8192];
        let size = stream.read(&mut piece).unwrap();
        got.extend_from_slice(&piece[..size]);
        let whole = String::from_utf8_lossy(&got).into_owned();
        if let Some((head, body)) = whole.split_once("\r\n\r\n") {
            let head = head.to_lowercase();
            let length = head.split("content-length: ").nth(1).unwrap();
            let length: usize = length.lines().next().unwrap().parse().unwrap();
            if body.len() >= length {
                return (head, body.to_owned());
            }
        }
        assert!(size > 0, "a question that broke off");
    }
}

type Shared<T> = Arc<Mutex<T>>;
/// Head and body of each question.
type Asked = Shared<Vec<(String, String)>>;

/// Gives the answer that is in the first place and puts the question in the second.
fn server() -> (String, Shared<Vec<u8>>, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/siteverify", listener.local_addr().unwrap());
    let (answer, asked) = (Shared::<Vec<u8>>::default(), Asked::default());
    let (gives, keeps) = (answer.clone(), Arc::clone(&asked));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let got = question(&mut stream);
            keeps.lock().unwrap().push(got);
            let answer = gives.lock().unwrap().clone();
            stream.write_all(&answer).unwrap();
        }
    });
    (url, answer, asked)
}

#[tokio::test]
async fn every_answer_and_line_is_the_one_typescript_gives() {
    let kept = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/area-auth-3.json"
    );
    let file = std::env::var("ENO_TURNSTILE_CASES").unwrap_or_else(|_| kept.to_owned());
    let cases = js_compat::json::parse(&std::fs::read_to_string(file).unwrap()).unwrap();
    let cases: Vec<Case> = serde_json::from_value(cases).unwrap();
    assert!(cases.len() > 200);
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    let (url, answer, asked) = server();
    let fetch = Fetch::inside(HangUp::Fails, &[&url]).unwrap();
    for (number, case) in cases.iter().enumerate() {
        let body = case
            .bytes
            .clone()
            .unwrap_or_else(|| case.answer.clone().into_bytes());
        let head = format!(
            "HTTP/1.1 {} X\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            case.status.unwrap_or(200),
            body.len()
        );
        *answer.lock().unwrap() = [head.into_bytes(), body].concat();
        asked.lock().unwrap().clear();
        log.0.lock().unwrap().clear();
        let hosts: HashMap<Option<&str>, bool> =
            case.hosts.iter().map(|(h, l)| (h.as_deref(), *l)).collect();
        let service = Service {
            url: &url,
            limit: LIMIT,
            is_live: |host: Option<&str>| hosts[&host],
        };
        let token = match &case.repeat {
            Some((piece, times)) => Some(json!(piece.repeat(*times))),
            None => case.token.clone(),
        };
        let out = service
            .verify(
                &cfg(case.secret.as_deref().or(Some("a-secret"))),
                &fetch,
                token.as_ref(),
                case.ip.as_deref(),
                case.host.as_deref(),
            )
            .await;

        let asked = asked.lock().unwrap();
        assert!(asked.len() <= 1, "case {number}");
        let sent = asked.first().map(|(_, body)| body);
        assert_eq!(sent, case.sent.as_ref(), "case {number}");
        if let Some((head, _)) = asked.first() {
            assert!(head.starts_with("post /siteverify http/1.1\r\n"));
            let kind = "content-type: application/x-www-form-urlencoded";
            assert!(head.lines().any(|line| line == kind), "{head}");
        }
        if case.only_javascript {
            assert!(out, "case {number}");
            continue;
        }
        assert_eq!(out, case.out, "case {number}");
        // The text of a runtime error is the runtime's own.
        let unreachable = "[turnstile] verify unreachable — allowing";
        let lines: Vec<_> = log.0.lock().unwrap().clone();
        let lines = lines.into_iter().map(|(level, line)| {
            let ours = line.starts_with(unreachable);
            (level, if ours { unreachable.to_owned() } else { line })
        });
        assert_eq!(lines.collect::<Vec<_>>(), case.log, "case {number}");
    }
}

#[tokio::test]
async fn no_answer_in_time_lets_the_visitor_through() {
    // Its lines are nobody's; but a line first met on a thread without a log would stay silent for the test above.
    let _guard = tracing::subscriber::set_default(Log::default());
    let cfg = cfg(Some("a-secret"));
    let token = json!("a-token");
    let gone = TcpListener::bind("127.0.0.1:0").unwrap();
    let nobody = format!("http://{}/", gone.local_addr().unwrap());
    drop(gone);
    // One accepts and says nothing, one stops within a body that would have refused.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let silent_url = format!("http://{}/", silent.local_addr().unwrap());
    let stalls = TcpListener::bind("127.0.0.1:0").unwrap();
    let stalls_url = format!("http://{}/", stalls.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut stream = stalls.accept().unwrap().0;
        question(&mut stream);
        let part = b"HTTP/1.1 200 OK\r\ncontent-length: 17\r\n\r\n{\"success\":false";
        stream.write_all(part).unwrap();
        std::thread::sleep(Duration::from_secs(5));
    });
    for url in [&nobody, &silent_url, &stalls_url] {
        let fetch = Fetch::inside(HangUp::Fails, &[url]).unwrap();
        let service = Service {
            url,
            limit: Duration::from_millis(300),
            is_live: |_: Option<&str>| true,
        };
        let started = std::time::Instant::now();
        let host = Some("eno.vn");
        let out = service.verify(&cfg, &fetch, Some(&token), None, host).await;
        assert!(out, "{url}");
        assert!(started.elapsed() < Duration::from_secs(3), "{url}");
    }
}

/// What needs no call, through the public function and the client a route has.
#[tokio::test]
async fn without_a_secret_or_a_token_nobody_is_asked() {
    fn sendable<T: Send>(future: T) -> T {
        future
    }
    let fetch = Fetch::public().unwrap();
    let long = json!("x".repeat(2049));
    for (secret, token, out) in [
        (None, None, true),
        (Some(" \u{feff}"), Some(&long), true),
        (Some("a-secret"), None, false),
        (Some("a-secret"), Some(&long), false),
    ] {
        let cfg = cfg(secret);
        let answer = verify_turnstile(&cfg, &fetch, token, Some("192.0.2.1"), Some("eno.vn"));
        assert_eq!(sendable(answer).await, out);
        assert!(!format!("{cfg:?}").contains("a-secret"));
    }
}

/// Written out here: at another address the answer is no JSON, and then every visitor passes.
#[test]
fn a_route_asks_cloudflare_for_five_seconds_at_most() {
    let live = live(VERIFY_URL);
    assert_eq!(
        live.url,
        "https://challenges.cloudflare.com/turnstile/v0/siteverify"
    );
    assert_eq!(live.limit, Duration::from_secs(5));
}

/// The recorded cases bring the answers of `isProductionEnoHost` with them; this holds the function a route uses to the same
/// answers.
#[test]
fn the_live_sites_are_the_ones_typescript_knows() {
    let kept = include_str!("../tests/fixtures/area-auth-3.json");
    let cases: Vec<Case> = serde_json::from_value(js_compat::json::parse(kept).unwrap()).unwrap();
    let is_live = live(VERIFY_URL).is_live;
    assert!(is_live(Some("eno.vn")));
    assert!(!is_live(Some("localhost")));
    for (host, live) in cases.iter().flat_map(|case| &case.hosts) {
        assert_eq!(is_live(host.as_deref()), *live, "{host:?}");
    }
}
