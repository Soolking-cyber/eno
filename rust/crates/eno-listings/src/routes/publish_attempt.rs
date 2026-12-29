//! `src/app/api/listings/publish-attempt/route.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! A tap on Publish that never reached `POST /api/listings`. Public, and every answer is an empty 204, a refusal too: the status
//! never says where the limit sits. Only the allowlisted words of `publish_funnel_codes.rs` are ever written.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
};
use eno_core::cx::Cx;
use eno_db::{DbError, Window};
use eno_guard::{ClientIp, exports, read_bytes};
use js_compat::{number, text};
use serde_json::Value;
use url::Url;

use crate::publish_funnel::{record_publish_outcome, record_publish_outcomes};
use crate::publish_funnel_codes::{
    MISSING_FIELD_PREFIX, is_client_publish_outcome, missing_fields_of,
};

/// In UTF-16 units of the decoded text, and in bytes of the declared length.
const MAX_BODY_BYTES: usize = 400;

/// A unit of UTF-16 takes three bytes at most, and a byte-order mark three more: a longer body is too long whatever it says.
const MOST_READ: usize = 3 * MAX_BODY_BYTES + 3;

pub fn routes() -> Router<Cx> {
    let post = async |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        // A visitor who leaves takes no part of a count away.
        let done = db.run_to_end(async move {
            record(&cx, request).await;
            Ok::<_, DbError>(())
        });
        if let Err(error) = done.await {
            tracing::error!(%error, "[publish-attempt] failed");
        }
        StatusCode::NO_CONTENT
    };
    Router::new().route("/api/listings/publish-attempt", exports().post(post).done())
}

/// `req.headers.get(name)`: every line of the name, joined.
fn joined(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let mut out = String::from_utf8_lossy(values.next()?.as_bytes()).into_owned();
    for value in values {
        out.push_str(", ");
        out.push_str(&String::from_utf8_lossy(value.as_bytes()));
    }
    Some(out)
}

/// `new URL(origin).host`; `None` where the constructor throws.
fn host_of(origin: &str) -> Option<String> {
    let url = Url::parse(origin).ok()?;
    let host = url.host_str().unwrap_or_default();
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// The drive-by case: another site's page writing from a visitor's browser.
fn same_origin(headers: &HeaderMap) -> bool {
    let site = joined(headers, header::HeaderName::from_static("sec-fetch-site"));
    if site.is_some_and(|site| !site.is_empty() && site != "same-origin") {
        return false;
    }
    match joined(headers, header::ORIGIN).filter(|origin| !origin.is_empty()) {
        None => true,
        Some(origin) => {
            let host = joined(headers, header::HOST);
            host_of(&origin).is_some_and(|of| Some(of) == host)
        }
    }
}

async fn record(cx: &Cx, request: Request) {
    if !same_origin(request.headers()) {
        return;
    }
    let declared = joined(request.headers(), header::CONTENT_LENGTH);
    // NaN is not greater than anything, as in JavaScript.
    if declared.is_some_and(|n| number::from_text(&n) > MAX_BODY_BYTES as f64) {
        return;
    }
    let ip = request.extensions().get::<ClientIp>();
    let ip = ip.map_or_else(|| "anon".to_owned(), |ClientIp(ip)| ip.to_string());
    let Ok(bytes) = read_bytes(request, MOST_READ).await else {
        return;
    };
    let decoded = String::from_utf8_lossy(&bytes);
    let decoded = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
    if text::utf16_len(decoded) > MAX_BODY_BYTES {
        return;
    }
    let limit = cx
        .db
        .rate_limit_strict("publish-attempt", &ip, 30, Window::hours(1));
    if !limit.await.success {
        return;
    }
    let Ok(body) = js_compat::json::parse(decoded) else {
        return;
    };
    let outcome = body.get("outcome").unwrap_or(&Value::Null);
    if !is_client_publish_outcome(outcome) {
        return;
    }
    let Some(outcome) = outcome.as_str() else {
        return;
    };
    record_publish_outcome(&cx.db, outcome).await;
    if outcome == "client_missing_fields" {
        let fields = body.get("fields").unwrap_or(&Value::Null);
        let rows: Vec<String> = missing_fields_of(fields)
            .into_iter()
            .map(|field| format!("{MISSING_FIELD_PREFIX}{field}"))
            .collect();
        record_publish_outcomes(&cx.db, &rows).await;
    }
}
