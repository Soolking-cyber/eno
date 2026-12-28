//! `src/app/api/feeds/chatgpt/route.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. Open on purpose: an AI crawler fetches it.
#![warn(clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::State,
    http::{StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_guard::only_get;

use crate::chatgpt_feed_body::{FeedError, FeedSettings, chatgpt_feed_body};

pub fn routes() -> Router<Cx> {
    router(FeedSettings::from_env())
}

pub(crate) fn router(settings: FeedSettings) -> Router<Cx> {
    Router::new()
        .route("/api/feeds/chatgpt", only_get(get))
        .layer(Extension(settings))
}

/// `searchParams.get(name)`: the first one.
pub(crate) fn query(uri: &Uri, name: &str) -> Option<String> {
    url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

/// 503: ChatGPT must not take an empty file for an empty shop.
pub(crate) fn empty() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::RETRY_AFTER, "3600"),
        ],
        r#"{"error":"feed_empty"}"#,
    )
        .into_response()
}

pub(crate) fn failed(error: &FeedError, op: &str) -> Response {
    let mut ctx = serde_json::Map::new();
    ctx.insert("op".to_owned(), op.into());
    log_error(
        ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        },
        ctx,
    );
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"error":"internal_error"}"#,
    )
        .into_response()
}

async fn get(
    State(cx): State<Cx>,
    Extension(settings): Extension<FeedSettings>,
    uri: Uri,
) -> Response {
    let exclude_mock = query(&uri, "exclude_mock").as_deref() != Some("0");
    match chatgpt_feed_body(&settings.state(&cx), exclude_mock).await {
        Ok(body) if body.is_empty() => empty(),
        Ok(body) => (
            [
                (header::CONTENT_TYPE, "application/jsonl; charset=utf-8"),
                (
                    header::CONTENT_DISPOSITION,
                    "inline; filename=\"eno-chatgpt-products.jsonl\"",
                ),
                (header::CACHE_CONTROL, "public, max-age=300"),
                (header::HeaderName::from_static("x-robots-tag"), "noindex"),
            ],
            body.to_string(),
        )
            .into_response(),
        Err(error) => failed(&error, "feeds.chatgpt"),
    }
}
