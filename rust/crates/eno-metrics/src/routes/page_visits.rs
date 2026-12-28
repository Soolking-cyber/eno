//! `src/app/api/page-visits/route.ts`; unit `area:page-visits#1`, note `area-page-visits-1.md`.
//!
//! `POST { p: path, r?: 'mail' }`: this page was opened. Only the live sites count, the page's own origin only, no crawlers, no operator
//! of eno's (read on the apex alone), a declared small body, a limit held in memory, and always a bodyless 204.

#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    bot_ua::is_bot_user_agent,
    consent_value::{is_canonical_eno_host, is_production_eno_host},
    storefront_host::storefront_base_host,
};
use eno_core::{
    cx::{Config, Cx, Error},
    rum_store::{RumStore, limiter_key},
};
use eno_guard::{ClientIp, bare_500, exports, read_bytes};
use js_compat::number::from_text;
use serde_json::Value;

use crate::{
    page_visits_shared::{MAIL_MARK, MAIL_REF, visit_key},
    page_visits_store::{PageVisits, now_ms},
};

const PER_MINUTE: u32 = 60;
const MAX_BODY_BYTES: usize = 400;
/// As the other beacons: only the live container has this, with the value `true`.
const LIVE: &str = "ENO_RS_COUNT_BEACONS";

/// The answer of [`Who`].
#[derive(Debug, Default)]
pub struct Told {
    pub admin: bool,
    /// To set on the answer: asking may refresh or end a session.
    pub cookies: Vec<HeaderValue>,
}

/// `isCurrentUserAdminByClaims` of `lib/admin.ts`, whose Rust twin does not take a request yet. It answers "no" where TypeScript catches
/// an error. `ip`: the visitor's address, or a word where nobody knows it.
pub trait Who: Clone + Send + Sync + 'static {
    fn admin_by_claims(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told> + Send;
}

/// `visits` and `rum` are the process's one of each.
pub fn routes<W: Who>(who: W, visits: PageVisits, rum: RumStore, config: &Config) -> Router<Cx> {
    let beacon = Beacon {
        who,
        visits,
        rum,
        live: config.get(LIVE) == Some("true"),
        base: storefront_base_host(config.get("NEXT_PUBLIC_APP_URL")),
    };
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     request: Request| {
        let beacon = beacon.clone();
        async move {
            let db = cx.db.clone();
            // Next counts to the end when the sender is gone already, and a beacon's sender often is.
            let work =
                async move { Ok::<_, Error>(serve(beacon, cx, ip.to_string(), request).await) };
            match db.run_to_end(work).await {
                Ok(cookies) => no_content(cookies),
                Err(error) => {
                    tracing::error!(%error, "page-visits: the visit was lost");
                    bare_500()
                }
            }
        }
    };
    Router::new().route("/api/page-visits", exports().post(post).done())
}

#[derive(Clone)]
struct Beacon<W> {
    who: W,
    visits: PageVisits,
    rum: RumStore,
    live: bool,
    /// `storefrontBaseHost(NEXT_PUBLIC_APP_URL)`.
    base: String,
}

fn no_content(cookies: Vec<HeaderValue>) -> Response {
    let headers = [(header::CACHE_CONTROL, "no-store")];
    let mut response = (StatusCode::NO_CONTENT, headers).into_response();
    for cookie in cookies {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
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

/// What the headers say of a beacon that may count.
struct Sender {
    host: String,
    ua: String,
}

/// The checks that need only the headers, in the order of TypeScript.
fn admitted(headers: &HeaderMap) -> Option<Sender> {
    let host = read_header(headers, header::HOST);
    if !is_production_eno_host(host.as_deref()) {
        return None;
    }
    let host = host?;
    if read_header(headers, header::ORIGIN) != Some(format!("https://{host}")) {
        return None;
    }
    // An empty or missing User-Agent is not a bot here.
    let ua = read_header(headers, header::USER_AGENT).unwrap_or_default();
    if is_bot_user_agent(&ua) {
        return None;
    }
    // `Number(null)` is 0; what is not a number is NaN, which is in no range.
    let declared = read_header(headers, header::CONTENT_LENGTH).map_or(0.0, |n| from_text(&n));
    let in_range = declared > 0.0 && declared <= MAX_BODY_BYTES as f64;
    in_range.then_some(Sender { host, ua })
}

/// `JSON.parse(await req.text())`; the content type is not looked at.
async fn body(request: Request) -> Option<Value> {
    let bytes = read_bytes(request, MAX_BODY_BYTES).await.ok()?;
    let text = String::from_utf8_lossy(&bytes);
    // `Request.text()` drops one byte-order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    js_compat::json::parse(text).ok()
}

/// Everything behind the answer. Returns the cookies for it.
async fn serve<W: Who>(
    beacon: Beacon<W>,
    cx: Cx,
    ip: String,
    request: Request,
) -> Vec<HeaderValue> {
    let mut cookies = Vec::new();
    if !beacon.live {
        return cookies;
    }
    let headers = request.headers().clone();
    let Some(sender) = admitted(&headers) else {
        return cookies;
    };
    let Some(body) = body(request).await else {
        return cookies;
    };
    let path = body.get("p").and_then(Value::as_str);
    let Some(page) = visit_key(Some(&sender.host), &beacon.base, path) else {
        return cookies;
    };
    // An IPv6 home is one reader, whatever address in it is used.
    let reader = limiter_key(&ip);
    let allowed = beacon
        .rum
        .allow_beacon(&format!("pv {reader}"), PER_MINUTE, now_ms());
    // ⛔ The flush of `RumStore` also makes the limiter forget its addresses. Its timer starts with the first `record`, so an empty one
    // starts it here.
    beacon.rum.record("", "", &[]);
    if !allowed {
        return cookies;
    }
    // ⛔ eno's own operators do not count, and the account is read only on the apex and www.
    if is_canonical_eno_host(Some(&sender.host)) {
        let told = beacon.who.admin_by_claims(&cx, &headers, &ip).await;
        cookies = told.cookies;
        if told.admin {
            return cookies;
        }
    }
    beacon
        .visits
        .record_visit(&page, &reader, &sender.ua, now_ms());
    // Its own half hour: somebody who saw the page and then comes from an email is still one click of that email.
    if body.get("r").and_then(Value::as_str) == Some(MAIL_REF) {
        let mail = format!("{page}{MAIL_MARK}");
        beacon
            .visits
            .record_visit(&mail, &reader, &sender.ua, now_ms());
    }
    cookies
}

#[cfg(test)]
#[path = "page_visits_tests.rs"]
mod tests;
