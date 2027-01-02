//! `POST /api/webmcp/used` (`src/app/api/webmcp/used/route.ts`): one more use of a WebMCP tool today, a daily total per tool in
//! `rum_daily`, family `webmcp`. The name and nothing else: no account, input or address is kept. Always a bodyless 204, the
//! live site only.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Extension, Router,
    extract::Request,
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{consent_value::is_production_eno_host, edition::Edition, signup_prompt::vn_day};
use eno_core::{
    cx::{Config, Cx},
    rum_store::{RumOp, RumStore, limiter_key},
};
use eno_guard::{ClientIp, exports, read_bytes};
use js_compat::number::from_text;

const PATH: &str = "/api/webmcp/used";
const PER_MINUTE: u32 = 60;
const MAX_BODY: usize = 200;
/// As the other counters: only the live container has it.
const LIVE: &str = "ENO_RS_COUNT_BEACONS";

/// `WEBMCP_TOOL_NAMES`.
static NAMES: LazyLock<HashSet<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../contract/webmcp-used.json"))
        .inspect_err(|error| tracing::error!(%error, "webmcp-used.json"))
        .unwrap_or_default()
});

/// `rum` is the process's one store.
pub fn routes(rum: RumStore, config: &Config) -> Router<Cx> {
    let live = config.get(LIVE) == Some("true");
    let post = move |Extension(ClientIp(ip)): Extension<ClientIp>, request: Request| {
        let rum = rum.clone();
        async move {
            if live {
                count(&rum, &ip, request).await;
            }
            no_content()
        }
    };
    Router::new().route(PATH, exports().post(post).done())
}

fn no_content() -> Response {
    let no_store = [(header::CACHE_CONTROL, "no-store")];
    (StatusCode::NO_CONTENT, no_store).into_response()
}

/// A byte is a character; of repeated lines of `Origin` all, of others the first.
fn read_header(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let lines = if name == header::ORIGIN {
        usize::MAX
    } else {
        1
    };
    let all: Vec<String> = headers
        .get_all(name)
        .iter()
        .take(lines)
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    (!all.is_empty()).then(|| all.join(", "))
}

/// The name of the tool, if the request is one that counts.
async fn tool_of(request: Request) -> Option<String> {
    let headers = request.headers();
    let host = read_header(headers, header::HOST)?;
    let origin = read_header(headers, header::ORIGIN)?;
    if !is_production_eno_host(Some(&host)) || origin != format!("https://{host}") {
        return None;
    }
    // A declared length is required: a chunked body would be buffered whole. `Number` of no header is 0.
    let declared = read_header(headers, header::CONTENT_LENGTH).map_or(0.0, |v| from_text(&v));
    if !declared.is_finite() || declared <= 0.0 || declared > MAX_BODY as f64 {
        return None;
    }
    let bytes = read_bytes(request, MAX_BODY).await.ok()?;
    let body = js_compat::json::parse_bytes(&bytes).ok()?;
    let tool = body.get("tool")?.as_str()?;
    NAMES.contains(tool).then(|| tool.to_owned())
}

async fn count(rum: &RumStore, ip: &str, request: Request) {
    let Some(tool) = tool_of(request).await else {
        return;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let now = i64::try_from(now.as_millis()).unwrap_or(i64::MAX);
    if !rum.allow_beacon(&format!("webmcp:{}", limiter_key(ip)), PER_MINUTE, now) {
        return;
    }
    let op = RumOp {
        family: "webmcp".to_owned(),
        dims: tool,
        bucket: 0,
        delta: 1,
        day: None,
    };
    rum.record(&vn_day(now), Edition::Marketplace.as_str(), &[op]);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::Body;

    use super::*;

    fn beacon(host: &str, origin: &str, length: Option<usize>, body: &str) -> Request {
        let mut request = Request::post(PATH)
            .header(header::HOST, host)
            .header(header::ORIGIN, origin);
        if let Some(length) = length {
            request = request.header(header::CONTENT_LENGTH, length);
        }
        request.body(Body::from(body.to_owned())).unwrap()
    }

    #[tokio::test]
    async fn only_a_listed_name_from_the_live_site_counts() {
        assert_eq!(NAMES.len(), 15);
        let name = "search_listings";
        let body = format!(r#"{{"tool":"{name}"}}"#);
        let (host, origin) = ("eno.vn", "https://eno.vn");
        let ok = beacon(host, origin, Some(body.len()), &body);
        assert_eq!(tool_of(ok).await.as_deref(), Some(name));
        for bad in [
            beacon("localhost", "https://localhost", Some(body.len()), &body),
            beacon(host, "https://other.example", Some(body.len()), &body),
            beacon(host, origin, None, &body),
            beacon(host, origin, Some(0), &body),
            beacon(host, origin, Some(201), &body),
            beacon(host, origin, Some(9), r#"{"tool":1}"#),
            beacon(host, origin, Some(14), r#"{"tool":"nope"}"#),
            beacon(host, origin, Some(3), "{{{"),
        ] {
            assert_eq!(tool_of(bad).await, None);
        }
    }
}
