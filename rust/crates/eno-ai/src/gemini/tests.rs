//! Against `tests/fixtures/gemini.jsonl`: what `@google/genai` 3.12.0 sent and made of the answers, recorded by
//! `w/shared-lib-18/oracle/gemini.ts`. The server here is on this machine.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::body;
use super::http::{TOKEN_URL, assertion};
use super::*;
use crate::claude_first::{CallOpts, GenRequest};
use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, RsaKeyPair, UnparsedPublicKey};
use eno_core::cx::Config;
use futures_util::StreamExt;
use serde_json::{Map, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

fn cases(kind: &str) -> Vec<Value> {
    include_str!("../../tests/fixtures/gemini.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .filter(|c| c["kind"] == kind)
        .collect()
}

/// A key made for this run.
fn key() -> &'static (String, Vec<u8>) {
    static KEY: OnceLock<(String, Vec<u8>)> = OnceLock::new();
    KEY.get_or_init(|| {
        let pair = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let der: Pkcs8V1Der<'_> = pair.as_der().unwrap();
        let text = js_compat::base64::encode(der.as_ref());
        let kind = "PRIVATE KEY";
        let pem = format!("-----BEGIN {kind}-----\n{text}\n-----END {kind}-----\n");
        (pem, pair.public_key().as_ref().to_vec())
    })
}

#[derive(Clone)]
struct Answer {
    status: u16,
    kind: String,
    body: String,
    delay: u64,
}

impl Answer {
    fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            kind: "application/json".to_owned(),
            body: body.to_owned(),
            delay: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct Asked {
    path: String,
    head: String,
    body: String,
}

impl Asked {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().find_map(|line| {
            let (n, v) = line.split_once(':')?;
            n.eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
        })
    }
}

/// A server that answers by the path: `/token` with a token, everything else with `answer`.
fn server(answer: Answer) -> (String, Arc<Mutex<Vec<Asked>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut connection) = connection else {
                return;
            };
            let (kept, answer) = (Arc::clone(&kept), answer.clone());
            std::thread::spawn(move || {
                let mut got = Vec::new();
                let mut piece = [0; 4096];
                let asked = loop {
                    let n = connection.read(&mut piece).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&piece[..n]);
                    let all = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = all.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let asked = Asked {
                        path: head.split(' ').nth(1).unwrap().to_owned(),
                        head: head.to_owned(),
                        body: body.to_owned(),
                    };
                    let length: usize = asked
                        .header("content-length")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break asked;
                    }
                };
                let answer = if asked.path == "/token" {
                    Answer::json(200, r#"{"access_token":"tok","expires_in":3599}"#)
                } else {
                    answer
                };
                kept.lock().unwrap().push(asked);
                std::thread::sleep(Duration::from_millis(answer.delay));
                let out = format!(
                    "HTTP/1.1 {} X\r\nconnection: close\r\ncontent-type: {}\r\ncontent-length: {}\r\n\r\n{}",
                    answer.status,
                    answer.kind,
                    answer.body.len(),
                    answer.body
                );
                let _ = connection.write_all(out.as_bytes());
            });
        }
    });
    (address, seen)
}

fn client(mode: &str) -> GeminiHttp {
    let location = match mode {
        "dev" => return GeminiHttp::developer("KEY").unwrap(),
        "regional" => "asia-southeast1",
        other => other,
    };
    let account = json!({ "client_email": "sa@p1.test", "private_key": key().0 });
    GeminiHttp::vertex("p1", location, &account).unwrap()
}

fn request(model: &str, contents: Value, config: Value) -> GenRequest {
    GenRequest {
        model: model.to_owned(),
        contents,
        config: config.as_object().cloned().unwrap_or_default(),
    }
}

fn plain(config: Value) -> GenRequest {
    request("m", "x".into(), config)
}

fn asked_config_is_empty(case: &Value) -> bool {
    case["req"]["config"].as_object().is_some_and(Map::is_empty)
}

#[tokio::test]
async fn every_request_is_the_sdks() {
    let (address, seen) = server(Answer::json(
        200,
        r#"{"totalTokens":5,"candidates":[{"content":{"parts":[{"text":"hi"}]}}]}"#,
    ));
    let mut clients = std::collections::HashMap::new();
    let mut n = 0;
    for case in cases("request") {
        let mode = case["mode"].as_str().unwrap().to_owned();
        let client = clients.entry(mode.clone()).or_insert_with(|| {
            let real = client(&mode);
            let base = real.base().to_owned();
            (base, real.at(&address).unwrap())
        });
        let asked = &case["req"];
        let req = request(
            asked["model"].as_str().unwrap(),
            asked["contents"].clone(),
            asked["config"].clone(),
        );
        seen.lock().unwrap().clear();
        let method = case["method"].as_str().unwrap();
        let o = CallOpts::default();
        let failed = match method {
            "countTokens" => client.1.count_tokens(&req, &o).await.err(),
            "generateContentStream" => client.1.generate_content_stream(&req, &o).await.err(),
            _ => client.1.generate_content(&req, &o).await.err(),
        };
        n += 1;
        let asked: Vec<Asked> = seen
            .lock()
            .unwrap()
            .iter()
            .filter(|a| a.path != "/token")
            .cloned()
            .collect();
        if let Some(why) = case["error"].as_str() {
            assert_eq!(failed.unwrap().message, why, "{case}");
            assert!(asked.is_empty());
            continue;
        }
        assert!(failed.is_none(), "{failed:?} {case}");
        let [call] = asked.as_slice() else {
            panic!("{} calls: {case}", asked.len());
        };
        // Host and path as the real client writes them.
        let origin = client.0.split_once("://").unwrap().1;
        let ours = format!("https://{}{}", origin.split('/').next().unwrap(), call.path);
        assert_eq!(ours, case["url"], "{case}");
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let mut theirs = case["body"].clone();
        // A `config: {}` and none at all are one empty map here; only the first gets an empty `generationConfig`.
        if asked_config_is_empty(&case) {
            theirs.as_object_mut().unwrap().remove("generationConfig");
        }
        assert_eq!(body, theirs, "{case}");
        assert_eq!(
            call.header("x-goog-api-key").as_deref(),
            case["key"].as_str()
        );
        assert_eq!(
            call.header("authorization").as_deref(),
            case["auth"].as_str()
        );
        assert_eq!(
            call.header("content-type").as_deref(),
            case["type"].as_str()
        );
        assert_eq!(
            call.header("x-server-timeout").as_deref(),
            case["timeout"].as_str(),
            "{case}"
        );
        assert_eq!(
            call.header("user-agent").as_deref(),
            Some("google-genai-sdk/3.12.0")
        );
    }
    assert!(n > 80, "{n}");
}

#[tokio::test]
async fn every_answer_is_read_as_the_sdk_reads_it() {
    let mut n = 0;
    for case in cases("reply") {
        let (address, _) = server(Answer {
            status: u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
            kind: case["type"].as_str().unwrap().to_owned(),
            body: case["body"].as_str().unwrap().to_owned(),
            delay: 0,
        });
        let client = client("dev").at(&address).unwrap();
        let got = client
            .generate_content(&plain(json!({})), &CallOpts::default())
            .await;
        match got {
            Ok(got) => {
                let mut ours = serde_json::to_value(&got).unwrap();
                let mut theirs = case["ok"].clone();
                // `trafficType` is not kept.
                if let Some(usage) = theirs
                    .get_mut("usageMetadata")
                    .and_then(Value::as_object_mut)
                {
                    usage.remove("trafficType");
                }
                if let Some(map) = ours.as_object_mut() {
                    map.retain(|_, v| !v.is_null());
                }
                assert_eq!(ours, theirs, "{}", case["name"]);
            }
            Err(e) => {
                let err = &case["err"];
                assert_eq!(e.name, err["name"].as_str().unwrap(), "{}", case["name"]);
                assert_eq!(e.status.map(u64::from), err["status"].as_u64());
                assert_eq!(
                    e.message,
                    err["message"].as_str().unwrap(),
                    "{}",
                    case["name"]
                );
            }
        }
        n += 1;
    }
    assert_eq!(n, 8);
}

#[tokio::test]
async fn asked_as_often_as_the_sdk_asks() {
    for case in cases("retry") {
        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        // Status 0 stands for a connection that fails.
        let (address, seen) = server(Answer::json(status.max(200), "{}"));
        let address = if status == 0 {
            let closed = TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", closed.local_addr().unwrap())
        } else {
            address
        };
        let client = client("dev").at(&address).unwrap();
        let attempts = case["attempts"].as_u64().unwrap();
        let req = plain(json!({ "httpOptions": { "retryOptions": {
            "attempts": attempts, "initialDelay": 0.001, "maxDelay": 0.002 } } }));
        let failed = client
            .generate_content(&req, &CallOpts::default())
            .await
            .unwrap_err();
        if status == 0 {
            assert_eq!(failed.name, "Error");
        } else {
            assert_eq!(failed.status, Some(status), "{case}");
            let asked = seen.lock().unwrap().len();
            assert_eq!(asked as u64, case["asked"].as_u64().unwrap(), "{case}");
        }
    }
    // Without `retryOptions` one question, whatever the answer.
    let (address, seen) = server(Answer::json(503, "{}"));
    let client = client("dev").at(&address).unwrap();
    let (req, o) = (plain(json!({})), CallOpts::default());
    assert!(client.generate_content(&req, &o).await.is_err());
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_time_limit_and_a_signal_abort() {
    let mut late = Answer::json(200, "{}");
    late.delay = 400;
    let (address, _) = server(late);
    let client = client("dev").at(&address).unwrap();
    let req = plain(json!({ "httpOptions": { "timeout": 50 } }));
    let e = client
        .generate_content(&req, &CallOpts::default())
        .await
        .unwrap_err();
    assert_eq!((e.name.as_str(), e.status), ("AbortError", None));
    assert_eq!(e.message, "The operation was aborted.");
    let cancel = CancellationToken::new();
    cancel.cancel();
    let o = CallOpts {
        cancel: Some(cancel),
    };
    let e = client.generate_content(&plain(json!({})), &o).await;
    assert_eq!(e.unwrap_err().name, "AbortError");
}

#[tokio::test]
async fn a_stream_is_read_to_its_end() {
    let case = cases("stream")
        .into_iter()
        .find(|c| c["name"] == "two")
        .unwrap();
    let body: String = case["chunks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap())
        .collect();
    let (address, seen) = server(Answer {
        status: 200,
        kind: "text/event-stream".to_owned(),
        body,
        delay: 0,
    });
    let client = client("global").at(&address).unwrap();
    let chunks = client
        .generate_content_stream(&plain(json!({})), &CallOpts::default())
        .await
        .unwrap();
    let texts: Vec<String> = chunks.map(|c| c.unwrap().text).collect().await;
    assert_eq!(json!(texts), case["texts"]);
    // The token is asked for once and kept.
    let (req, o) = (plain(json!({})), CallOpts::default());
    assert!(client.generate_content_stream(&req, &o).await.is_ok());
    let seen = seen.lock().unwrap();
    assert_eq!(seen.iter().filter(|a| a.path == "/token").count(), 1);
    assert!(
        seen.iter()
            .any(|a| a.path.ends_with(":streamGenerateContent?alt=sse"))
    );
}

/// A signal that fires while a stream runs: what has arrived is still given, the next read is the abort.
#[tokio::test]
async fn a_signal_ends_a_running_stream_as_in_the_sdk() {
    let piece = |t: &Value| {
        let event = json!({ "candidates": [{ "content": { "parts": [{ "text": t }] } }] });
        format!("data: {event}\n\n")
    };
    let mut n = 0;
    for line in include_str!("../../tests/fixtures/gemini-abort.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let writes: Vec<String> = case["writes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w.as_array().unwrap().iter().map(piece).collect())
            .collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let _ = connection.read(&mut [0; 8192]);
            let head =
                "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: text/event-stream\r\n\r\n";
            let _ = connection.write_all(head.as_bytes());
            for write in writes {
                let _ = connection.write_all(write.as_bytes());
                std::thread::sleep(Duration::from_millis(150));
            }
        });
        let client = client("dev").at(&address).unwrap();
        let cancel = CancellationToken::new();
        let o = CallOpts {
            cancel: Some(cancel.clone()),
        };
        let mut chunks = client
            .generate_content_stream(&plain(json!({})), &o)
            .await
            .unwrap();
        let (mut texts, mut failed) = (Vec::new(), None);
        while let Some(chunk) = chunks.next().await {
            assert!(failed.is_none(), "a piece after the error: {line}");
            match chunk {
                Ok(chunk) => {
                    if chunk.text == case["after"] {
                        cancel.cancel();
                    }
                    texts.push(chunk.text);
                }
                Err(e) => failed = Some(e),
            }
        }
        assert_eq!(json!(texts), case["texts"], "{line}");
        let failed = failed.unwrap_or_else(|| panic!("no error: {line}"));
        assert_eq!(failed.name, case["err"]["name"], "{line}");
        assert_eq!(failed.message, case["err"]["message"], "{line}");
        n += 1;
    }
    assert_eq!(n, 5);
}

#[test]
fn the_token_is_asked_for_as_google_auth_library_asks() {
    let recorded = &cases("token")[0];
    assert_eq!(recorded["url"], TOKEN_URL);
    let theirs: Value = serde_json::from_str(recorded["claims"].as_str().unwrap()).unwrap();
    let now = theirs["iat"].as_u64().unwrap();
    let signed = assertion("sa@p1.test", &key().0, now).unwrap();
    let parts: Vec<&str> = signed.split('.').collect();
    let text = |part: &str| String::from_utf8(js_compat::base64::decode_lenient(part)).unwrap();
    assert_eq!(text(parts[0]), recorded["header"].as_str().unwrap());
    assert_eq!(text(parts[1]), recorded["claims"].as_str().unwrap());
    UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &key().1)
        .verify(
            format!("{}.{}", parts[0], parts[1]).as_bytes(),
            &js_compat::base64::decode_lenient(parts[2]),
        )
        .unwrap();
}

#[tokio::test]
async fn a_refused_token_reads_as_in_the_sdk() {
    for case in cases("token error") {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let status = case["status"].as_u64().unwrap();
        let body = case["body"].as_str().unwrap().to_owned();
        std::thread::spawn(move || {
            let (mut connection, _) = listener.accept().unwrap();
            let mut piece = [0; 8192];
            let _ = connection.read(&mut piece);
            let out = format!(
                "HTTP/1.1 {status} X\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = connection.write_all(out.as_bytes());
        });
        let client = client("global").at(&address).unwrap();
        let e = client
            .generate_content(&plain(json!({})), &CallOpts::default())
            .await
            .unwrap_err();
        assert_eq!(e.message, case["err"]["message"].as_str().unwrap());
        assert_eq!(e.status.map(u64::from), case["err"]["status"].as_u64());
        assert_eq!(e.name, "Error");
    }
}

#[test]
fn count_tokens_takes_more_on_vertex_only() {
    let req = plain(json!({ "systemInstruction": "s", "httpOptions": { "timeout": 1 } }));
    let vertex = body::count(true, &req).unwrap();
    assert_eq!(vertex["systemInstruction"]["parts"][0]["text"], "s");
    let e = body::count(false, &req).unwrap_err();
    assert!(
        e.message
            .starts_with("systemInstruction parameter is only supported")
    );
}

fn env(pairs: &[(&str, &str)]) -> AiEnv {
    let pairs = pairs
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()));
    AiEnv::new(Arc::new(Config::new(pairs)))
}

#[test]
fn which_client_and_what_the_diagnosis_says() {
    let account = json!({ "client_email": "sa@p1.test", "private_key": "k" }).to_string();
    let encoded = js_compat::base64::encode(account.as_bytes());
    let mut n = 0;
    for line in include_str!("../../tests/fixtures/gemini-diag.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let pairs: Vec<(&str, &str)> = case["env"]
            .as_object()
            .unwrap()
            .iter()
            // The fixture holds no text that looks like a key: `{ENCODED}` stands for the account as base64.
            .map(|(name, v)| match v.as_str().unwrap() {
                "{ENCODED}" => (name.as_str(), encoded.as_str()),
                text => (name.as_str(), text),
            })
            .collect();
        let cfg = env(&pairs);
        let diag = gemini_diag(&cfg);
        let ours = js_compat::json::stringify(&serde_json::to_value(&diag).unwrap()).unwrap();
        assert_eq!(
            ours,
            js_compat::json::stringify(&case["diag"]).unwrap(),
            "{line}"
        );
        let clients = GeminiClients::new(cfg.clone());
        assert_eq!(
            clients.get_gemini().is_some(),
            case["primary"] == true,
            "{line}"
        );
        assert_eq!(
            clients.get_gemini_vertex().is_some(),
            case["vertex"] == true,
            "{line}"
        );
        n += 1;
    }
    assert!(n > 30, "{n}");
    // Base64 credentials are read as JSON text is.
    let cfg = env(&[("GEMINI_PROJECT", "p"), ("GEMINI_CREDENTIALS", &encoded)]);
    assert!(gemini_vertex(&cfg).is_some());
    assert_eq!(gemini_diag(&cfg).cred_service_account, "sa@p1.test");
    assert_eq!(
        format!("{:?}", gemini_primary(&cfg).unwrap()),
        "GeminiHttp(vertex)"
    );
    let cfg = env(&[("GEMINI_API_KEY", " k ")]);
    assert_eq!(
        format!("{:?}", gemini_primary(&cfg).unwrap()),
        "GeminiHttp(key)"
    );
    assert!(gemini_vertex(&cfg).is_none());
}

#[test]
fn an_empty_config_is_no_generation_config() {
    let body = body::generate(&plain(Value::Object(Map::new()))).unwrap();
    assert!(body.get("generationConfig").is_none());
}
