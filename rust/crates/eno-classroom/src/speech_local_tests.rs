#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;
use crate::soniox::tests::{REFUSALS, Server, TEXT, check_warnings, config, lines, replay, style};

const ADDRESSES: &str = include_str!("../tests/fixtures/speech-address.jsonl");
const SERVER: &str = include_str!("../tests/fixtures/speech-own-server.jsonl");

fn check_addresses(cases: &str) -> usize {
    let _turn = REFUSALS.lock().unwrap_or_else(PoisonError::into_inner);
    let cases = lines(cases);
    for case in &cases {
        let [url, key] = [0, 1].map(|n| case["local"][n].as_str().unwrap());
        let env = [("CLASSROOM_SPEECH_URL", url), ("CLASSROOM_SPEECH_KEY", key)];
        let is = local_speech_config(&config(&env));
        let is = is.map(|cfg| json!({ "url": cfg.url, "key": cfg.key }));
        assert_eq!(is.unwrap_or_default(), case["is"], "{url:?}");
        if let Some(why) = case.get("why") {
            let (is, host) = internal_origin(js_compat::text::trim(url)).unwrap_err();
            let host = utf16_truncate(&host, 80);
            assert_eq!((&json!(is), &json!(host)), (why, &case["host"]), "{url:?}");
        }
    }
    cases.len()
}

fn check_spoken(cases: &str) -> usize {
    let mut read = 0;
    for case in lines(cases) {
        let Some(pieces) = case["spoken"].as_array() else {
            continue;
        };
        let pieces = pieces.iter().map(|piece| {
            let times = usize::try_from(piece[1].as_u64().unwrap()).unwrap();
            piece[0].as_str().unwrap().repeat(times)
        });
        let text: String = pieces.collect();
        let is = spoken_part(&text);
        assert_eq!(case["units"], utf16_len(&is), "{text:?}");
        let tail = js_compat::text::utf16_slice(&is, -10, None);
        assert_eq!(case["tail"], tail.as_str(), "{text:?}");
        // What is said is the beginning of the line.
        assert!(text.starts_with(&is));
        read += 1;
    }
    read
}

#[test]
fn the_address_is_judged_as_in_typescript() {
    assert_eq!(check_addresses(ADDRESSES), 319);
}

#[test]
fn a_refused_address_is_one_line_in_the_log_as_in_typescript() {
    let _turn = REFUSALS.lock().unwrap_or_else(PoisonError::into_inner);
    REFUSED_URL
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    let key = "s".repeat(24);
    let ran = check_warnings("address", |url| {
        let env = [
            ("CLASSROOM_SPEECH_URL", url),
            ("CLASSROOM_SPEECH_KEY", key.as_str()),
        ];
        let _ = local_speech_config(&config(&env));
    });
    assert_eq!(ran, 10);
}

#[test]
fn a_long_line_is_cut_as_in_typescript() {
    assert_eq!(check_spoken(TEXT), 191);
}

/// `SPEECH_FULL=<folder with the unpacked recordings of oracle/full>`
#[test]
#[ignore = "needs the full recordings"]
fn the_full_recordings() {
    let read = |name: &str| {
        let folder = std::env::var("SPEECH_FULL").unwrap();
        std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap()
    };
    assert_eq!(check_spoken(&read("speech-text")), 20_041);
    assert_eq!(check_addresses(&read("speech-address")), 1_809);
}

fn options(of: &Value) -> SynthOpts {
    SynthOpts {
        busy_retry: of["busyRetry"].as_bool(),
        guide: of["guide"] == true,
    }
}

async fn ask(case: Value, url: String) -> Option<Value> {
    let key = "s".repeat(24);
    let cfg = LocalSpeechConfig { url, key };
    let args = &case["args"];
    let (text, voice) = (args["text"].as_str()?, args["voice"].as_str()?);
    let (style, opts) = (style(&args["style"]), options(&args["opts"]));
    let letters = |bytes: &[u8]| bytes.iter().map(|&b| char::from(b)).collect::<String>();
    let refused = |error: SpeechError| {
        assert_eq!(error.stage, Stage::Tts);
        Some(json!({ "err": error.status }))
    };
    if case["fn"] == "whole" {
        return match whole(&cfg, text, voice, &style, opts).await {
            Ok(bytes) => Some(json!({ "ok": letters(&bytes) })),
            Err(error) => refused(error),
        };
    }
    let ms = |name: &str| args[name].as_u64().map(Duration::from_millis);
    let cancel = CancellationToken::new();
    match ms("cancel") {
        Some(Duration::ZERO) => cancel.cancel(),
        Some(after) => {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                sleep(after).await;
                cancel.cancel();
            });
        }
        None => {}
    }
    let line = streamed(&cfg, text, voice, &style, Some(cancel), opts).await;
    let mut line = match line {
        Ok(line) => line,
        Err(error) => return refused(error),
    };
    sleep(ms("pull").unwrap_or_default()).await;
    let mut out = json!({ "rate": line.rate, "pause": line.pause_ms });
    if line.rate.fract() == 0.0 {
        out["rate"] = json!(line.rate as i64);
    }
    let (mut got, mut pieces) = (Vec::new(), 0);
    while let Some(piece) = line.chunks.next().await {
        match piece {
            Ok(piece) => {
                assert!(!piece.is_empty() && piece.len().is_multiple_of(2));
                got.extend_from_slice(&piece);
                pieces += 1;
                if args["take"] == pieces {
                    break;
                }
                sleep(ms("slow").unwrap_or_default()).await;
            }
            Err(error) => out["then"] = json!(error.status),
        }
    }
    out["ok"] = json!(letters(&got));
    Some(out)
}

/// Takes as long as the longest rule, the ten seconds to the first sound.
#[tokio::test]
async fn the_speech_server_is_asked_as_in_typescript() {
    // JSON has no Infinity: the recording says null.
    let (infinite, others): (Vec<&str>, Vec<&str>) =
        SERVER.lines().partition(|l| l.contains("Infinity"));
    assert_eq!(infinite.len(), 1);
    assert_eq!(replay(&others.join("\n"), ask).await, 76);
}

#[tokio::test]
async fn a_line_nobody_pulls_lets_go_when_it_is_stopped() {
    let head = "HTTP/1.1 200 X\r\ncontent-type: audio/l16\r\nx-sample-rate: Infinity\r\nContent-Length: 99\r\n\r\nab";
    let server = Server::start(&json!([[[0, head], [0, "hold"]]])).await;
    let (url, key) = (server.url.clone(), "s".repeat(24));
    let cfg = LocalSpeechConfig { url, key };
    let style = style(&json!({ "pace": "quick", "loud": false, "gapMs": 1, "pauseMs": 2 }));
    let cancel = CancellationToken::new();
    let line = streamed(
        &cfg,
        "Hi.",
        "Harper",
        &style,
        Some(cancel.clone()),
        SynthOpts::default(),
    );
    let line = line.await.unwrap();
    assert!(line.rate.is_infinite());
    cancel.cancel();
    assert!(server.let_go(1).await);
    drop(line);
}

#[test]
fn nothing_secret_is_printed() {
    let (url, key) = ("http://10.0.0.1".to_owned(), "secret".to_owned());
    assert!(!format!("{:?}", LocalSpeechConfig { url, key }).contains("secret"));
    assert_eq!(failed(503).to_string(), "speech_tts_503");
}
