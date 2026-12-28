//! Against `tests/fixtures/shared-lib_i18n-1-gemini.json`: `geminiTranslate` of the TypeScript run with a double for the client.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use eno_base::gemini_model::CLAUDE_MODEL;
use eno_base::i18n_langs::LANGS;
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;

use super::*;
use crate::claude_first::{AiEnv, Candidate, GeminiApi, GeminiError, GenResponse, claude_first};

const RECORDED: &str = include_str!("../../tests/fixtures/shared-lib_i18n-1-gemini.json");

/// The text of a request says what the double does with it.
#[derive(Default)]
struct Double(Mutex<Vec<GenRequest>>);

impl GeminiApi for Double {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move {
            self.0.lock().unwrap().push(req.clone());
            // As in the network: no answer before every other worker has asked too.
            tokio::task::yield_now().await;
            let texts: Vec<String> = serde_json::from_str(req.contents.as_str().unwrap()).unwrap();
            let text = texts[0].as_str();
            let kind = text.split(':').next().unwrap();
            if let Some(status) = kind.strip_prefix('e').filter(|_| kind != "empty") {
                return Err(GeminiError {
                    name: "Error".into(),
                    status: status.parse().ok(),
                    message: "x".into(),
                });
            }
            let answer = match kind {
                "two" => r#"["a","b"]"#.to_owned(),
                "nonjson" => "sorry".to_owned(),
                "number" => "[2]".to_owned(),
                "blank" => r#"[" \ufeff "]"#.to_owned(),
                "empty" => String::new(),
                "object" => r#"{"0":"a"}"#.to_owned(),
                "none" => "[]".to_owned(),
                "lone" => r#"["\ud800"]"#.to_owned(),
                "max" => r#"["ok"]"#.to_owned(),
                "safety" => r#"["safe"]"#.to_owned(),
                _ => js_json::stringify(&[format!(" T({text}) ")]).unwrap(),
            };
            let finish = match kind {
                "max" => "MAX_TOKENS",
                "safety" => "SAFETY",
                _ => "STOP",
            };
            Ok(GenResponse {
                text: answer,
                candidates: vec![Candidate {
                    finish_reason: Some(finish.into()),
                    ..Candidate::default()
                }],
                ..GenResponse::default()
            })
        })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        Box::pin(async { panic!("not a stream") })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async { panic!("nothing is counted") })
    }
}

fn client() -> (Ai, Arc<Double>) {
    let double = Arc::new(Double::default());
    let ai = claude_first(&AiEnv::default(), Some(double.clone()), CLAUDE_MODEL).unwrap();
    (ai, double)
}

fn recorded() -> Value {
    // One recorded answer is half a surrogate pair, which the tolerant reader makes U+FFFD (decision 21).
    js_json::parse(RECORDED).unwrap()
}

#[tokio::test]
async fn calls_and_the_bench_as_typescript() {
    for scenario in recorded()["scenarios"].as_array().unwrap() {
        let (ai, double) = client();
        let bench = GeminiBench::default();
        // The recording moves the clock; here what is left of the bench is counted, and its end set anew before each step, with a minute to
        // spare while any is left: the test may take its time.
        let mut left = 0;
        for (n, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let at = format!("{} step {n}", scenario["name"]);
            let later = step["later"].as_i64().unwrap();
            {
                let mut state = bench.0.lock().unwrap();
                if state.1 > 0 {
                    left -= later;
                    state.1 = now_ms() + if left > 0 { left + 60_000 } else { 0 };
                }
            }
            let texts: Vec<String> = serde_json::from_value(step["texts"].clone()).unwrap();
            double.0.lock().unwrap().clear();
            let before = (bench.0.lock().unwrap().1, now_ms());
            let out =
                gemini_translate(Some(&ai), &bench, &texts, Lang::Vi, Duration::from_secs(4)).await;
            let until = bench.0.lock().unwrap().1;
            if until != before.0 && until > 0 {
                assert!((before.1..=now_ms()).contains(&(until - GEMINI_BENCH_MS)));
                left = GEMINI_BENCH_MS;
            }
            assert_eq!(json!(out), step["out"], "{at}");
            // Also how many were asked: none when benched, every worker's first even when one fails.
            let asked = double.0.lock().unwrap().len() as u64;
            assert_eq!(asked, step["asked"].as_u64().unwrap(), "{at}");
            assert_eq!(
                gemini_translate_configured(Some(&ai), &bench, now_ms()),
                step["configured"].as_bool().unwrap(),
                "{at}"
            );
        }
    }
}

#[tokio::test]
async fn the_request_is_the_typescript_one() {
    let (ai, double) = client();
    let texts = vec![
        "ok:a 🏠 \"q\"\n\u{2028}".to_owned(),
        "ok:b".to_owned(),
        format!("ok:{}", "ă".repeat(20_000)),
    ];
    let cases = recorded()["request"].as_array().unwrap().clone();
    for (target, cases) in [Lang::En, Lang::Ko].into_iter().zip(cases.chunks(3)) {
        double.0.lock().unwrap().clear();
        let bench = GeminiBench::default();
        let out = gemini_translate(Some(&ai), &bench, &texts, target, Duration::from_secs(4)).await;
        assert_eq!(out.unwrap().len(), 3);
        let sent = double.0.lock().unwrap().clone();
        for (request, want) in sent.iter().zip(cases) {
            let contents = request.contents.as_str().unwrap();
            assert_eq!(request.model, want["model"].as_str().unwrap());
            assert_eq!(
                text::utf16_len(contents) as u64,
                want["length"].as_u64().unwrap()
            );
            assert!(contents.starts_with(want["contents"].as_str().unwrap()));
            let mut config = request.config.clone();
            let ms = config["httpOptions"]["timeout"].as_u64().unwrap();
            assert!(ms > 3_000 && ms <= 4_000, "{ms}");
            config["httpOptions"]["timeout"] = 4000.into();
            assert_eq!(
                js_json::stringify(&config).unwrap(),
                want["config"].as_str().unwrap()
            );
        }
    }
}

#[tokio::test]
async fn without_a_client_or_time_nothing_is_asked() {
    let bench = GeminiBench::default();
    let texts = vec!["ok:a".to_owned()];
    let four = Duration::from_secs(4);
    assert_eq!(
        gemini_translate(None, &bench, &[], Lang::En, four).await,
        Some(Vec::new())
    );
    assert_eq!(
        gemini_translate(None, &bench, &texts, Lang::En, four).await,
        None
    );
    assert!(!gemini_translate_configured(None, &bench, now_ms()));
    let (ai, double) = client();
    let short = Duration::from_millis(249);
    assert_eq!(
        gemini_translate(Some(&ai), &bench, &texts, Lang::En, short).await,
        None
    );
    assert!(double.0.lock().unwrap().is_empty());
    assert_eq!(bench.0.lock().unwrap().0, 0);
}

#[test]
fn every_language_has_its_instruction() {
    for l in LANGS {
        let instruction = translation_instruction(l);
        assert_eq!(instruction.lines().count(), 10, "{}", l.as_str());
    }
}
