//! `src/app/api/mt/todo/route.ts`; unit `area:mt#1`, note `area-mt-1.md`. Also what `routes::mt_rows` shares with it.
//!
//! Where it differs from TypeScript: a failure answers an empty 500 (there Next's own 500 page).

#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::sync::{Arc, LazyLock, OnceLock};

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use eno_base::edition::EditionConfig;
use eno_core::cx::Cx;
use eno_core::edition_scope::EditionScope;
use eno_guard::{Json, bare_500, only_get};
use serde::Serialize;

use crate::mt_job::{MtJob, mt_job_authorized, mt_job_token};

/// One [`MtJob`] for the process, made at the first request: it holds the snapshot of the live texts, which both routes read.
pub(super) type Kept = Arc<OnceLock<MtJob>>;

pub(super) static KEPT: LazyLock<Kept> = LazyLock::new(Kept::default);

pub(super) fn job(cx: &Cx, kept: &OnceLock<MtJob>) -> Result<MtJob, String> {
    if let Some(job) = kept.get() {
        return Ok(job.clone());
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
    let new = || {
        let scope = EditionScope::new(cx.db.clone(), &edition);
        MtJob::new(cx.db.clone(), cx.bridge.clone(), scope)
    };
    Ok(kept.get_or_init(new).clone())
}

/// A JSON answer that no cache keeps.
pub(super) fn answer(status: StatusCode, body: impl Serialize) -> Response {
    let no_store = [(header::CACHE_CONTROL, "private, no-store")];
    (status, no_store, Json(body)).into_response()
}

pub(super) fn error(status: StatusCode, code: &'static str) -> Response {
    answer(status, serde_json::json!({ "error": code }))
}

/// What both routes ask before anything else: the job switched on, and its token.
pub(super) fn refused(cx: &Cx, headers: &HeaderMap) -> Option<Response> {
    let Some(token) = mt_job_token(|name| cx.config.get(name).map(str::to_owned)) else {
        return Some(error(StatusCode::NOT_FOUND, "not_found"));
    };
    // Repeated headers joined, and each byte a letter, as a `Headers` object hands them on.
    let sent: Vec<String> = headers
        .get_all(header::AUTHORIZATION)
        .iter()
        .map(|v| v.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    let sent = (!sent.is_empty()).then(|| sent.join(", "));
    (!mt_job_authorized(sent.as_deref(), &token))
        .then(|| error(StatusCode::UNAUTHORIZED, "unauthorized"))
}

pub fn routes() -> Router<Cx> {
    router(KEPT.clone())
}

fn router(kept: Kept) -> Router<Cx> {
    let get = move |State(cx): State<Cx>, headers: HeaderMap| {
        let kept = kept.clone();
        async move { mt_todo_route(&cx, &kept, &headers).await }
    };
    Router::new().route("/api/mt/todo", only_get(get))
}

async fn mt_todo_route(cx: &Cx, kept: &OnceLock<MtJob>, headers: &HeaderMap) -> Response {
    if let Some(refusal) = refused(cx, headers) {
        return refusal;
    }
    let todo = match job(cx, kept) {
        Ok(job) => job.todo().await.map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    match todo {
        Ok(todo) => answer(StatusCode::OK, todo),
        Err(error) => {
            tracing::error!(%error, "[mt] todo failed");
            bare_500()
        }
    }
}
