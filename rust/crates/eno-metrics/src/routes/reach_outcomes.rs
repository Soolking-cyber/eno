//! `src/app/api/reach/outcomes/route.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! Weekly outcome cohorts for Reach: aggregates only. ⛔ Off unless the flag is `1` and the shared token has 32 characters.
//! This file also has the gate of the three exports of Reach.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::header_text;
use eno_core::cx::{Config, Cx};
use eno_db::DbTime;
use eno_guard::{Secret, bare_500, error_text, only_get};
use js_compat::text::{is_space, utf16_len};
use js_compat::url::Query;
use serde::Serialize;

use crate::listing_channels::sha256_hex;
use crate::outcome_export::{Cohorts, ExportError, ExportQuery, Live, build_reach_export};

const NO_STORE: &str = "private, no-store";
const SCHEMA_HEADER: HeaderName = HeaderName::from_static("x-reach-outcomes-schema");
const CONTRACT_HEADER: HeaderName = HeaderName::from_static("x-reach-outcomes-contract");

/// `NextResponse.json` with `Cache-Control: private, no-store`.
pub(crate) fn json_reply(status: StatusCode, body: &impl Serialize) -> Response {
    match js_compat::json::stringify(body) {
        Ok(body) => (
            status,
            [
                (header::CONTENT_TYPE, "application/json;charset=utf-8"),
                (header::CACHE_CONTROL, NO_STORE),
            ],
            body,
        )
            .into_response(),
        Err(error) => {
            tracing::error!(%error, "reach: the answer could not be written");
            bare_500()
        }
    }
}

pub(crate) fn refused(status: StatusCode, code: &'static str) -> Response {
    let mut answer = error_text(status, code);
    answer
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
    answer
}

/// 404 while the export is off, 401 without its token.
pub(crate) fn gate(config: &Config, headers: &HeaderMap, flag: &str) -> Result<(), Response> {
    let token = config
        .get("REACH_OUTCOMES_TOKEN")
        .filter(|t| utf16_len(t) >= 32);
    let Some(token) = token.filter(|_| config.get(flag) == Some("1")) else {
        return Err(refused(StatusCode::NOT_FOUND, "not_found"));
    };
    let got = header_text(headers, "authorization").unwrap_or_default();
    // `/^Bearer\s+/i`, removed once. A bare token passes too, as in TypeScript.
    let got = match got.split_at_checked(6) {
        Some((word, rest)) if word.eq_ignore_ascii_case("bearer") && rest.starts_with(is_space) => {
            rest.trim_start_matches(is_space)
        }
        _ => &got,
    };
    // Digests, so that the time taken says nothing of the token, not even its length.
    let same = Secret::new(&sha256_hex(token.as_bytes()))
        .is_some_and(|token| token.is(sha256_hex(got.as_bytes()).as_bytes()));
    if got.is_empty() || !same {
        return Err(refused(StatusCode::UNAUTHORIZED, "unauthorized"));
    }
    Ok(())
}

/// `url.searchParams` of a request.
pub(crate) fn query_of(query: Option<&str>) -> Query {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    Query::parse(&format!("?{}", query.unwrap_or_default()))
}

pub fn routes() -> Router<Cx> {
    routes_with(Live)
}

fn routes_with<C: Cohorts>(cohorts: C) -> Router<Cx> {
    Router::new().route(
        "/api/reach/outcomes",
        only_get(
            move |State(cx): State<Cx>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                answer(
                    &cohorts,
                    &cx,
                    &headers,
                    query.as_deref(),
                    DbTime::now().millis(),
                )
                .await
            },
        ),
    )
}

async fn answer<C: Cohorts>(
    cohorts: &C,
    cx: &Cx,
    headers: &HeaderMap,
    query: Option<&str>,
    now: i64,
) -> Response {
    if let Err(refusal) = gate(&cx.config, headers, "REACH_OUTCOMES_EXPORT") {
        return refusal;
    }
    let query = query_of(query);
    let q = ExportQuery {
        from: query.get("from"),
        to: query.get("to"),
        limit: query.get("limit"),
        cursor: query.get("cursor"),
    };
    let min_cell = cx.config.get("REACH_OUTCOMES_MIN_CELL");
    let doc = match build_reach_export(cohorts, &cx.db, q, min_cell, now).await {
        Ok(doc) => doc,
        Err(ExportError::Refused(status, code)) => return refused(status, code),
        Err(ExportError::Failed(error)) => {
            tracing::error!(%error, "reach/outcomes failed");
            return bare_500();
        }
    };
    let etag = format!("\"{}\"", doc.snapshot);
    let same = header_text(headers, "if-none-match").as_deref() == Some(etag.as_str())
        && q.cursor.is_none_or(str::is_empty);
    let mut answer = if same {
        (
            StatusCode::NOT_MODIFIED,
            [(header::CACHE_CONTROL, NO_STORE)],
        )
            .into_response()
    } else {
        json_reply(StatusCode::OK, &doc.body)
    };
    let (Ok(etag), Ok(contract)) = (
        HeaderValue::from_str(&etag),
        HeaderValue::from_str(&doc.contract_version),
    ) else {
        return bare_500();
    };
    let out = answer.headers_mut();
    out.insert(header::ETAG, etag);
    out.insert(SCHEMA_HEADER, HeaderValue::from_static("1.0.0"));
    out.insert(CONTRACT_HEADER, contract);
    answer
}

#[cfg(test)]
#[path = "reach_tests.rs"]
pub(crate) mod tests;
