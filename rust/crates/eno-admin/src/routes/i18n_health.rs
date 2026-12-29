//! `src/app/api/admin/i18n-health/route.ts`; unit `area:admin-i18n-health#1`, note `area-admin-i18n-health-1.md`.
//!
//! How much of the interface's dictionary each language has, and with `?probe=1` one live translation.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, LazyLock, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ai::{
    claude_first::AiEnv,
    gemini::GeminiClients,
    translate::{BatchOpts, Translator},
};
use eno_base::{
    i18n_langs::{LANGS, Language},
    log::{ErrorInfo, log_error},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ClientIp, Json, error_text, only_get};
use eno_session::admin::{AdminSession, Caller, refused_as_no_admin};
use indexmap::IndexMap;
use js_compat::{number, text::utf16_truncate, url::parse_query};
use serde::Serialize;
use serde_json::{Map, Value};
use sha1::{Digest, Sha1};

const PATH: &str = "/api/admin/i18n-health";
/// Not TypeScript's, which waits for as long as it takes: nginx gives a read of ours 15 s and then asks Next, which would pay for a second probe.
const PROBE_WAIT: Duration = Duration::from_secs(10);
/// The language of the live probe. `admin_forget_probe` names it too.
const PROBE_TARGET: &str = "ru";

/// The SHA-1 of every string of `src/generated/ui-strings.ts`, exported, in its order. `None` only if the file is broken.
static HASHES: LazyLock<Option<Vec<String>>> = LazyLock::new(|| {
    let strings: Vec<String> =
        serde_json::from_str(include_str!("../../../../contract/ui-strings.json")).ok()?;
    Some(strings.iter().map(|s| sha1(s)).collect())
});

#[derive(Serialize)]
struct Coverage {
    have: i64,
    total: usize,
    pct: f64,
}

#[derive(Serialize)]
struct Probe {
    ok: bool,
    ms: i64,
    result: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Health {
    strings: usize,
    provider_configured: bool,
    coverage: IndexMap<&'static str, Coverage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    probe: Option<Probe>,
}

fn sha1(s: &str) -> String {
    use std::fmt::Write as _;
    Sha1::digest(s.as_bytes())
        .iter()
        .fold(String::with_capacity(40), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// Percent to one decimal, rounded as `Math.round` does. No string at all is NaN, which JSON writes as `null`.
fn pct(have: i64, total: usize) -> f64 {
    number::round(have as f64 / total as f64 * 1000.0) / 10.0
}

/// `searchParams.get('probe') === '1'`: the first of a repeated name counts.
fn asks_for_probe(query: &str) -> bool {
    parse_query(query)
        .iter()
        .find(|(name, _)| name == "probe")
        .is_some_and(|(_, value)| value == "1")
}

/// Every language but English, the source, and Vietnamese, which is written by hand.
fn targets() -> impl Iterator<Item = &'static str> {
    LANGS
        .into_iter()
        .filter(|lang| !matches!(lang, Language::En | Language::Vi))
        .map(Language::as_str)
}

/// One count for each language, one after the other.
async fn coverage(db: &Db, hashes: &[String]) -> Result<IndexMap<&'static str, Coverage>, DbError> {
    let mut coverage = IndexMap::new();
    let total = hashes.len();
    for lang in targets() {
        let have: i64 = sqlx::query_scalar(
            r#"SELECT COUNT(*) FROM "Translation" WHERE target = $1 AND hash = ANY($2)"#,
        )
        .bind(lang)
        .bind(hashes)
        .fetch_one(db)
        .await?;
        let pct = pct(have, total);
        coverage.insert(lang, Coverage { have, total, pct });
    }
    Ok(coverage)
}

/// Takes the row of the sentence out, for this session of an admin.
async fn forget(db: &Db, admin: AdminSession, sentinel: &str) -> Result<(), DbError> {
    sqlx::query("SELECT public.admin_forget_probe($1, $2, $3)")
        .bind(admin.id)
        .bind(admin.session)
        .bind(sha1(sentinel))
        .execute(db.one_write())
        .await?;
    Ok(())
}

/// Translates a sentence that no cache can hold, then takes its row out again.
async fn probe(db: Db, translator: Translator, admin: AdminSession) -> Result<Probe, DbError> {
    let sentinel = format!(
        "The translation provider health probe {}",
        DbTime::now().millis()
    );
    // Asked before it is paid for: whom the database takes for no admin gets no translation.
    forget(&db, admin, &sentinel).await?;
    let t0 = DbTime::now().millis();
    let opts = BatchOpts {
        source: Some("health"),
        ..BatchOpts::default()
    };
    let out = translator
        .translate_batch(std::slice::from_ref(&sentinel), PROBE_TARGET, opts, None)
        .await?;
    // One text in, one out.
    let out = out.into_iter().next().unwrap_or_else(|| sentinel.clone());
    let deleted = forget(&db, admin, &sentinel).await;
    if let Err(error) = deleted {
        log_failure(&error, [("op", "i18nHealth.clearSentinel")]);
    }
    Ok(Probe {
        ok: out != sentinel,
        ms: DbTime::now().millis() - t0,
        result: utf16_truncate(&out, 80),
    })
}

fn log_failure<const N: usize>(error: &dyn std::fmt::Display, context: [(&str, &str); N]) {
    let context: Map<String, Value> = context
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.into()))
        .collect();
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(error, context);
}

/// What `route()` answers for an error nobody caught.
fn unhandled(error: &dyn std::fmt::Display, method: &Method) -> Response {
    log_failure(
        error,
        [
            ("op", "route.unhandled"),
            ("path", PATH),
            ("method", method.as_str()),
        ],
    );
    error_text(StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
}

/// The probe goes on without us, and takes its row out.
async fn in_time(
    limit: Duration,
    probe: impl Future<Output = Result<Probe, DbError>>,
) -> Result<Probe, DbError> {
    let late = |_| {
        Ok(Probe {
            ok: false,
            ms: i64::try_from(limit.as_millis()).unwrap_or(i64::MAX),
            result: "no answer in this time".to_owned(),
        })
    };
    tokio::time::timeout(limit, probe)
        .await
        .unwrap_or_else(late)
}

async fn health(
    cx: &Cx,
    admin: AdminSession,
    translator: impl FnOnce() -> Translator,
    hashes: &[String],
    query: &str,
) -> Result<Health, DbError> {
    let coverage = coverage(&cx.db, hashes).await?;
    let probe = if asks_for_probe(query) {
        // A visitor who leaves now must not leave the sentinel's row behind.
        let work = probe(cx.db.clone(), translator(), admin);
        Some(in_time(PROBE_WAIT, cx.db.run_to_end(work)).await?)
    } else {
        None
    };
    Ok(Health {
        strings: hashes.len(),
        // Azure alone, whatever else could translate.
        provider_configured: cx.config.get("AZURE_TRANSLATOR_KEY").is_some(),
        coverage,
        probe,
    })
}

/// The part behind the gate.
async fn answer(
    cx: &Cx,
    admin: AdminSession,
    translator: impl FnOnce() -> Translator,
    hashes: Option<&[String]>,
    method: &Method,
    query: &str,
) -> Response {
    let Some(hashes) = hashes else {
        return unhandled(&"ui-strings.json cannot be read", method);
    };
    match health(cx, admin, translator, hashes, query).await {
        Ok(health) => Json(health).into_response(),
        Err(error) if refused_as_no_admin(&error) => {
            tracing::error!(op = "admin.i18n-health", "the database knows no such admin");
            error_text(StatusCode::FORBIDDEN, "Forbidden")
        }
        Err(error) => unhandled(&error, method),
    }
}

/// The Gemini backup is Vertex or nothing, as `geminiTranslate` asks it.
fn new_translator(cx: &Cx) -> Translator {
    let clients = GeminiClients::new(AiEnv::new(cx.config.clone()));
    let ai = clients.get_gemini_vertex().cloned();
    Translator::new(cx.clone(), ai, Arc::default())
}

/// What the route keeps for the life of the process. One translator: it remembers which provider is benched.
#[derive(Default)]
struct Shared {
    translator: OnceLock<Translator>,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

async fn get_i18n_health(cx: Cx, shared: Arc<Shared>, request: Request) -> Response {
    let Ok(Some(http)) = shared.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        // These settings give no client of the auth server: TypeScript throws inside `route()`, which catches it.
        return unhandled(&"no sign-in with these settings", request.method());
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    // Cookies only: a token in a header opens nothing.
    let mut response = if let Some(admin) = caller.admin_session().await {
        let translator = || {
            shared
                .translator
                .get_or_init(|| new_translator(&cx))
                .clone()
        };
        let query = request.uri().query().unwrap_or("");
        let method = request.method();
        answer(&cx, admin, translator, HASHES.as_deref(), method, query).await
    } else {
        error_text(StatusCode::FORBIDDEN, "Forbidden")
    };
    // A renewed or ended session reaches the browser whatever is answered.
    for cookie in caller.take_set_cookies() {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

pub fn routes() -> Router<Cx> {
    let shared = Arc::new(Shared::default());
    let get =
        move |State(cx): State<Cx>, request: Request| get_i18n_health(cx, shared.clone(), request);
    Router::new().route(PATH, only_get(get))
}

#[cfg(test)]
mod tests;
