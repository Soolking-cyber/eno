//! `src/app/md/home/route.ts`: `/` as Markdown. Unfiltered, llms.txt's bytes; with filters, the listings the grid would show, from
//! the feed, limited for each address. Next rewrites a `/` that asks for Markdown; only the spelling `/md/home` is held here.
#![warn(clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Extension, RawQuery, State},
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use eno_base::md_markdown_response::{markdown_response, site_origin};
use eno_browse::listings_feed_payload::{FeedBody, FeedPayloads, PayloadOptions};
use eno_core::{cx::Cx, edition_scope::RequestMemo};
use eno_db::Window;
use eno_guard::{ClientIp, only_get};
use eno_listings::semantic_rank::Engine;
use eno_listings::site_facts::SiteFactsCache;
use js_compat::url::Query;
use serde_json::Value;

use crate::home_md_listings::{
    HOME_MD_PAGE_SIZE, HomeView, card_listing, home_feed_params, home_md_page, is_teachers_view,
    render_home_listings, render_teachers_pointer, withheld_card,
};
use crate::llms_txt::{SiteCfg, llms_index_body};

const PER_IP_PER_MIN: i32 = 20;
const TOO_MANY: &str = "Too many requests right now. Wait a minute and try again.\n";
const UNAVAILABLE: &str = "The listings are unavailable right now. Try again shortly, or use https://eno.vn/api/agent-search?q=….\n";

struct Own<E: Engine> {
    feeds: FeedPayloads<E>,
    facts: SiteFactsCache,
}

/// A Markdown answer with another status.
fn status(code: StatusCode, body: &str) -> Response {
    let mut response = markdown_response(body);
    *response.status_mut() = code;
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

/// `feeds`: the public feed without paid ads.
pub fn routes<E: Engine>(feeds: FeedPayloads<E>, facts: SiteFactsCache) -> Router<Cx> {
    Router::new()
        .route("/md/home", only_get(get::<E>))
        .layer(Extension(Arc::new(Own { feeds, facts })))
}

async fn get<E: Engine>(
    State(cx): State<Cx>,
    Extension(own): Extension<Arc<Own<E>>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
) -> Response {
    let search = Query::parse(query.as_deref().unwrap_or_default());
    let origin = site_origin();
    let Some(mut params) = home_feed_params(&search) else {
        let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
        return markdown_response(llms_index_body(&site, &own.facts).await);
    };
    if is_teachers_view(&params) {
        return markdown_response(render_teachers_pointer(origin, &search));
    }
    let limit = cx
        .db
        .rate_limit("home-md-ip", &ip, PER_IP_PER_MIN, Window::minutes(1))
        .await;
    if !limit.success {
        return status(StatusCode::TOO_MANY_REQUESTS, TOO_MANY);
    }
    let page = home_md_page(&search);
    params.set("limit", &HOME_MD_PAGE_SIZE.to_string());
    params.set("offset", &((page - 1) * HOME_MD_PAGE_SIZE).to_string());
    params.set("facets", "0");
    // Never the paid ranking for an anonymous caller, and no ad.
    let options = PayloadOptions {
        no_ai: true,
        ads: false,
        no_commission: false,
    };
    let memo = RequestMemo::new();
    let payload = match own.feeds.build_feed_payload(&memo, &params, options).await {
        Ok(payload) => payload,
        Err(error) => {
            error.note();
            tracing::error!("[md/home] filtered listings failed");
            return status(StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE);
        }
    };
    let (cards, total) = match payload.body {
        FeedBody::Feed(feed) => {
            let cards = feed.listings.iter().map(serde_json::to_value);
            match cards.collect::<Result<Vec<Value>, _>>() {
                Ok(cards) => (cards, feed.total),
                Err(error) => {
                    tracing::error!(%error, "[md/home] filtered listings failed");
                    return status(StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE);
                }
            }
        }
        // No histogram is ever asked: it is not among the parameters.
        FeedBody::Histogram(prices) => (Vec::new(), prices.total),
    };
    let vietnamese = search.get("lang") == Some("vi");
    let listings: Vec<_> = cards
        .iter()
        .filter(|card| !withheld_card(card))
        .map(|card| card_listing(card, origin, vietnamese))
        .collect();
    // Paging follows the feed's own page, so a withheld row never ends it early.
    let more =
        i64::try_from(cards.len()) == Ok(HOME_MD_PAGE_SIZE) && page * HOME_MD_PAGE_SIZE < total;
    markdown_response(render_home_listings(&HomeView {
        origin,
        search: &search,
        page,
        total,
        listings: &listings,
        more,
    }))
}

#[cfg(test)]
#[path = "md_home_tests.rs"]
mod tests;
