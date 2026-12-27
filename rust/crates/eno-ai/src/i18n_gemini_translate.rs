//! `src/lib/i18n/gemini-translate.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//! Gemini translates when Azure cannot. The texts are never logged.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eno_base::gemini_model::GEMINI_MODEL;
use eno_base::i18n_langs::Lang;
use js_compat::{json as js_json, text};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::claude_first::{Ai, AiError, CallOpts, GenRequest};

/// Errors of this many calls in a row bench Gemini.
const GEMINI_FAILS_TO_BENCH: u32 = 3;
/// One string per request; this many at once, inside one deadline for the call.
const PARALLEL: usize = 20;
const GEMINI_BENCH_MS: i64 = 10 * 60 * 1000;
const LEAST_TIME_FOR_A_REQUEST: Duration = Duration::from_millis(250);

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    gemini_instructions: HashMap<String, String>,
}

/// The file is compiled in and a test reads it, so no instruction is ever empty.
static INSTRUCTIONS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str::<File>(include_str!("../../../contract/i18n.json"))
        .unwrap_or_else(|error| {
            tracing::error!(%error, "i18n.json");
            File::default()
        })
        .gemini_instructions
});

#[must_use]
pub fn translation_instruction(t: Lang) -> String {
    INSTRUCTIONS.get(t.as_str()).cloned().unwrap_or_default()
}

/// Errors in a row, and the millisecond until which Gemini is not asked. One for the process.
#[derive(Debug, Default)]
pub struct GeminiBench(pub Mutex<(u32, i64)>);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// Whether Gemini can be asked at all: a client, and not benched.
#[must_use]
pub fn gemini_translate_configured(ai: Option<&Ai>, bench: &GeminiBench, now_ms: i64) -> bool {
    let until = bench.0.lock().unwrap_or_else(PoisonError::into_inner).1;
    now_ms >= until && ai.is_some()
}

/// What one request ended with.
enum Asked {
    Answer(String),
    /// An answer of the wrong shape: not an error of the service.
    Unusable,
    Error(AiError),
}

async fn ask_once(ai: &Ai, source: &str, target: Lang, left: Duration) -> Asked {
    let Ok(contents) = js_json::stringify(&[source]) else {
        return Asked::Unusable;
    };
    let budget = 32_768.min(2_048 + 2 * text::utf16_len(source));
    let ms = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
    let mut config = Map::new();
    config.insert(
        "systemInstruction".into(),
        translation_instruction(target).into(),
    );
    config.insert("responseMimeType".into(), "application/json".into());
    config.insert(
        "responseSchema".into(),
        json!({ "type": "ARRAY", "items": { "type": "STRING" } }),
    );
    config.insert("maxOutputTokens".into(), budget.into());
    config.insert("thinkingConfig".into(), json!({ "thinkingLevel": "LOW" }));
    config.insert(
        "httpOptions".into(),
        json!({ "timeout": ms, "retryOptions": { "attempts": 1 } }),
    );
    let request = GenRequest {
        model: GEMINI_MODEL.to_owned(),
        contents: Value::String(contents),
        config,
    };
    let response = match ai.generate_content(&request, &CallOpts::default()).await {
        Ok(response) => response,
        Err(error) => return Asked::Error(error),
    };
    let cut = response
        .candidates
        .first()
        .is_some_and(|c| c.finish_reason.as_deref() == Some("MAX_TOKENS"));
    if cut {
        return Asked::Unusable;
    }
    let Ok(Value::Array(mut parsed)) = js_json::parse(&response.text) else {
        return Asked::Unusable;
    };
    match (parsed.pop(), parsed.is_empty()) {
        (Some(Value::String(one)), true)
            if !text::trim(&one).is_empty() || text::trim(source).is_empty() =>
        {
            Asked::Answer(one)
        }
        _ => Asked::Unusable,
    }
}

fn status(error: &AiError) -> Option<u16> {
    match error {
        AiError::Claude(e) => e.status,
        AiError::Gemini(e) => e.status,
        _ => None,
    }
}

/// One string per input, in order, or `None` on any failure: the caller then asks the next provider.
pub async fn gemini_translate(
    ai: Option<&Ai>,
    bench: &GeminiBench,
    texts: &[String],
    target: Lang,
    timeout: Duration,
) -> Option<Vec<String>> {
    if texts.is_empty() {
        return Some(Vec::new());
    }
    let ai = ai.filter(|ai| gemini_translate_configured(Some(ai), bench, now_ms()))?;
    let deadline = Instant::now() + timeout;
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    // The last error of the call that counts: the status, or the error's name.
    let errored: Mutex<Option<String>> = Mutex::new(None);
    let out: Mutex<Vec<Option<String>>> = Mutex::new(vec![None; texts.len()]);
    let worker = || async {
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(source) = texts.get(i).filter(|_| !failed.load(Ordering::Relaxed)) else {
                return;
            };
            let left = deadline.saturating_duration_since(Instant::now());
            if left < LEAST_TIME_FOR_A_REQUEST {
                failed.store(true, Ordering::Relaxed);
                return;
            }
            let asked = ask_once(ai, source, target, left).await;
            if !matches!(asked, Asked::Error(_)) {
                bench.0.lock().unwrap_or_else(PoisonError::into_inner).0 = 0;
            }
            match asked {
                Asked::Answer(one) => {
                    let mut out = out.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(slot) = out.get_mut(i) {
                        *slot = Some(one);
                    }
                }
                Asked::Unusable => {
                    failed.store(true, Ordering::Relaxed);
                    return;
                }
                Asked::Error(error) => {
                    failed.store(true, Ordering::Relaxed);
                    // A rate limit is Vertex asking us to slow down, not a dead service.
                    let status = status(&error);
                    if status != Some(429) {
                        *errored.lock().unwrap_or_else(PoisonError::into_inner) =
                            Some(status.map_or_else(|| error.name().to_owned(), |s| s.to_string()));
                    }
                    return;
                }
            }
        }
    };
    futures_util::future::join_all((0..PARALLEL.min(texts.len())).map(|_| worker())).await;
    // One failure a call, however many of its requests failed.
    if let Some(errored) = errored.into_inner().unwrap_or_else(PoisonError::into_inner) {
        {
            let mut state = bench.0.lock().unwrap_or_else(PoisonError::into_inner);
            state.0 += 1;
            if state.0 >= GEMINI_FAILS_TO_BENCH {
                *state = (0, now_ms() + GEMINI_BENCH_MS);
            }
        }
        tracing::warn!(error = %errored, "[translate] gemini failed");
    }
    let out = out.into_inner().unwrap_or_else(PoisonError::into_inner);
    if failed.load(Ordering::Relaxed) {
        return None;
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests;
