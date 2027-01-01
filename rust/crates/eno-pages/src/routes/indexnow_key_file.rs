//! `src/app/api/indexnow-key/route.ts`: the key file of IndexNow, asked for as `/<key>.txt`.
//!
//! The guard rewrites that address here with the key of the path as `k`; a request for this address brings its own `k`.
//! An unset key, a malformed one and a wrong guess all answer the same 404.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::only_get;

use crate::indexnow_key::read_indexnow_key;

/// `key` is `INDEXNOW_KEY` as set, `query` what stands behind the `?`.
fn answer(key: Option<&str>, query: Option<&str>) -> Response {
    let asked = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .find_map(|(name, value)| (name == "k").then_some(value));
    let (status, body) = match read_indexnow_key(key) {
        Some(key) if asked.as_deref() == Some(key) => (StatusCode::OK, key.to_owned()),
        _ => (StatusCode::NOT_FOUND, "Not Found".to_owned()),
    };
    let headers = [
        (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (header::HeaderName::from_static("x-robots-tag"), "noindex"),
    ];
    (status, headers, body).into_response()
}

async fn get(State(cx): State<Cx>, RawQuery(query): RawQuery) -> Response {
    answer(cx.config.get("INDEXNOW_KEY"), query.as_deref())
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/indexnow-key", only_get(get))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::body::to_bytes;
    use serde_json::Value;

    use super::*;

    /// `[key, query, status, headers, body]`, recorded from the TypeScript. The rows of `path` are the guard's to prove.
    const CASES: &str = include_str!("../../tests/fixtures/indexnow_key_file.jsonl");

    #[tokio::test]
    async fn answers_as_typescript() {
        let mut compared = 0;
        for line in CASES.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case[0] == "path" {
                continue;
            }
            let query = case[1].as_str().unwrap().strip_prefix('?');
            let response = answer(case[0].as_str(), query);
            assert_eq!(u64::from(response.status().as_u16()), case[2], "{line}");
            let headers: BTreeMap<_, _> = response
                .headers()
                .iter()
                .map(|(name, value)| (name.as_str(), value.to_str().unwrap()))
                .collect();
            assert_eq!(serde_json::to_value(headers).unwrap(), case[3], "{line}");
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(body, case[4].as_str().unwrap(), "{line}");
            compared += 1;
        }
        assert_eq!(compared, 190);
    }
}
