//! `src/app/api/feeds/chatgpt.jsonl.gz/route.ts`; unit `area:feeds#1`, note `area-feeds-1.md`. The form ChatGPT's hosted-URL
//! fetch takes. The packed bytes differ from Node's; the text inside is the same.
#![warn(clippy::all, clippy::todo)]

use std::{
    io::Write,
    sync::{Arc, Mutex, PoisonError},
};

use axum::{
    Extension, Router,
    body::Bytes,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};
use flate2::{Compression, write::GzEncoder};

use crate::{
    chatgpt_feed_body::{FeedSettings, chatgpt_feed_body},
    routes::feeds_chatgpt::{empty, failed},
};

/// The last body packed, and its bytes: the body changes once an hour.
type Packed = Arc<Mutex<Option<(Arc<str>, Bytes)>>>;

pub fn routes() -> Router<Cx> {
    router(FeedSettings::from_env())
}

pub(crate) fn router(settings: FeedSettings) -> Router<Cx> {
    Router::new()
        .route("/api/feeds/chatgpt.jsonl.gz", only_get(get))
        .layer(Extension(settings))
        .layer(Extension(Packed::default()))
}

/// zlib's level 6, as `gzipSync` packs.
fn gzip(body: &str) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::new(6));
    encoder.write_all(body.as_bytes())?;
    encoder.finish()
}

async fn pack(packed: &Packed, body: Arc<str>) -> Option<Bytes> {
    let kept = packed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if let Some((of, bytes)) = kept
        && of == body
    {
        return Some(bytes);
    }
    let text = Arc::clone(&body);
    let bytes = tokio::task::spawn_blocking(move || gzip(&text))
        .await
        .ok()?
        .ok()?;
    let bytes = Bytes::from(bytes);
    *packed.lock().unwrap_or_else(PoisonError::into_inner) = Some((body, bytes.clone()));
    Some(bytes)
}

async fn get(
    State(cx): State<Cx>,
    Extension(settings): Extension<FeedSettings>,
    Extension(packed): Extension<Packed>,
) -> Response {
    let body = match chatgpt_feed_body(&settings.state(&cx), true).await {
        Ok(body) if body.is_empty() => return empty(),
        Ok(body) => body,
        Err(error) => return failed(&error, "feeds.chatgpt.gz"),
    };
    let Some(bytes) = pack(&packed, body).await else {
        return bare_500();
    };
    (
        [
            (header::CONTENT_TYPE, "application/gzip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"eno-chatgpt-products.jsonl.gz\"",
            ),
            (header::CACHE_CONTROL, "public, max-age=300, no-transform"),
            (header::HeaderName::from_static("x-robots-tag"), "noindex"),
        ],
        bytes,
    )
        .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "feeds_chatgpt_tests.rs"]
mod tests;
