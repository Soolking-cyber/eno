//! `src/app/api/page-speed/route.ts`; unit `area:page-speed#1`, note `area-page-speed-1.md`.
//!
//! One page view's load and response times, as +1s on today's bucket totals. Always a bodyless 204, whatever happens: it is a beacon,
//! and nobody reads the reply. Only the live sites count, only a same-origin https page that is no crawler and declares a short body,
//! at most [`PER_MINUTE`] a minute from one sender, and never eno's own admins on the apex. The totals are a
//! tuning signal. A beacon costs the database nothing; [`RumStore`] writes in batches.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    bot_ua::is_bot_user_agent,
    consent_value::{is_canonical_eno_host, is_production_eno_host},
    edition::Edition,
    signup_prompt::vn_day,
};
use eno_core::{
    cx::{Config, Cx, Error},
    rum_store::{RumOp, RumStore, limiter_key},
};
use eno_guard::{ClientIp, exports, read_bytes};
use js_compat::{number::from_text, text::utf16_len};
use serde_json::Value;
use url::Url;

use crate::rum_ops::rum_ops;

/// 120 and not 60: a Vietnamese carrier puts many phones behind one address.
const PER_MINUTE: u32 = 120;
/// UTF-16 units of the text, and bytes where the request names its length.
const MAX_BODY: usize = 1024;
/// A body with more bytes is over [`MAX_BODY`] units whatever it holds: three bytes a unit at most, and a byte-order mark.
const MOST_BYTES: usize = MAX_BODY * 3 + 3;
/// TypeScript counts only in a production build. Here only the live container has this setting, with the value `true`. One setting for all
/// beacons.
const LIVE: &str = "ENO_RS_COUNT_BEACONS";

/// The answer of [`Who`].
#[derive(Debug, Default)]
pub struct Told {
    pub admin: bool,
    /// To set on the answer: asking may refresh or end a session.
    pub cookies: Vec<HeaderValue>,
}

/// `isCurrentUserAdminByClaims` of `lib/admin.ts`, whose Rust twin does not take a request yet. It answers "no" where TypeScript catches
/// an error, and writes down a session it sees for the first time. `ip`: the visitor's address, or a word where nobody knows it.
pub trait Who: Clone + Send + Sync + 'static {
    fn admin_by_claims(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told> + Send;
}

/// What the route does with the process's [`RumStore`].
trait Totals: Clone + Send + Sync + 'static {
    /// Whether this sender is still inside the limit.
    fn allow(&self, key: &str, now_ms: i64) -> bool;
    /// The beacon's ops, on the Vietnamese day of `now_ms`.
    fn record(&self, ops: &[RumOp], now_ms: i64);
}

impl Totals for RumStore {
    fn allow(&self, key: &str, now_ms: i64) -> bool {
        self.allow_beacon(key, PER_MINUTE, now_ms)
    }

    fn record(&self, ops: &[RumOp], now_ms: i64) {
        RumStore::record(self, &vn_day(now_ms), Edition::Marketplace.as_str(), ops);
    }
}

/// `rum` is the process's one store. Beacons count only where [`LIVE`] is `true`.
pub fn routes<W: Who>(who: W, rum: RumStore, config: &Config) -> Router<Cx> {
    router(Beacon {
        who,
        totals: rum,
        live: config.get(LIVE) == Some("true"),
    })
}

#[derive(Clone)]
struct Beacon<W, T> {
    who: W,
    totals: T,
    live: bool,
}

fn router<W: Who, T: Totals>(beacon: Beacon<W, T>) -> Router<Cx> {
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     request: Request| {
        let beacon = beacon.clone();
        async move { beacon.answer(cx, &ip, request).await }
    };
    Router::new().route("/api/page-speed", exports().post(post).done())
}

/// A header as TypeScript reads it: a byte is a character. Of a repeated header `node:http` keeps the first line, as it does for `Host`,
/// `User-Agent` and `Content-Length`; `Origin` is not among those, and its lines are joined.
fn read_header(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let lines = if name == header::ORIGIN {
        usize::MAX
    } else {
        1
    };
    let mut all = headers
        .get_all(name)
        .iter()
        .take(lines)
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect());
    let first: String = all.next()?;
    Some(all.fold(first, |joined, next: String| joined + ", " + &next))
}

/// `new URL(origin)` is https and its `host` is the `Host` header, byte for byte.
fn same_https_origin(origin: Option<&str>, host: &str) -> bool {
    let Some(Ok(url)) = origin.map(Url::parse) else {
        return false;
    };
    let name = url.host_str().unwrap_or_default();
    let there = match url.port() {
        Some(port) => host == format!("{name}:{port}"),
        None => host == name,
    };
    url.scheme() == "https" && there
}

/// The body as JSON. The content type is not looked at.
async fn body(request: Request) -> Option<Value> {
    let bytes = read_bytes(request, MOST_BYTES).await.ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // `Request.text()` drops one byte-order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if utf16_len(text) > MAX_BODY {
        return None;
    }
    js_compat::json::parse(text).ok()
}

fn now_ms() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

impl<W: Who, T: Totals> Beacon<W, T> {
    async fn answer(self, cx: Cx, ip: &str, request: Request) -> Response {
        let cookies = self.count(cx, ip, request).await;
        let no_store = [(header::CACHE_CONTROL, "no-store")];
        let mut response = (StatusCode::NO_CONTENT, no_store).into_response();
        for cookie in cookies {
            response.headers_mut().append(header::SET_COOKIE, cookie);
        }
        response
    }

    /// The checks that need only the headers, in the order of TypeScript. Returns the `Host` of an admitted request.
    fn admitted(&self, headers: &HeaderMap) -> Option<String> {
        if !self.live {
            return None;
        }
        let host = read_header(headers, header::HOST)?;
        if !is_production_eno_host(Some(&host)) {
            return None;
        }
        let origin = read_header(headers, header::ORIGIN);
        if !same_https_origin(origin.as_deref(), &host) {
            return None;
        }
        // A missing User-Agent is not a bot here.
        if is_bot_user_agent(&read_header(headers, header::USER_AGENT).unwrap_or_default()) {
            return None;
        }
        // A declared length is required, so that a chunked body is never read. `Number` of no header is 0.
        let length = read_header(headers, header::CONTENT_LENGTH);
        let declared = length.map_or(0.0, |length| from_text(&length));
        (declared > 0.0 && declared <= MAX_BODY as f64).then_some(host)
    }

    /// Records the beacon if it counts. Returns the cookies for the answer.
    async fn count(&self, cx: Cx, ip: &str, request: Request) -> Vec<HeaderValue> {
        let Some(host) = self.admitted(request.headers()) else {
            return Vec::new();
        };
        let headers = request.headers().clone();
        let Some(body) = body(request).await else {
            return Vec::new();
        };
        let Some(ops) = rum_ops(&body, now_ms()).filter(|ops| !ops.is_empty()) else {
            return Vec::new();
        };
        if !self.totals.allow(&limiter_key(ip), now_ms()) {
            return Vec::new();
        }
        // On a storefront or teacher subdomain the account is never read.
        if !is_canonical_eno_host(Some(&host)) {
            self.totals.record(&ops, now_ms());
            return Vec::new();
        }
        let (who, totals, db) = (self.who.clone(), self.totals.clone(), cx.db.clone());
        let ip = ip.to_owned();
        // A beacon's sender has often left by now; the count is written all the same.
        let counted = db.run_to_end(async move {
            let told = who.admin_by_claims(&cx, &headers, &ip).await;
            // eno's own operators do not count. It only ever removes a count.
            if !told.admin {
                totals.record(&ops, now_ms());
            }
            Ok::<_, Error>(told.cookies)
        });
        counted.await.unwrap_or_else(|error| {
            tracing::error!(%error, "page-speed: the count was lost");
            Vec::new()
        })
    }
}

#[cfg(test)]
#[path = "page_speed_tests.rs"]
mod tests;
