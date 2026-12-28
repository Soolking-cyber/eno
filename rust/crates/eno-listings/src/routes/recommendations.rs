//! `src/app/api/recommendations/route.ts`; unit `area:recommendations#1`, note `area-recommendations-1.md`.
//!
//! The "For You" rail: cards that fit what the caller looked at (`cats`, `brands`, `terms`), else Trending. A refused caller gets the
//! rail's own empty answer, not the error envelope.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Extension, Router,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ai::translate::localize_listing_titles;
use eno_base::edition::EditionConfig;
use eno_base::eno_run_sellers::ENO_RUN_SELLER_IDS;
use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test};
use eno_core::cx::Cx;
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::{Db, Window};
use eno_guard::{ClientIp, bare_500, only_get};
use js_compat::{
    json,
    text::trim,
    url::{Query, decode_component},
};
use serde::Serialize;
use serde_json::Value;

use crate::trending_rail::{HOME_TRENDING_TAKE, diverse_rail_listings, trending_rail_listings};

/// The personalized rail chooses its cards from this many.
const PERSONAL_POOL: usize = 48;
/// How many items of `cats`, `brands` and `terms` count.
const SPLIT: usize = 6;
const LIMIT_NAME: &str = "recommendations";
const PER_MINUTE: i32 = 60;

/// The one [`EditionScope`] of the route, made on the first request: [`Cx`] has no place for it.
type Scope = Arc<OnceLock<EditionScope>>;

pub fn routes() -> Router<Cx> {
    Router::new()
        .route("/api/recommendations", only_get(get))
        .layer(Extension(Scope::default()))
}

async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<Scope>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    serve(&Site { cx, scope }, &ip, query.as_deref(), &headers).await
}

/// What the route asks of other units; the tests stand in for them.
trait Units: Sync {
    /// False when this address has used up its minute. A limiter that cannot be asked lets the request through.
    fn within_limit(&self, ip: &str) -> impl Future<Output = bool> + Send;
    /// `scopedListingWhere`.
    fn scoped(
        &self,
        base: ListingWhere,
    ) -> impl Future<Output = Result<ListingWhere, String>> + Send;
    /// `diverseRailListings`.
    fn diverse(
        &self,
        r#where: &ListingWhere,
        order: &[ListingOrder],
        pool: usize,
        take: usize,
    ) -> impl Future<Output = Result<Value, String>> + Send;
    /// `trendingRailListings()`.
    fn trending(&self) -> impl Future<Output = Result<Value, String>> + Send;
    /// `localizeListingTitles`.
    fn localize(
        &self,
        rows: Vec<Value>,
        lang: Option<&str>,
    ) -> impl Future<Output = Vec<Value>> + Send;
}

struct Site {
    cx: Cx,
    scope: Scope,
}

impl Units for Site {
    async fn within_limit(&self, ip: &str) -> bool {
        within_limit(&self.cx.db, ip).await
    }

    async fn scoped(&self, base: ListingWhere) -> Result<ListingWhere, String> {
        let scope = match self.scope.get() {
            Some(scope) => scope,
            None => {
                let edition =
                    EditionConfig::from_env(|name| self.cx.config.get(name).map(str::to_owned))?;
                self.scope
                    .get_or_init(|| EditionScope::new(self.cx.db.clone(), &edition))
            }
        };
        let filter = scope
            .scoped_listing(Some(&RequestMemo::new()), false)
            .await
            .map_err(|error| error.to_string())?;
        Ok(filter.and_onto(base))
    }

    async fn diverse(
        &self,
        r#where: &ListingWhere,
        order: &[ListingOrder],
        pool: usize,
        take: usize,
    ) -> Result<Value, String> {
        diverse_rail_listings(&self.cx, r#where, order, pool, take, None)
            .await
            .map_err(|error| error.to_string())
    }

    async fn trending(&self) -> Result<Value, String> {
        trending_rail_listings(&self.cx, None)
            .await
            .map_err(|error| error.to_string())
    }

    async fn localize(&self, rows: Vec<Value>, lang: Option<&str>) -> Vec<Value> {
        localize_listing_titles(&self.cx.db, rows, lang).await
    }
}

async fn within_limit(db: &Db, ip: &str) -> bool {
    db.rate_limit(LIMIT_NAME, ip, PER_MINUTE, Window::minutes(1))
        .await
        .success
}

#[derive(Serialize)]
struct Answer {
    listings: Vec<Value>,
    personalized: bool,
}

fn reply(status: StatusCode, answer: &Answer) -> Response {
    match json::stringify(answer) {
        Ok(body) => (
            status,
            [(header::CONTENT_TYPE, "application/json;charset=utf-8")],
            body,
        )
            .into_response(),
        Err(error) => {
            tracing::error!(%error, "recommendations: the answer could not be written");
            bare_500()
        }
    }
}

async fn serve<U: Units>(
    units: &U,
    ip: &str,
    query: Option<&str>,
    headers: &HeaderMap,
) -> Response {
    if !units.within_limit(ip).await {
        let refused = Answer {
            listings: Vec::new(),
            personalized: false,
        };
        return reply(StatusCode::TOO_MANY_REQUESTS, &refused);
    }
    match recommend(units, query, lang_cookie(headers).as_deref()).await {
        Ok(answer) => {
            let mut response = reply(StatusCode::OK, &answer);
            if response.status() == StatusCode::OK {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("private, max-age=30"),
                );
            }
            response
        }
        Err(error) => {
            tracing::error!(%error, "recommendations: the listings could not be read");
            bare_500()
        }
    }
}

async fn recommend<U: Units>(
    units: &U,
    query: Option<&str>,
    lang: Option<&str>,
) -> Result<Answer, String> {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let query = query.map_or_else(Query::default, |q| Query::parse(&format!("?{q}")));
    let cats = split_list(query.get("cats"));
    let brands = split_list(query.get("brands"));
    let terms = split_list(query.get("terms"));

    // Asked for every request, as TypeScript does: a scope that cannot be resolved refuses Trending too.
    let base = in_app_only(
        units
            .scoped(ListingWhere::And(vec![
                is(Column::Verified, Test::Equals(Scalar::Flag(true))),
                is(Column::Status, Test::Equals(text("active"))),
            ]))
            .await?,
    );

    // An item with a NUL is a signal that no row can match: Postgres refuses such text (decision 27).
    let mut personalized = !cats.is_empty() || !brands.is_empty();
    let cats = without_nul(cats);
    let brands = without_nul(brands);
    let mut or = Vec::new();
    if !cats.is_empty() {
        or.push(ListingWhere::CategorySlug(cats));
    }
    if !brands.is_empty() {
        let brands = brands.into_iter().map(Scalar::Text).collect();
        or.push(is(Column::BrandSlug, Test::In(brands)));
    }
    for term in terms {
        let needle = fold(&term);
        // JavaScript's `length`: UTF-16 units.
        if needle.encode_utf16().count() >= 2 {
            personalized = true;
            if needle.contains('\0') {
                continue;
            }
            let contains = Test::Contains {
                text: needle,
                any_case: false,
            };
            or.push(is(Column::SearchText, contains));
        }
    }

    let take = usize::try_from(HOME_TRENDING_TAKE).unwrap_or_default();
    let rows = if personalized && or.is_empty() {
        Vec::new()
    } else if personalized {
        let r#where = ListingWhere::And(vec![base, ListingWhere::Or(or)]);
        let order = [OrderColumn::RankScore, OrderColumn::Views, OrderColumn::Id].map(|column| {
            ListingOrder {
                column,
                descending: true,
            }
        });
        let rows = units.diverse(&r#where, &order, PERSONAL_POOL, take).await?;
        cards(rows)
    } else {
        let mut rows = cards(units.trending().await?);
        rows.truncate(take);
        rows
    };
    Ok(Answer {
        listings: units.localize(rows, lang).await,
        personalized,
    })
}

fn cards(rows: Value) -> Vec<Value> {
    match rows {
        Value::Array(rows) => rows,
        _ => Vec::new(),
    }
}

fn split_list(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split(',')
        .map(trim)
        .filter(|item| !item.is_empty())
        .take(SPLIT)
        .map(str::to_owned)
        .collect()
}

fn without_nul(mut items: Vec<String>) -> Vec<String> {
    items.retain(|item| !item.contains('\0'));
    items
}

fn text(value: &str) -> Scalar {
    Scalar::Text(value.to_owned())
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

/// `inAppOnly`: the caller's filter, and only listings dealt on eno.
fn in_app_only(r#where: ListingWhere) -> ListingWhere {
    let sellers = ENO_RUN_SELLER_IDS.iter().map(|id| text(id)).collect();
    ListingWhere::And(vec![
        r#where,
        ListingWhere::And(vec![
            ListingWhere::Or(vec![
                is(Column::AffiliateUrl, Test::Null),
                is(Column::AffiliateUrl, Test::Equals(text(""))),
            ]),
            is(Column::SellerId, Test::NotIn(sellers)),
        ]),
    ])
}

/// `req.cookies.get('lang')?.value` as `@edge-runtime/cookies` reads it: split on `; *`, the value percent-decoded, a value that does
/// not decode dropped, the last one wins, `true` for a name alone. The headers as Node gives them: a byte is a character, and repeated
/// ones are joined.
fn lang_cookie(headers: &HeaderMap) -> Option<String> {
    let cookies: Vec<String> = headers
        .get_all(header::COOKIE)
        .iter()
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    let mut found = None;
    for (at, pair) in cookies.join("; ").split(';').enumerate() {
        let pair = if at == 0 {
            pair
        } else {
            pair.trim_start_matches(' ')
        };
        match pair.split_once('=') {
            Some(("lang", value)) => found = decode_component(value).or(found),
            None if pair == "lang" => found = Some("true".to_owned()),
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests;
