#![allow(clippy::unwrap_used)]

use tokio::time::Instant;

use super::*;
use crate::soniox::tests::{Server, TEXT, bytes, lines, refused, replay, soniox_at};

const REST: &str = include_str!("../tests/fixtures/speech-soniox-rest.jsonl");

fn told(voice: SonioxVoice) -> Value {
    json!({
        "id": voice.id, "name": voice.name, "createdAt": voice.created_at_ms as i64, "status": voice.status, "errorType": voice.error_type
    })
}

#[test]
fn an_answer_is_a_voice_or_none_as_in_typescript() {
    let mut read = 0;
    for case in lines(TEXT) {
        if let Some(raw) = case.get("voice") {
            let is = voice_of(raw, "tts-rt-v2").map_or(Value::Null, told);
            assert_eq!(is, case["is"], "{raw}");
            read += 1;
        }
    }
    assert_eq!(read, 41);
    assert_eq!(voice_name("abc"), "eno-cv-abc");
}

#[tokio::test]
async fn voices_are_asked_for_as_in_typescript() {
    let ran = replay(REST, async |case, url| {
        let (http, cfg) = soniox_at(&url, "");
        let arg = case["args"][0].as_str().unwrap_or_default();
        let nothing = |()| Value::Null;
        let out = match case["fn"].as_str().unwrap() {
            "create" => create(&http, &cfg, arg, bytes(&case["args"][1]))
                .await
                .map(told),
            "get" => get(&http, &cfg, arg)
                .await
                .map(|voice| voice.map_or(Value::Null, told)),
            "list" => list(&http, &cfg, arg)
                .await
                .map(|voices| voices.into_iter().map(told).collect()),
            "recompute" => recompute(&http, &cfg, arg).await.map(nothing),
            "delete" => delete(&http, &cfg, arg).await.map(nothing),
            _ => return None,
        };
        Some(out.map_or_else(refused, |ok| json!({ "ok": ok })))
    });
    assert_eq!(ran.await, 62);
}

/// The clock stops once the server has the question and then jumps to the next limit, so two minutes take no time.
#[tokio::test]
async fn each_call_waits_as_long_as_in_typescript() {
    let limits = lines(include_str!("../tests/fixtures/speech-limits.jsonl"));
    assert_eq!(limits.len(), 5);
    for case in limits {
        let server = Server::start(&json!([[[0, "hold"]]])).await;
        let (http, cfg) = soniox_at(&server.url, "");
        let of = case["fn"].as_str().unwrap().to_owned();
        let call = tokio::spawn(async move {
            match of.as_str() {
                "create" => create(&http, &cfg, "n", vec![1]).await.map(drop),
                "get" => get(&http, &cfg, "a").await.map(drop),
                "list" => list(&http, &cfg, VOICE_PREFIX).await.map(drop),
                "recompute" => recompute(&http, &cfg, "a").await,
                _ => delete(&http, &cfg, "a").await,
            }
        });
        while server.asks() == json!([]) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let began = Instant::now();
        tokio::time::pause();
        let error = call.await.unwrap().unwrap_err();
        let waited = began.elapsed().as_secs_f64();
        tokio::time::resume();
        assert_eq!(json!(waited.round() as u64), case["seconds"], "{case}");
        assert_eq!(json!(error.status), case["err"]);
        assert_eq!(json!(error.detail), case["detail"]);
    }
}
