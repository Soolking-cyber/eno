use std::{borrow::Cow, time::Duration};

use axum::{
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use eno_guard::{ApiError, JSON_CONTENT_TYPE};
use serde::Serialize;

/// nginx gives up on this service after 15 seconds and asks Next, which would put the same questions to the outside service again.
const ANSWER_IN: Duration = Duration::from_secs(11);
pub(crate) const NO_STORE: &str = "no-store";
/// For the first weeks on the live site: a browser keeps an answer for a minute at most, because nothing can take back what it has. The
/// edge is told Next's own value in [`EDGE_ONLY`]; its copy can be purged. `false` sends exactly what Next sends.
const SHORT_BROWSER_LIFE: bool = true;
const BROWSER_SECS: u32 = 60;
/// Cloudflare reads it before `Cache-Control` and takes it out of the answer.
const EDGE_ONLY: HeaderName = HeaderName::from_static("cloudflare-cdn-cache-control");
type CacheHeaders = Vec<(HeaderName, Cow<'static, str>)>;

/// The answer of `work`, or `late` when the time is up. Only `Backend::to_end` in it goes on after that.
pub(crate) async fn in_time(
    work: impl Future<Output = Response>,
    late: impl FnOnce() -> Response,
) -> Response {
    let answer = tokio::time::timeout(ANSWER_IN, work).await;
    answer.unwrap_or_else(|_| late())
}

/// `NextResponse.json(body, { status, headers })`
pub(crate) fn json(status: StatusCode, headers: CacheHeaders, body: &impl Serialize) -> Response {
    match js_compat::json::stringify(body) {
        Ok(body) => text(status, headers, body),
        Err(error) => {
            tracing::error!(%error, "an answer could not be written as JSON");
            ApiError::internal().into_response()
        }
    }
}

/// The same with the JSON written already.
pub(crate) fn text(
    status: StatusCode,
    headers: CacheHeaders,
    body: impl Into<axum::body::Body>,
) -> Response {
    let mut all = HeaderMap::new();
    let kind = HeaderValue::from_static(JSON_CONTENT_TYPE);
    all.insert(header::CONTENT_TYPE, kind);
    for (name, value) in headers {
        // Every value is our own text.
        if let Ok(value) = HeaderValue::from_str(&value) {
            all.insert(name, value);
        }
    }
    (status, all, body.into()).into_response()
}

/// `value` is the TypeScript route's `Cache-Control`.
pub(crate) fn cached(value: &'static str) -> CacheHeaders {
    let ours = if SHORT_BROWSER_LIFE {
        short_in_browsers(value)
    } else {
        value.into()
    };
    let mut headers = Vec::new();
    if ours != value {
        headers.push((EDGE_ONLY, value.into()));
    }
    headers.push((header::CACHE_CONTROL, ours));
    headers
}

fn short_in_browsers(value: &'static str) -> Cow<'static, str> {
    let long = |part: &str| {
        let secs = part.strip_prefix("max-age=").map(str::parse::<u32>);
        matches!(secs, Some(Ok(secs)) if secs > BROWSER_SECS)
    };
    let kept = value
        .split(", ")
        .filter(|part| !part.starts_with("stale-while-revalidate="))
        .map(|part| {
            if long(part) {
                format!("max-age={BROWSER_SECS}")
            } else {
                part.to_owned()
            }
        });
    kept.collect::<Vec<_>>().join(", ").into()
}

/// `{ "error": code }` alone: these routes send no `Retry-After`.
pub(crate) fn refused(status: StatusCode, code: &'static str) -> Response {
    json(status, Vec::new(), &serde_json::json!({ "error": code }))
}

/// `new URL(req.url).searchParams`
pub(crate) struct Query(Vec<(String, String)>);

impl Query {
    pub(crate) fn of(uri: &Uri) -> Self {
        Self(js_compat::url::parse_query(uri.query().unwrap_or_default()))
    }

    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.all(name).next()
    }

    pub(crate) fn all(&self, name: &str) -> impl Iterator<Item = &str> {
        let ours = move |pair: &&(String, String)| pair.0 == name;
        self.0.iter().filter(ours).map(|(_, value)| value.as_str())
    }

    /// The language the address services are asked in.
    pub(crate) fn lang(&self) -> &'static str {
        if self.get("lang") == Some("vi") {
            "vi"
        } else {
            "en"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_keeps_an_answer_for_a_minute_and_the_edge_as_long_as_next_says() {
        let sent = |value| {
            cached(value)
                .into_iter()
                .map(|(name, value)| (name.to_string(), value.into_owned()))
        };
        let sent = |value| sent(value).collect::<Vec<_>>();
        let header = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let long = "public, max-age=3600, s-maxage=86400, stale-while-revalidate=604800";
        let expected = [
            header("cloudflare-cdn-cache-control", long),
            header("cache-control", "public, max-age=60, s-maxage=86400"),
        ];
        assert_eq!(sent(long), expected);
        for same in ["public, max-age=60, s-maxage=300", "no-store"] {
            assert_eq!(sent(same), [header("cache-control", same)]);
        }
    }
}
