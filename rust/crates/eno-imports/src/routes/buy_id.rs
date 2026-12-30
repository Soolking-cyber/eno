//! `src/app/api/buy/[id]/route.ts`; unit `area:buy#1`, note `area-buy-1.md`.
//!
//! "Buy at <shop>": counts the tap, then sends the shopper to the shop through the listing's AccessTrade link. The customer's own click is
//! what earns the commission.
//!
//! ⛔ Not an open redirect: the destination is only ever a ticket of the fixed list, or the stored link of a live listing of a pinned shop
//! (`partner_buy_url_of`). Anything else goes to the listing's own page, which says what happened to it.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Extension, Router,
    extract::{Path, RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    bot_ua::is_bot_request,
    consent_value::is_production_eno_host,
    edition::Edition,
    eno_run_partners::ENO_RUN_PARTNERS,
    log::{ErrorInfo, log_error},
    signup_prompt::vn_day,
};
use eno_core::{
    cx::{Config, Cx, Error},
    edition_scope::EditionScope,
    rum_store::{RumOp, RumStore, limiter_key},
};
use eno_guard::{ClientIp, bare_500, only_get};
use eno_listings::{
    guide_tickets::ticket_by_key,
    partner_buy::{lacks_its_link, partner_buy_row, partner_buy_url_of},
    shop_buy_link::{BuyPlace, buy_place_of, with_sub_ids},
};
use js_compat::url::Query;
use serde_json::{Map, Value};

use crate::accesstrade_crawl_feed::tracking_link;

const PER_MINUTE: u32 = 30;

/// The answer of [`Who`].
#[derive(Debug, Default)]
pub struct Told {
    pub admin: bool,
    /// To set with the redirect: asking may refresh or end a session.
    pub cookies: Vec<HeaderValue>,
}

/// `isCurrentUserAdminByClaims` of `lib/admin.ts`, whose Rust twin does not take a request yet. It answers "no" where TypeScript catches an
/// error, and writes down a session it sees for the first time. `ip`: the visitor's address, or a word where nobody knows it.
pub trait Who: Clone + Send + Sync + 'static {
    fn admin_by_claims(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told> + Send;
}

/// `scope` and `rum` are the process's one of each. Taps count only where `NODE_ENV` is `production`.
/// ⛔ Where the link cannot be read the request goes on `to_next`, before it is counted: a shopper without the link earns no commission.
pub fn routes<W: Who>(
    who: W,
    scope: EditionScope,
    rum: RumStore,
    config: &Config,
    to_next: fn() -> Response,
) -> Router<Cx> {
    let production = config.get("NODE_ENV") == Some("production");
    let get = move |State(cx): State<Cx>,
                    Extension(ClientIp(ip)): Extension<ClientIp>,
                    Path(id): Path<String>,
                    RawQuery(query): RawQuery,
                    method: Method,
                    headers: HeaderMap| {
        let db = cx.db.clone();
        let tap = Tap {
            who: who.clone(),
            cx,
            rum: rum.clone(),
            countable: production && method == Method::GET,
            headers,
            ip: ip.to_string(),
        };
        // `parse` drops one `?`; a second one belongs to the first name.
        let query = Query::parse(&format!("?{}", query.unwrap_or_default()));
        let from = buy_place_of(query.get("from"));
        let scope = scope.clone();
        async move {
            // Next counts a tap to its end when the shopper is gone already.
            let work = async move { Ok::<_, Error>(buy(tap, &scope, &id, from, to_next).await) };
            db.run_to_end(work).await.unwrap_or_else(|error| {
                lost(&error);
                bare_500()
            })
        }
    };
    Router::new().route("/api/buy/{id}", only_get(get))
}

/// One request, as far as counting asks about it.
struct Tap<W> {
    who: W,
    cx: Cx,
    rum: RumStore,
    /// A GET in production.
    countable: bool,
    headers: HeaderMap,
    ip: String,
}

impl<W: Who> Tap<W> {
    /// A tuning signal; AccessTrade's report is the money. Not counted: a crawler, a HEAD, a browser's prefetch, eno's own admins, another
    /// host, more than 30 a minute from one address. Such a tap is sent on all the same. Returns the cookies for the answer.
    async fn count(&self, from: BuyPlace, what: &str) -> Vec<HeaderValue> {
        let now = now_ms();
        let host = self.headers.get(header::HOST);
        if !self.countable
            || !is_production_eno_host(host.and_then(|host| host.to_str().ok()))
            || is_bot_request(&self.headers)
            || is_prefetch(&self.headers)
            || !self
                .rum
                .allow_beacon(&format!("buy:{}", limiter_key(&self.ip)), PER_MINUTE, now)
        {
            return Vec::new();
        }
        let told = self
            .who
            .admin_by_claims(&self.cx, &self.headers, &self.ip)
            .await;
        if !told.admin {
            let op = RumOp {
                family: "buy".to_owned(),
                dims: format!("{}|{what}", from.as_str()),
                bucket: 0,
                delta: 1,
                day: None,
            };
            self.rum
                .record(&vn_day(now_ms()), Edition::Marketplace.as_str(), &[op]);
        }
        told.cookies
    }
}

/// `/prefetch|prerender/i` over `Sec-Purpose` and `Purpose`.
fn is_prefetch(headers: &HeaderMap) -> bool {
    ["sec-purpose", "purpose"]
        .into_iter()
        .flat_map(|name| headers.get_all(name))
        .any(|value| {
            let value = String::from_utf8_lossy(value.as_bytes()).to_ascii_lowercase();
            value.contains("prefetch") || value.contains("prerender")
        })
}

fn now_ms() -> i64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
}

/// `/^[a-z0-9]{10,40}$/i`
fn is_listing_id(id: &str) -> bool {
    (10..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The count's label: the pinned shop's name, never a stored text.
fn shop_of(seller_id: &str) -> &'static str {
    let shop = ENO_RUN_PARTNERS.iter().find(|p| p.seller_id == seller_id);
    shop.map_or("other", |p| p.name)
}

fn go(location: &str, cookies: Vec<HeaderValue>) -> Response {
    let Ok(location) = HeaderValue::try_from(location) else {
        return bare_500();
    };
    let headers: [(HeaderName, HeaderValue); 4] = [
        (
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ),
        (
            HeaderName::from_static("x-robots-tag"),
            HeaderValue::from_static("noindex, nofollow"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ),
        (header::LOCATION, location),
    ];
    let mut response = (StatusCode::FOUND, headers).into_response();
    for cookie in cookies {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

fn lost(error: &dyn std::fmt::Display) {
    let mut ctx = Map::new();
    ctx.insert("op".to_owned(), Value::from("buy.redirect"));
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    log_error(error, ctx);
}

async fn buy<W: Who>(
    tap: Tap<W>,
    scope: &EditionScope,
    id: &str,
    from: BuyPlace,
    to_next: fn() -> Response,
) -> Response {
    if let Some(ticket) = ticket_by_key(id) {
        let cookies = tap.count(from, ticket.key).await;
        let link = tracking_link(ticket.campaign_id, ticket.page).map_err(|e| e.to_string());
        let link =
            link.and_then(|link| with_sub_ids(&link, ticket.key, from).map_err(|e| e.to_string()));
        return match link {
            Ok(link) => go(&link, cookies),
            Err(error) => {
                lost(&error);
                bare_500()
            }
        };
    }
    if !is_listing_id(id) {
        return go("/", Vec::new());
    }
    let own_page = format!("/listings/{id}");
    let row = match partner_buy_row(&tap.cx.db, scope, id).await {
        Ok(row) => row,
        Err(error) => {
            lost(&error);
            return to_next();
        }
    };
    if row.as_ref().is_some_and(lacks_its_link) {
        return to_next();
    }
    let (Some(url), Some(row)) = (partner_buy_url_of(row.as_ref()), row) else {
        return go(&own_page, Vec::new());
    };
    let cookies = tap.count(from, shop_of(&row.seller_id)).await;
    match with_sub_ids(&url, id, from) {
        Ok(link) => go(&link, cookies),
        Err(error) => {
            lost(&error);
            go(&own_page, cookies)
        }
    }
}

#[cfg(test)]
#[path = "buy_id_tests.rs"]
mod tests;
