//! `src/app/api/home/cards/route.ts`; unit `area:home#1`, note `area-home-1.md`.
//!
//! `GET /api/home/cards?rail=businesses&ids=a,b,c&lang=ko`: the cards of the home page's rail that its first paint does not draw. The
//! language comes from the URL alone, never a cookie: the answer is marked public and keyed by the URL.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Extension, Router,
    extract::{RawQuery, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use eno_ai::translate::localize_listing_titles;
use eno_base::{edition::EditionConfig, i18n_langs::site_lang_param};
use eno_core::{
    cx::{Config, Cx},
    edition_scope::{EditionScope, RequestMemo},
};
use eno_db::Db;
use eno_guard::{ApiError, ClientIp, Json, Limit, RateLimiter, enforce, only_get};
use js_compat::{text::trim, url::Query};
use serde::Serialize;
use serde_json::Value;

use crate::business_rail::business_rail_cards;

/// The most ids one ask may carry; a home rail holds at most 12.
const MAX_IDS: usize = 16;
const LIMIT: Limit = Limit {
    bucket: "home-cards",
    max: 300,
    window_sec: 60,
    strict: false,
};
const CACHE: &str = "public, max-age=120, s-maxage=300, stale-while-revalidate=900";

/// The one [`EditionScope`] of the route, made on the first read: [`Cx`] has no place for it.
type Scope = Arc<OnceLock<EditionScope>>;

pub fn routes() -> Router<Cx> {
    Router::new()
        .route("/api/home/cards", only_get(get))
        .layer(Extension(Scope::default()))
}

async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<Scope>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
) -> Response {
    serve(&cx.db, &ip, query.as_deref(), |ids, lang| {
        cards(&cx.db, &cx.config, &scope, ids, lang)
    })
    .await
}

#[derive(Serialize)]
struct HomeCards {
    cards: Vec<Value>,
}

/// The route around its one read: the limit, the parameters, the answer. `read` gets the ids and the site language.
async fn serve<F>(
    limiter: &impl RateLimiter,
    ip: &str,
    query: Option<&str>,
    read: impl FnOnce(Vec<String>, Option<&'static str>) -> F,
) -> Response
where
    F: Future<Output = Result<Vec<Value>, String>>,
{
    // Before any parameter is looked at: a bad ask counts too.
    if let Err(refused) = enforce(limiter, &LIMIT, ip).await {
        return refused.into_response();
    }
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let query = query.map_or_else(Query::default, |q| Query::parse(&format!("?{q}")));
    if query.get("rail") != Some("businesses") {
        return ApiError::bad_request().into_response();
    }
    let ids = parse_ids(query.get("ids").unwrap_or_default());
    let lang = site_lang_param(query.get("lang")).map(|lang| lang.as_str());
    match read(ids, lang).await {
        Ok(cards) => {
            let cache = [(header::CACHE_CONTROL, HeaderValue::from_static(CACHE))];
            (cache, Json(HomeCards { cards })).into_response()
        }
        Err(error) => {
            tracing::error!(%error, "home/cards: the cards could not be read");
            ApiError::internal().into_response()
        }
    }
}

/// Trimmed, junk dropped (`^[\w-]{1,64}$`, ASCII), repeats dropped, then the first [`MAX_IDS`].
fn parse_ids(raw: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in raw.split(',').map(trim) {
        let shaped = (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if shaped && !ids.iter().any(|seen| seen == id) {
            ids.push(id.to_owned());
            if ids.len() == MAX_IDS {
                break;
            }
        }
    }
    ids
}

/// `localizeListingTitles(await businessRailCards(ids), lang)`. Without ids nothing is read, not even the scope.
async fn cards(
    db: &Db,
    config: &Config,
    scope: &OnceLock<EditionScope>,
    ids: Vec<String>,
    lang: Option<&'static str>,
) -> Result<Vec<Value>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let scope = match scope.get() {
        Some(scope) => scope,
        None => {
            let edition = EditionConfig::from_env(|name| config.get(name).map(str::to_owned))?;
            scope.get_or_init(|| EditionScope::new(db.clone(), &edition))
        }
    };
    let cards = business_rail_cards(db, scope, Some(&RequestMemo::new()), &ids)
        .await
        .map_err(|error| error.to_string())?;
    let cards = cards
        .into_iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    Ok(localize_listing_titles(db, cards, lang).await)
}

#[cfg(test)]
#[path = "home_cards_tests.rs"]
mod tests;
