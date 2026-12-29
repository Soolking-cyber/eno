//! `src/app/api/translate/route.ts`; unit `area:translate#1`, note `area-translate-1.md`.
//!
//! Public: no session is read. The texts are never logged. As in TypeScript, a body that cannot be read and a truthy element
//! that is no string answer 500, not 400, and a refused request still counts against the day's budget.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::Router;
use axum::extract::{Extension, Request};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use eno_base::i18n_langs::Language;
use eno_core::cx::Config;
use eno_db::{Db, DbError, Window};
use eno_guard::{
    ApiError, BodyFault, ClientIp, JSON_BODY_CAP, JSON_CONTENT_TYPE, code, error_text, exports,
    read_json_within,
};
use js_compat::json as js_json;
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use crate::claude_first::AiEnv;
use crate::gemini::GeminiClients;
use crate::i18n_gemini_translate::GeminiBench;
use crate::i18n_mt_saved::SAVED_TEXTS_PER_CALL;
use crate::translate::{BatchOpts, Stats, Translator};

/// The body is capped before it is parsed, and before any limiter. Up to 1,500 strings with no limit for each.
const MAX_BODY_BYTES: usize = 1024 * 1024;
/// Bodies above [`JSON_BODY_CAP`] that are in memory at once: read and parsed, one takes twenty times its bytes. The pages of the site send
/// smaller ones, which never wait.
const LARGE_AT_ONCE: usize = 4;
const LARGE_WAIT: Duration = Duration::from_secs(3);
/// Billable UTF-16 units a day through this public address, all callers together.
const DAILY_CHAR_BUDGET: i64 = 1_000_000;
const BUDGET_KEPT: Duration = Duration::from_secs(2 * 24 * 60 * 60);
const MOST_TEXTS: usize = 1500;
const MOST_NEW_TEXTS: usize = 250;
const MOST_NEW_CHARS: usize = 30_000;

/// The translator, and with it the provider's bench, is made at the first request and kept for the life of the router.
/// It takes what it reads and no whole context, whose other parts have settings this service need not have yet.
pub fn routes(db: Db, config: Arc<Config>) -> Router {
    let kept: Arc<OnceLock<Translator>> = Arc::default();
    let large = Arc::new(Semaphore::new(LARGE_AT_ONCE));
    let post = move |Extension(ClientIp(ip)): Extension<ClientIp>, request: Request| {
        let translator = kept.get_or_init(|| translator(&db, &config)).clone();
        let db = db.clone();
        let large = large.clone();
        async move {
            match place(large, request.headers()).await {
                Ok(place) => answer(db, translator, ip, request, place).await,
                Err(refused) => refused,
            }
        }
    };
    Router::new().route("/api/translate", exports().post(post).done())
}

/// Chat and page text goes to Vertex or nowhere, never to the Developer API (`getGeminiVertex`).
fn translator(db: &Db, config: &Arc<Config>) -> Translator {
    let clients = GeminiClients::new(AiEnv::new(config.clone()));
    let ai = clients.get_gemini_vertex().cloned();
    Translator::of(db.clone(), config, ai, Arc::new(GeminiBench::default()))
}

fn bad(text: &str) -> Response {
    error_text(StatusCode::BAD_REQUEST, text)
}

fn failed() -> Response {
    error_text(StatusCode::INTERNAL_SERVER_ERROR, "Translation failed")
}

/// A place for a large body, before any of it is read: until then it waits at nginx. `None` for a small one. A body that does not say its
/// length counts as large; one that says too much is refused by the reader without being read.
async fn place(
    large: Arc<Semaphore>,
    headers: &HeaderMap,
) -> Result<Option<OwnedSemaphorePermit>, Response> {
    let length = headers.get(header::CONTENT_LENGTH);
    let length = length.and_then(|value| value.to_str().ok()?.parse::<usize>().ok());
    if length.is_some_and(|length| length <= JSON_BODY_CAP || length > MAX_BODY_BYTES) {
        return Ok(None);
    }
    match timeout(LARGE_WAIT, large.acquire_owned()).await {
        Ok(Ok(place)) => Ok(Some(place)),
        _ => {
            let status = StatusCode::TOO_MANY_REQUESTS;
            Err(ApiError::new(code!("rate_limited"), status).into_response())
        }
    }
}

async fn answer(
    db: Db,
    translator: Translator,
    ip: Arc<str>,
    request: Request,
    place: Option<OwnedSemaphorePermit>,
) -> Response {
    let body = match read_json_within(request, MAX_BODY_BYTES).await {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return ApiError::too_large().into_response(),
        Err(fault) => {
            tracing::error!(?fault, "[api/translate] the body could not be read");
            return failed();
        }
    };
    let mut body = match body {
        Value::Object(body) => body,
        _ => Default::default(),
    };
    let cached_only = body.get("cachedOnly") == Some(&Value::Bool(true));
    let target = body
        .get("target")
        .and_then(Value::as_str)
        .and_then(Language::from_code);
    let (Some(Value::Array(list)), Some(target)) = (body.remove("texts"), target) else {
        return bad("Expected { texts: string[], target: Lang }");
    };
    if list.len() > MOST_TEXTS {
        return bad("Too many texts in one request");
    }
    let target = target.as_str();

    // The rows already saved and nothing else: no provider, no budget.
    if cached_only {
        let texts: Option<Vec<String>> = (list.len() <= SAVED_TEXTS_PER_CALL)
            .then(|| list.iter().map(|t| t.as_str().map(str::to_owned)).collect())
            .flatten();
        let Some(texts) = texts else {
            return bad("Too many texts in one request");
        };
        return saved(&db, &translator, &ip, &texts, target).await;
    }

    // In a task of its own: an answer that was charged for still reaches the cache when the visitor leaves.
    let work = {
        let db = db.clone();
        async move {
            // The texts are there until the answer is.
            let _place = place;
            translate(&db, &translator, &ip, list, target).await
        }
    };
    match db.run_to_end(work).await {
        Ok(response) => response,
        Err(error) => {
            tracing::error!(%error, "[api/translate]");
            failed()
        }
    }
}

async fn saved(
    db: &Db,
    translator: &Translator,
    ip: &str,
    texts: &[String],
    target: &str,
) -> Response {
    let limit = db.rate_limit("translate-saved", ip, 120, Window::minutes(1));
    let found = if limit.await.success {
        translator.saved_translations(texts, target).await.ok()
    } else {
        None
    };
    let found = found.unwrap_or_else(|| vec![None; texts.len()]);
    sent(&json!({ "translations": found }))
}

/// The answer as `NextResponse.json` writes it. It can echo a number, which `eno_guard::Json` would print as Rust does.
fn sent(answer: &Value) -> Response {
    match js_json::stringify(answer) {
        Ok(body) => {
            let kind = HeaderValue::from_static(JSON_CONTENT_TYPE);
            ([(header::CONTENT_TYPE, kind)], body).into_response()
        }
        Err(error) => {
            tracing::error!(%error, "[api/translate] the answer could not be written");
            failed()
        }
    }
}

/// JavaScript's `!value`, for what JSON can hold besides a string.
fn falsy(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(_) | Value::Array(_) | Value::Object(_) => false,
    }
}

async fn translate(
    db: &Db,
    translator: &Translator,
    ip: &str,
    list: Vec<Value>,
    target: &str,
) -> Result<Response, DbError> {
    // A falsy element that is no string comes back as it is; a truthy one has no `trim` in TypeScript, which throws.
    let mut texts = Vec::with_capacity(list.len());
    for element in &list {
        match element {
            Value::String(text) => texts.push(text.clone()),
            other if falsy(other) => {}
            _ => {
                tracing::error!("[api/translate] a text is not a string");
                return Ok(failed());
            }
        }
    }

    let (count, chars) = translator.uncached_stats(&texts, target).await?;
    if count > MOST_NEW_TEXTS || chars > MOST_NEW_CHARS {
        return Ok(bad("Too many new texts in one request"));
    }
    // Only billable requests are limited: a request of cached texts never is.
    let mut allowed = true;
    if count > 0 {
        let limit = db.rate_limit_strict("translate", ip, 6, Window::minutes(1));
        allowed = limit.await.success && charge_char_budget(db, chars).await;
    }

    // Degrade, never refuse: the hits, the source for the misses, and `partial` so that the client keeps nothing.
    let mut stats = Stats::default();
    let opts = BatchOpts {
        cached_only: !allowed,
        source: allowed.then_some("api"),
        ..BatchOpts::default()
    };
    let out = translator
        .translate_batch(&texts, target, opts, Some(&mut stats))
        .await?;
    let mut out = out.into_iter().map(Value::String);
    let translations: Vec<Value> = list
        .into_iter()
        .map(|element| match element {
            Value::String(text) => out.next().unwrap_or(Value::String(text)),
            other => other,
        })
        .collect();
    let answer = if allowed && !stats.provider_failed {
        json!({ "translations": translations })
    } else {
        json!({ "translations": translations, "partial": true })
    };
    Ok(sent(&answer))
}

/// Charges `chars` against today's budget (the UTC date). True = go on. A failure refuses: no accounting, no paid calls.
async fn charge_char_budget(db: &Db, chars: usize) -> bool {
    let key = format!("translate:chars:{}", OffsetDateTime::now_utc().date());
    let chars = i64::try_from(chars).unwrap_or(i64::MAX);
    match db.kv().incr_by(&key, chars, Some(BUDGET_KEPT)).await {
        Ok(total) => total <= DAILY_CHAR_BUDGET,
        Err(_) => false,
    }
}

#[cfg(test)]
#[path = "translate_tests.rs"]
mod tests;
