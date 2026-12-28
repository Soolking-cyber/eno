#![allow(clippy::unwrap_used, clippy::panic)]
//! The recordings under `tests/fixtures/speech-*.jsonl` come from the TypeScript (`oracle/pure.ts`, `http.ts`, `tts.ts`), one case a line.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use eno_fetch::HangUp;
use futures_util::{StreamExt, stream};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{Instant, sleep},
};

use super::*;
use crate::pace::{VoicePace, VoiceStyle};

pub(crate) const TEXT: &str = include_str!("../tests/fixtures/speech-text.jsonl");
const REST: &str = include_str!("../tests/fixtures/speech-soniox-rest.jsonl");

pub(crate) fn lines(text: &str) -> Vec<Value> {
    let lines = text.lines();
    lines.map(|l| serde_json::from_str(l).unwrap()).collect()
}

/// A text of the recordings as bytes: each letter is one.
pub(crate) fn bytes(text: &Value) -> Vec<u8> {
    let letters = text.as_str().unwrap().chars();
    letters.map(|c| u8::try_from(c).unwrap()).collect()
}

pub(crate) fn config(env: &[(&str, &str)]) -> Config {
    Config::new(env.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())))
}

pub(crate) fn style(of: &Value) -> VoiceStyle {
    let number = |name: &str| u32::try_from(of[name].as_u64().unwrap()).unwrap();
    VoiceStyle {
        pace: match of["pace"].as_str().unwrap() {
            "slowest" => VoicePace::Slowest,
            "gentle" => VoicePace::Gentle,
            "natural" => VoicePace::Natural,
            "quick" => VoicePace::Quick,
            other => panic!("{other}"),
        },
        loud: of["loud"].as_bool().unwrap(),
        gap_ms: number("gapMs"),
        pause_ms: number("pauseMs"),
        language: of["language"].as_str().map(str::to_owned),
    }
}

/// Soniox at an address of this machine, with a client that may go there.
pub(crate) fn soniox_at(rest: &str, tts: &str) -> (Fetch, SonioxConfig) {
    let origin = if rest.is_empty() { tts } else { rest }.replace("ws://", "http://");
    let leak = |s: &str| &*Box::leak(s.to_owned().into_boxed_str());
    let cfg = SonioxConfig {
        key: "k".repeat(40),
        rest: leak(rest),
        ws: "",
        model: String::new(),
        tts: leak(tts),
        tts_model: "tts-rt-v2".into(),
    };
    (Fetch::inside(HangUp::Fails, &[&origin]).unwrap(), cfg)
}

/// Plays the answers of a recorded case, one a connection, and writes down what was asked, in the words of `oracle/http.ts`.
pub(crate) struct Server {
    pub(crate) url: String,
    asks: Arc<Mutex<Vec<Value>>>,
    gone: Arc<AtomicUsize>,
}

impl Server {
    pub(crate) async fn start(answers: &Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            asks: Arc::default(),
            gone: Arc::default(),
        };
        let mut answers = answers.as_array().unwrap().clone().into_iter();
        let (asks, gone) = (server.asks.clone(), server.gone.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let answer = answers.next().unwrap();
                let (asks, gone) = (asks.clone(), gone.clone());
                tokio::spawn(async move {
                    let asked = question(&mut stream).await;
                    asks.lock().unwrap().push(asked);
                    for step in answer.as_array().unwrap() {
                        sleep(Duration::from_millis(step[0].as_u64().unwrap())).await;
                        if step[1] == "hold" {
                            let _ = stream.read(&mut [0]).await;
                        } else if stream.write_all(&bytes(&step[1])).await.is_err() {
                            break;
                        }
                    }
                    let _ = stream.shutdown().await;
                    gone.fetch_add(1, Ordering::Relaxed);
                });
            }
        });
        server
    }

    pub(crate) fn asks(&self) -> Value {
        Value::Array(self.asks.lock().unwrap().clone())
    }

    /// Whether so many connections are over, at the latest in two seconds.
    pub(crate) async fn let_go(&self, of: usize) -> bool {
        for _ in 0..200 {
            if self.gone.load(Ordering::Relaxed) >= of {
                return true;
            }
            sleep(Duration::from_millis(10)).await;
        }
        false
    }
}

async fn question(stream: &mut tokio::net::TcpStream) -> Value {
    let mut asked = Vec::new();
    loop {
        assert_ne!(stream.read_buf(&mut asked).await.unwrap(), 0);
        let text: String = asked.iter().map(|&b| char::from(b)).collect();
        let Some((head, body)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let header = |name: &str| {
            head.lines().skip(1).find_map(|line| {
                let (is, value) = line.split_once(": ")?;
                is.eq_ignore_ascii_case(name).then(|| value.to_owned())
            })
        };
        let size = header("content-length").map_or(0, |size| size.parse().unwrap());
        if body.chars().count() < size {
            continue;
        }
        let kind = header("content-type");
        let boundary = kind.as_deref().and_then(|k| k.split_once("boundary="));
        let boundary = boundary.map_or("no boundary", |(_, b)| b);
        return json!({
            "line": head.lines().next(),
            "key": header("authorization").or(header("x-speech-key")),
            "class": header("x-speech-class"),
            "type": kind.as_deref().map(|kind| kind.replace(boundary, "BOUNDARY")),
            "body": body.replace(boundary, "BOUNDARY"),
        });
    }
}

/// A refused setting is remembered for the whole process: tests that read a refused one take turns.
pub(crate) static REFUSALS: Mutex<()> = Mutex::new(());

/// The log lines of this crate, in the words of `oracle/warnings.ts`.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Value>>>);

impl tracing::Subscriber for Log {
    fn enabled(&self, of: &tracing::Metadata<'_>) -> bool {
        of.target().starts_with("eno_classroom")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Fields(serde_json::Map<String, Value>);
        impl tracing::field::Visit for Fields {
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.0.insert(field.name().to_owned(), json!(value));
            }
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.record_str(field, &format!("{value:?}"));
            }
        }
        let mut fields = Fields(serde_json::Map::new());
        event.record(&mut fields);
        let message = fields.0.shift_remove("message");
        let level = match *event.metadata().level() {
            tracing::Level::WARN => "WARNING",
            other => other.as_str(),
        };
        let line = json!({ "level": level, "message": message, "rest": fields.0 });
        self.0.lock().unwrap().push(line);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// Reads the settings of `oracle/warnings.ts` in their order, and compares what each says in the log.
pub(crate) fn check_warnings(setting: &str, read: impl Fn(&str)) -> usize {
    let cases = lines(include_str!("../tests/fixtures/speech-warnings.jsonl"));
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    let mut ran = 0;
    for case in cases {
        let Some(value) = case[setting].as_str() else {
            continue;
        };
        read(value);
        let said = std::mem::take(&mut *log.0.lock().unwrap());
        assert_eq!(Value::Array(said), case["said"], "{value:?}");
        ran += 1;
    }
    ran
}

/// How many recorded cases run at a time: many of them only wait, but none may be late because of the others.
pub(crate) const TOGETHER: usize = 12;

/// Runs every recorded case whose function `run` knows, and compares questions, answer, time and connections.
pub(crate) async fn replay<F: Future<Output = Option<Value>>>(
    cases: &str,
    run: impl Fn(Value, String) -> F,
) -> usize {
    let done = lines(cases).into_iter().map(|case| {
        let run = &run;
        async move {
            let server = Server::start(&case["answers"]).await;
            let began = Instant::now();
            let Some(out) = run(case.clone(), server.url.clone()).await else {
                return 0;
            };
            let name = &case["name"];
            assert_eq!(out, case["out"], "{name}");
            assert_eq!(server.asks(), case["asks"], "{name}");
            let (took, ms) = (began.elapsed().as_millis(), case["ms"].as_u64().unwrap());
            assert!(took + 150 > ms.into(), "{name}: {took} for {ms}");
            assert!(took < u128::from(ms) + 3_000, "{name}: {took} for {ms}");
            let gone = usize::try_from(case["gone"].as_u64().unwrap()).unwrap();
            assert!(server.let_go(gone).await, "{name} keeps its connection");
            1
        }
    });
    let done = stream::iter(done).buffer_unordered(TOGETHER);
    done.fold(0, async |sum, one| sum + one).await
}

pub(crate) fn refused(error: SonioxError) -> Value {
    match error.detail {
        Some(_) => json!({ "err": error.status, "detail": true }),
        None => json!({ "err": error.status }),
    }
}

#[test]
fn the_configuration_is_read_as_in_typescript() {
    let _turn = REFUSALS.lock().unwrap_or_else(PoisonError::into_inner);
    let mut read = 0;
    for case in lines(TEXT) {
        let Some(env) = case["soniox"].as_object() else {
            continue;
        };
        let env: Vec<_> = env
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str().unwrap()))
            .collect();
        let is = soniox_config(&config(&env)).map(|cfg| {
            json!({
                "key": cfg.key, "rest": cfg.rest, "ws": cfg.ws, "tts": cfg.tts, "model": cfg.model, "ttsModel": cfg.tts_model
            })
        });
        assert_eq!(is, case["is"].as_object().map(|is| json!(is)), "{env:?}");
        read += 1;
    }
    assert_eq!(read, 18);
    // Every JavaScript object has these names; in TypeScript they give a configuration without addresses.
    let key = "k".repeat(40);
    for region in ["constructor", "__proto__"] {
        let env = [("SONIOX_API_KEY", key.as_str()), ("SONIOX_REGION", region)];
        assert!(soniox_config(&config(&env)).is_none());
    }
}

#[test]
fn a_refused_region_is_one_line_in_the_log_as_in_typescript() {
    let _turn = REFUSALS.lock().unwrap_or_else(PoisonError::into_inner);
    REFUSED_REGION
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    let key = "k".repeat(40);
    let ran = check_warnings("region", |region| {
        let env = [("SONIOX_API_KEY", key.as_str()), ("SONIOX_REGION", region)];
        let _ = soniox_config(&config(&env));
    });
    assert_eq!(ran, 9);
}

#[test]
fn a_turn_ends_by_age_as_in_typescript() {
    let bands = [
        ("adult", AgeBand::Adult),
        ("teen", AgeBand::Teen),
        ("child", AgeBand::Child),
        ("child-young", AgeBand::ChildYoung),
    ];
    for (name, band) in bands {
        let cases = lines(TEXT);
        let case = cases.iter().find(|case| case["band"] == name).unwrap();
        let is = js_compat::json::stringify(&stt_settings_for(band)).unwrap();
        assert_eq!(case["is"], is.as_str());
    }
}

#[tokio::test]
async fn a_key_is_asked_for_as_in_typescript() {
    let ran = replay(REST, async |case, url| {
        if case["fn"] != "mint" {
            return None;
        }
        let (http, cfg) = soniox_at(&url, "");
        let seconds = |n: usize| case["args"][n].as_f64().unwrap_or(f64::NAN);
        Some(match mint(&http, &cfg, seconds(0), seconds(1)).await {
            Ok(key) => json!({ "ok": key }),
            Err(error) => refused(error),
        })
    });
    assert_eq!(ran.await, 25);
}

#[test]
fn an_error_says_its_status_and_nothing_secret_is_printed() {
    let error = SonioxError::no_answer(Failure::Timeout);
    assert_eq!(error.to_string(), "soniox_502");
    assert_eq!(error.detail.as_deref(), Some("TimeoutError"));
    let (_, cfg) = soniox_at("http://127.0.0.1:1", "");
    assert!(!format!("{cfg:?}").contains("kkk"));
}
