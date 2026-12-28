//! Expected values: `fleet/.../oracle/gen.ts` ran the TypeScript with a scripted network and a Gemini double.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use futures_util::FutureExt;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::panic::AssertUnwindSafe;
use std::sync::Mutex;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../../tests/fixtures/shared-lib_ai-1.json")).unwrap()
}

fn list<'a>(v: &'a Value, name: &str) -> &'a Vec<Value> {
    v[name].as_array().unwrap()
}

fn request(model: &str, contents: &Value, config: &Value) -> GenRequest {
    GenRequest {
        model: model.to_owned(),
        contents: contents.clone(),
        config: config.as_object().unwrap().clone(),
    }
}

fn effort(name: &str) -> Effort {
    if name == "high" {
        Effort::High
    } else {
        Effort::Medium
    }
}

#[test]
fn contents_as_typescript_reads_them() {
    for case in list(&fixture(), "contents") {
        let got = to_claude_messages(&case["in"]).map(|m| js_json::stringify(&m).unwrap());
        assert_eq!(got.as_deref(), case["out"].as_str(), "{}", case["in"]);
    }
}

#[test]
fn schemas_as_typescript_writes_them() {
    for case in list(&fixture(), "schemas") {
        let got = js_json::stringify(&to_json_schema(&case["in"])).unwrap();
        assert_eq!(got, case["out"].as_str().unwrap(), "{}", case["in"]);
    }
}

#[test]
fn plans_as_typescript_makes_them() {
    for case in list(&fixture(), "plans") {
        let req = request("m", &case["contents"], &case["config"]);
        let unasked = effort(case["unasked"].as_str().unwrap());
        let got = plan_for(&req, "claude-sonnet-5-6", unasked);
        let want = &case["out"];
        let Some(got) = got else {
            assert!(want.is_null(), "{case}");
            continue;
        };
        let body = js_json::stringify(&js_json::as_javascript(got.body)).unwrap();
        assert_eq!(body, want["body"].as_str().unwrap(), "{case}");
        let mode = match got.json {
            JsonMode::No => None,
            JsonMode::Schema => Some("schema"),
            JsonMode::Free => Some("free"),
        };
        assert_eq!(mode, want["json"].as_str(), "{case}");
        // The TypeScript hands an unusable limit on; the SDK refuses it at the call.
        let ms = want["timeout"].as_f64().unwrap();
        match got.timeout {
            Ok(limit) => assert_eq!(limit.as_millis() as f64, ms, "{case}"),
            Err(why) => assert!(ms < 0.0 || ms.fract() != 0.0, "{why} {case}"),
        }
    }
}

#[test]
fn answers_as_typescript_shapes_them() {
    for case in list(&fixture(), "answers") {
        let mode = match case["json"].as_str() {
            Some("free") => JsonMode::Free,
            Some(_) => JsonMode::Schema,
            None => JsonMode::No,
        };
        let got = as_gemini_response(&case["msg"], mode).unwrap();
        let got = js_json::stringify(&got).unwrap();
        assert_eq!(got, case["out"].as_str().unwrap(), "{case}");
    }
}

#[test]
fn who_receives_the_data() {
    let env = |pairs: &[(&str, &str)]| {
        AiEnv::new(Arc::new(Config::new(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
        )))
    };
    let none = env(&[("ANTHROPIC_API_KEY", "  ")]);
    assert!(!claude_configured(&none));
    assert_eq!(
        js_json::stringify(&ai_recipient(&none)).unwrap(),
        r#"{"recipient":"Google Cloud (Vertex AI, Gemini)","location":"global"}"#
    );
    assert!(claude_first(&none, None, CLAUDE_MODEL).is_none());
    let both = env(&[("ANTHROPIC_API_KEY", " k "), ("GEMINI_LOCATION", " eu")]);
    assert_eq!(
        ai_recipient(&both),
        AiRecipient {
            recipient: "Anthropic (Claude); Google Cloud (Vertex AI, Gemini) as backup".into(),
            location: "United States (Anthropic); Google  eu (backup)".into(),
        }
    );
    let ai = claude_first(&both, None, CLAUDE_MODEL).unwrap();
    assert!(!format!("{ai:?} {:?} {both:?}", ai.claude).contains(" k "));
}

// ---- behaviour

#[derive(Default)]
struct Double {
    calls: Mutex<Vec<Value>>,
    fails: bool,
}

impl Double {
    fn record(&self, method: &str, req: &GenRequest) -> Result<(), GeminiError> {
        self.calls
            .lock()
            .unwrap()
            .push(json!({ "method": method, "params": {
            "model": req.model, "contents": req.contents, "config": req.config } }));
        if self.fails {
            return Err(GeminiError {
                name: "ApiError".into(),
                status: Some(503),
                message: "gemini down".into(),
            });
        }
        Ok(())
    }
}

fn said(t: &str) -> GenResponse {
    GenResponse {
        text: t.to_owned(),
        ..GenResponse::default()
    }
}

impl GeminiApi for Double {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move { self.record("generate", req).map(|()| said("from gemini")) })
    }

    fn generate_content_stream<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        Box::pin(async move {
            self.record("stream", req)?;
            let chunks = stream::iter([Ok(said("g1")), Ok(said("g2"))]);
            Ok(Box::pin(chunks) as BoxStream<'static, _>)
        })
    }

    fn count_tokens<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async move { self.record("count", req).map(|()| Some(7)) })
    }
}

/// Answers the scripted answers in order and keeps what was asked.
fn server(answers: Vec<Value>) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        for connection in listener.incoming() {
            let (Ok(mut connection), Some(answer)) = (connection, answers.next()) else {
                return;
            };
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || {
                let mut got = Vec::new();
                let mut piece = [0; 4096];
                let (head, body) = loop {
                    let n = connection.read(&mut piece).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&piece[..n]);
                    let all = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = all.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let length: usize = header(head, "content-length")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                kept.lock().unwrap().push(json!({
                    "path": head.split(' ').nth(1),
                    "body": body,
                    "auth": header(&head, "authorization"),
                    "version": header(&head, "anthropic-version"),
                    "agent": header(&head, "user-agent"),
                    "type": header(&head, "content-type"),
                    "timeout": header(&head, "x-stainless-timeout"),
                    "helper": header(&head, "x-stainless-helper-method"),
                }));
                if answer["hangUp"] == true {
                    return;
                }
                if let Some(ms) = answer["delay"].as_u64() {
                    std::thread::sleep(Duration::from_millis(ms));
                }
                let body = answer["body"].as_str().unwrap_or_default();
                let status = answer["status"].as_u64().unwrap_or(200);
                let mut out = format!(
                    "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-length: {}\r\n",
                    body.len()
                );
                match answer["headers"].as_object() {
                    Some(headers) => {
                        for (name, value) in headers {
                            out += &format!("{name}: {}\r\n", value.as_str().unwrap());
                        }
                    }
                    None => out += "content-type: application/json\r\n",
                }
                out += "\r\n";
                out += body;
                let _ = connection.write_all(out.as_bytes());
            });
        }
    });
    (address, seen)
}

fn header(head: &str, name: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (n, v) = line.split_once(':')?;
        n.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
    })
}

/// The messages of the log lines, without a subscriber crate.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("eno_ai")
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
        self.0.lock().unwrap().push(message.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// The texts of the runtime's own parser and type errors differ.
fn is_of_the_runtime(message: &str) -> bool {
    message.contains("JSON Parse") || message.contains("(evaluating '")
}

#[tokio::test]
async fn behaviour_as_typescript_has_it() {
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    let mut wrong = Vec::new();
    for (number, case) in list(&fixture(), "scen").iter().enumerate() {
        log.0.lock().unwrap().clear();
        if AssertUnwindSafe(behaves(number, case, &log))
            .catch_unwind()
            .await
            .is_err()
        {
            wrong.push(number);
        }
    }
    assert!(wrong.is_empty(), "cases {wrong:?}");
}

async fn behaves(number: usize, case: &Value, log: &Log) {
    let (address, seen) = server(case["answers"].as_array().unwrap().clone());
    let host = address.trim_start_matches("http://").to_owned();
    let env = AiEnv::new(Arc::new(Config::new([
        ("ANTHROPIC_API_KEY".to_owned(), "test-key".to_owned()),
        ("ANTHROPIC_BASE_URL".to_owned(), address.clone()),
    ])));
    let double = Arc::new(Double {
        fails: case["geminiFails"] == true,
        ..Double::default()
    });
    let gemini = (case["gemini"] == true).then(|| Arc::clone(&double) as Arc<dyn GeminiApi>);
    let mut ai = claude_first(&env, gemini, CLAUDE_MODEL).unwrap();
    match case["via"].as_str() {
        Some("judge") => ai = ai.as_judge(),
        Some("second") => ai = ai.as_second_reader(),
        _ => {}
    }
    let cancel = CancellationToken::new();
    match case["abort"].as_str() {
        Some("before") => cancel.cancel(),
        Some("during") => {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(30)).await;
                cancel.cancel();
            });
        }
        _ => {}
    }
    let o = CallOpts {
        cancel: Some(cancel),
    };
    let req = request(
        case["model"].as_str().unwrap(),
        &case["contents"],
        &case["config"],
    );
    let mut chunks = Vec::new();
    let outcome: Result<String, AiError> = match case["op"].as_str().unwrap() {
        "generate" => ai
            .generate_content(&req, &o)
            .await
            .map(|r| js_json::stringify(&r).unwrap()),
        "count" => ai
            .count_tokens(&req, &o)
            .await
            .map(|n| js_json::stringify(&n).unwrap()),
        _ => match ai.generate_content_stream(&req, &o).await {
            Err(e) => Err(e),
            Ok(mut stream) => {
                let mut end = Ok("stream".to_owned());
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(c) => chunks.push(Value::from(js_json::stringify(&c).unwrap())),
                        Err(e) => end = Err(e),
                    }
                }
                end
            }
        },
    };
    let context = format!("case {number}: {case}");
    let zero = case["config"]["httpOptions"]["timeout"] == 0;
    match outcome {
        Ok(got) => {
            let want = case["ok"]
                .as_str()
                .unwrap_or_else(|| panic!("{got}: {context}"));
            // The Gemini double of the TypeScript answers a bare `{ text }`.
            if got.contains("\"candidates\":[]") {
                let want: Value = serde_json::from_str(want).unwrap();
                assert!(
                    got.starts_with(&format!("{{\"text\":{}", want["text"])),
                    "{context}"
                );
            } else {
                assert_eq!(got, want, "{context}");
            }
        }
        Err(e) => {
            let want = &case["err"];
            assert_eq!(e.name(), want["name"].as_str().unwrap(), "{e} {context}");
            if !is_of_the_runtime(want["message"].as_str().unwrap()) {
                assert_eq!(
                    e.to_string().replace(&host, "api.anthropic.com"),
                    want["message"].as_str().unwrap(),
                    "{context}"
                );
            }
        }
    }
    // The double of the TypeScript yields `{ text }` alone.
    let want_chunks = list(case, "chunks");
    assert_eq!(chunks.len(), want_chunks.len(), "{chunks:?} {context}");
    for (got, want) in chunks.iter().zip(want_chunks) {
        let (got, want) = (got.as_str().unwrap(), want.as_str().unwrap());
        if got.contains("\"candidates\":[]") {
            let want: Value = serde_json::from_str(want).unwrap();
            assert!(
                got.starts_with(&format!("{{\"text\":{}", want["text"])),
                "{context}"
            );
        } else {
            assert_eq!(got, want, "{context}");
        }
    }

    let warns: Vec<String> = log
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|line| line.replace(&host, "api.anthropic.com"))
        .collect();
    let want_warns = list(case, "warns");
    assert_eq!(warns.len(), want_warns.len(), "{warns:?} {context}");
    for (got, want) in warns.iter().zip(want_warns) {
        let want = want.as_str().unwrap();
        if zero {
            // A server of this machine can be faster than the clock's smallest step.
            assert!(got.contains("timed out after 0s") || got == want, "{got}");
        } else if let Some((start, _)) = want.split_once("SyntaxError: ") {
            assert!(got.starts_with(&format!("{start}SyntaxError: ")), "{got}");
        } else if is_of_the_runtime(want) {
            let start = "[ai] claude → gemini fallback {";
            assert!(got.starts_with(start), "{got} {context}");
        } else {
            assert_eq!(got, want, "{context}");
        }
    }

    let mut calls = double.calls.lock().unwrap().clone();
    let mut want_calls = list(case, "calls").clone();
    for (got, want) in calls.iter_mut().zip(&mut want_calls) {
        // Decision 50, and the time left differs by the milliseconds this run took.
        if case["op"] != "generate" || warns.is_empty() {
            continue;
        }
        let limit = case["config"]["httpOptions"]["timeout"]
            .as_f64()
            .unwrap_or(0.0);
        if limit == 0.0 {
            want["params"]["config"]["httpOptions"]["timeout"] = 45_000.into();
        } else {
            let got = got["params"]["config"]["httpOptions"]["timeout"]
                .as_u64()
                .unwrap();
            let want_left = want["params"]["config"]["httpOptions"]["timeout"]
                .as_u64()
                .unwrap();
            assert!(got.abs_diff(want_left) < 500, "{got} {want_left} {context}");
            want["params"]["config"]["httpOptions"]["timeout"] = got.into();
        }
    }
    assert_eq!(calls, want_calls, "{context}");

    // What an aborted or an already late call still sends is a matter of timing.
    if case["abort"].is_null() && !zero {
        let seen = seen.lock().unwrap().clone();
        assert_eq!(&seen, list(case, "seen"), "{context}");
    }
}

#[tokio::test]
async fn a_plain_gemini_client_passes_everything_through() {
    let double = Arc::new(Double::default());
    let ai = claude_first(
        &AiEnv::default(),
        Some(Arc::clone(&double) as Arc<dyn GeminiApi>),
        CLAUDE_MODEL,
    )
    .unwrap()
    .as_second_reader();
    let req = request("claude-x", &json!("hi"), &json!({ "a": 1 }));
    let o = CallOpts::default();
    ai.generate_content(&req, &o).await.unwrap();
    assert_eq!(
        ai.generate_content_stream(&req, &o)
            .await
            .unwrap()
            .count()
            .await,
        2
    );
    assert_eq!(ai.count_tokens(&req, &o).await.unwrap(), Some(7));
    for call in double.calls.lock().unwrap().iter() {
        assert_eq!(call["params"]["model"], "claude-x");
        assert_eq!(call["params"]["config"], json!({ "a": 1 }));
    }
    assert_eq!(ai.model, CLAUDE_MODEL);
}
