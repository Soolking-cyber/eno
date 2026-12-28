#![allow(clippy::unwrap_used, clippy::panic)]
//! Recorded by `oracle/pure.ts`, which runs the TypeScript.

use eno_fetch::HangUp;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

fn cases(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| json::parse(line).unwrap())
}

/// `None` where the TypeScript throws a `TypeError`.
fn as_json(pron: Result<PronResult, AssessError>) -> Option<Value> {
    match pron {
        Ok(pron) => Some(json!(pron)),
        Err(error) => {
            assert_eq!(error, AssessError::Shape);
            None
        }
    }
}

#[test]
fn a_score_is_trimmed_as_in_typescript() {
    let mut seen = 0;
    for case in cases(include_str!(
        "../tests/fixtures/shared-lib_classroom-1-pron.jsonl"
    )) {
        let ours = as_json(trim_pron(case.get("n")));
        assert_eq!(ours.is_none(), case["threw"] == "TypeError", "{case}");
        if let Some(ours) = ours {
            // As text: a score is written without a fraction.
            assert_eq!(ours.to_string(), case["pron"].to_string(), "{case}");
        }
        seen += 1;
    }
    assert!(seen > 120, "{seen}");
}

#[test]
fn the_settings_are_read_as_in_typescript() {
    let mut seen = 0;
    for case in cases(include_str!(
        "../tests/fixtures/shared-lib_classroom-1-azure-config.jsonl"
    )) {
        let env = |name: &str| {
            let at = usize::from(name == "AZURE_SPEECH_REGION");
            case[at].as_str().map(str::to_owned)
        };
        let ours = speech_config(&env);
        assert!(!format!("{ours:?}").contains("abc"));
        let ours = ours.map(|c| json!({ "key": c.key, "region": c.region }));
        assert_eq!(json!(ours), case[2], "{case}");
        seen += 1;
    }
    assert_eq!(seen, 72);
}

/// Answers one call, and hands back what was asked.
async fn azure(status: u64, body: String) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let asked = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut asked = Vec::new();
        // The body of every case is six bytes.
        while !asked.windows(4).rev().any(|four| four == b"\r\n\r\n")
            || !asked.ends_with(b"RIFF\0\xff")
        {
            assert_ne!(stream.read_buf(&mut asked).await.unwrap(), 0);
        }
        let head = format!(
            "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(body.as_bytes()).await;
        asked
    });
    (server, asked)
}

fn eastus() -> SpeechConfig {
    SpeechConfig {
        key: "a-key".to_owned(),
        region: "eastus2".to_owned(),
    }
}

#[tokio::test]
async fn azure_is_asked_and_understood_as_in_typescript() {
    let mut seen = 0;
    for case in cases(include_str!(
        "../tests/fixtures/shared-lib_classroom-1-assess.jsonl"
    )) {
        let body = case["body"].as_str().unwrap().to_owned();
        let (server, asked) = azure(case["status"].as_u64().unwrap(), body).await;
        let http = Fetch::inside(HangUp::Fails, &[&server]).unwrap();
        let wav = Bytes::from_static(b"RIFF\0\xff");
        let reference = case["reference"].as_str().unwrap();
        let miscue = case["miscue"] == true;
        let got = assess_at(&server, &http, &eastus(), wav, reference, miscue).await;

        let asked = asked.await.unwrap();
        let head = asked.strip_suffix(b"\r\n\r\nRIFF\0\xff").unwrap();
        let head = std::str::from_utf8(head).unwrap();
        let (line, headers) = head.split_once("\r\n").unwrap();
        let theirs = &case["asked"];
        let path = theirs["url"].as_str().unwrap();
        let path = path.strip_prefix("https://eastus2.stt.speech.microsoft.com");
        assert_eq!(line, format!("POST {} HTTP/1.1", path.unwrap()));
        for (name, value) in theirs["headers"].as_object().unwrap() {
            let ours = headers.lines().find_map(|line| {
                let (is, value) = line.split_once(": ")?;
                is.eq_ignore_ascii_case(name).then_some(value)
            });
            if name == "pronunciation-assessment" {
                // Recorded as its hash: the text itself looks like a token.
                let hash = Sha256::digest(ours.unwrap().as_bytes());
                let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
                assert_eq!(hash, value.as_str().unwrap(), "{case}");
            } else {
                assert_eq!(ours, value.as_str(), "{name}");
            }
        }

        match got {
            Ok(pron) => assert_eq!(json!(pron).to_string(), case["pron"].to_string(), "{case}"),
            Err(error) => {
                assert_eq!(json!(error.status()), case["status_"], "{case}");
                if error == AssessError::Shape {
                    assert_eq!(case["error"], "TypeError", "{case}");
                } else {
                    assert_eq!(case["error"], error.to_string(), "{case}");
                }
            }
        }
        seen += 1;
    }
    assert!(seen > 50, "{seen}");
}

#[tokio::test]
async fn no_answer_has_no_status_and_the_real_address_is_azures() {
    let gone = "http://127.0.0.1:9";
    let http = Fetch::inside(HangUp::Fails, &[gone]).unwrap();
    let wav = Bytes::from_static(b"RIFF");
    let got = assess_at(gone, &http, &eastus(), wav.clone(), "Hi", true).await;
    let got = got.unwrap_err();
    assert!(matches!(got, AssessError::NoAnswer(_)), "{got}");
    assert_eq!(got.status(), None);
    // This client may ask only the address above, so nothing is sent.
    let got = assess(&http, &eastus(), wav, "Hi", true).await;
    assert_eq!(got, Err(AssessError::NoAnswer(Failure::Refused)));
}

/// The head was there, so it is Azure's fault and has a status.
#[tokio::test]
async fn a_body_that_breaks_off_is_a_502() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = stream.read(&mut [0; 4096]).await;
        let half = b"HTTP/1.1 200 X\r\ncontent-length: 9\r\n\r\n{";
        let _ = stream.write_all(half).await;
        let _ = stream.shutdown().await;
    });
    let http = Fetch::inside(HangUp::Fails, &[&server]).unwrap();
    let wav = Bytes::from_static(b"R");
    let got = assess_at(&server, &http, &eastus(), wav, "", false).await;
    assert_eq!(got, Err(refused(502)));
}
