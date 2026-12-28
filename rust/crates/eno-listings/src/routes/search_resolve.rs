//! `src/app/api/search/resolve/route.ts`; unit `area:search#1`, note `area-search-1.md`.
//!
//! Does a typed query name a brand and/or a model? A refused caller gets `{"brand":null}` with status 200.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Extension, Router,
    extract::{RawQuery, State},
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::edition::EditionConfig;
use eno_base::fold::fold;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_core::brand::{category_has_brand, match_brand};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo};
use eno_db::sqlx::{Postgres, QueryBuilder};
use eno_db::{DbError, Window};
use eno_guard::{ApiError, ClientIp, JSON_CONTENT_TYPE, bare_500, only_get};
use indexmap::IndexMap;
use js_compat::{
    json,
    text::{is_space, trim, utf16_len},
    url::Query,
};
use serde::Serialize;

use crate::brand_category::dominant_category;
use crate::search_suggest_suggest_entities::live_with;

const CACHE: &str = "public, max-age=120, stale-while-revalidate=600";

/// The one [`EditionScope`] of a route, made on the first request: [`Cx`] has no place for it.
pub(crate) type Scope = Arc<OnceLock<EditionScope>>;

pub(crate) fn scope_of<'a>(cx: &Cx, scope: &'a Scope) -> Result<&'a EditionScope, Error> {
    if let Some(scope) = scope.get() {
        return Ok(scope);
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(scope.get_or_init(|| EditionScope::new(cx.db.clone(), &edition)))
}

/// `scopedListingWhere`'s part.
pub(crate) async fn listing_scope(
    cx: &Cx,
    scope: &Scope,
    memo: &RequestMemo,
) -> Result<ListingScope, Error> {
    scope_of(cx, scope)?
        .scoped_listing(Some(memo), false)
        .await
        .map_err(|error| Error::Other(error.to_string()))
}

/// `NextResponse.json`, with its `Cache-Control` when it has one.
pub(crate) fn answer<T: Serialize>(body: &T, cache: Option<&'static str>) -> Response {
    match json::stringify(body) {
        Ok(body) => {
            let mut response = ([(header::CONTENT_TYPE, JSON_CONTENT_TYPE)], body).into_response();
            if let Some(cache) = cache {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static(cache),
                );
            }
            response
        }
        Err(error) => {
            tracing::error!(%error, "an answer was not written");
            bare_500()
        }
    }
}

pub fn routes() -> Router<Cx> {
    Router::new()
        .route("/api/search/resolve", only_get(get))
        .layer(Extension(Scope::default()))
}

#[derive(Serialize)]
struct Nothing {
    brand: Option<String>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Found {
    brand: String,
    model: Option<String>,
    category: Option<String>,
}

pub(crate) async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<Scope>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
) -> Response {
    match resolve(&cx, &scope, &ip, query.as_deref()).await {
        Ok(Some(found)) => answer(&found, Some(CACHE)),
        Ok(None) => answer(&Nothing { brand: None }, Some(CACHE)),
        Err(error) => ApiError::from(error).into_response(),
    }
}

async fn resolve(
    cx: &Cx,
    scope: &Scope,
    ip: &str,
    query: Option<&str>,
) -> Result<Option<Found>, Error> {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let query = query.map_or_else(Query::default, |q| Query::parse(&format!("?{q}")));
    let q = trim(query.get("q").unwrap_or(""));
    // A brand or model is a few words. This stands before the limiter, so a sentence costs no count.
    let words = q.split(is_space).filter(|w| !w.is_empty()).count();
    if utf16_len(q) < 2 || utf16_len(q) > 40 || words > 5 {
        return Ok(None);
    }
    let limit = cx
        .db
        .rate_limit("search-resolve", ip, 120, Window::minutes(1))
        .await;
    if !limit.success {
        return Ok(None);
    }

    let folded = fold(q);
    let tokens: Vec<&str> = folded.split(' ').filter(|t| !t.is_empty()).collect();
    let mut brand = None;
    let mut used = 0;
    for take in [2, 1] {
        let Some(first) = tokens.get(..take) else {
            continue;
        };
        if let Some(found) = match_brand(&cx.db, &first.join(" "), 0).await? {
            (brand, used) = (Some(found), take);
            break;
        }
    }

    // Words of one letter are dropped, so that a stray "4" cannot widen the match.
    let rest: Vec<&str> = tokens
        .iter()
        .skip(used)
        .copied()
        .filter(|t| utf16_len(t) >= 2)
        .collect();
    // Postgres refuses a NUL: a 500 in TypeScript (DECISIONS-2 27).
    if rest.iter().any(|t| t.contains('\0')) {
        return Ok(None);
    }
    let memo = RequestMemo::new();
    if !rest.is_empty()
        && let Some(found) = best_model_match(cx, scope, &memo, &rest, brand.as_deref()).await?
    {
        return Ok(Some(found));
    }

    if let Some(brand) = brand
        && let Some(found) = open_brand(cx, scope, &memo, brand).await?
    {
        return Ok(Some(found));
    }

    // The whole query as a misspelled brand, only now, so a real word cannot be pulled onto one.
    match match_brand(&cx.db, q, 2).await? {
        Some(fuzzy) => open_brand(cx, scope, &memo, fuzzy).await,
        None => Ok(None),
    }
}

async fn open_brand(
    cx: &Cx,
    scope: &Scope,
    memo: &RequestMemo,
    brand: String,
) -> Result<Option<Found>, Error> {
    let scope = listing_scope(cx, scope, memo).await?;
    let category = dominant_category(&cx.db, &scope, &brand).await?;
    Ok(category
        .filter(|c| category_has_brand(Some(c)))
        .map(|category| Found {
            brand,
            model: None,
            category: Some(category),
        }))
}

#[derive(eno_db::sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ModelRow {
    model: Option<String>,
    brand_slug: Option<String>,
    views: i32,
    contact_count: i32,
    category: String,
}

async fn best_model_match(
    cx: &Cx,
    scope: &Scope,
    memo: &RequestMemo,
    tokens: &[&str],
    brand: Option<&str>,
) -> Result<Option<Found>, Error> {
    let of_brand = match brand {
        Some(brand) => Test::Equals(Scalar::Text(brand.to_owned())),
        None => Test::NotNull,
    };
    let mut tests = vec![ListingWhere::Is(Column::BrandSlug, of_brand)];
    tests.extend(tokens.iter().map(|t| {
        let text = (*t).to_owned();
        let any_case = true;
        ListingWhere::Is(Column::Model, Test::Contains { text, any_case })
    }));
    let filter = listing_scope(cx, scope, memo)
        .await?
        .and_onto(live_with(tests));
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT l.model, l."brandSlug", l.views, l."contactCount", c.slug AS category FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE "#,
    );
    filter.push_sql(&mut q, "l");
    q.push(" ORDER BY l.id LIMIT 120");
    let rows: Vec<ModelRow> = q
        .build_query_as()
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
    Ok(best_model(rows, tokens))
}

struct Group {
    brand: String,
    model: String,
    categories: IndexMap<String, u32>,
    rows: u32,
    demand: f64,
}

/// Exact over prefix over substring over words, then the closest length, then demand.
fn best_model(rows: Vec<ModelRow>, tokens: &[&str]) -> Option<Found> {
    let wanted = tokens.join(" ");
    let mut groups: IndexMap<String, Group> = IndexMap::new();
    for row in rows {
        let (Some(model), Some(brand)) = (row.model, row.brand_slug) else {
            continue;
        };
        if model.is_empty() || brand.is_empty() {
            continue;
        }
        let group = groups
            .entry(format!("{brand}|{model}"))
            .or_insert_with(|| Group {
                brand,
                model,
                categories: IndexMap::new(),
                rows: 0,
                demand: 0.0,
            });
        group.rows += 1;
        group.demand += f64::from(row.views) + 5.0 * f64::from(row.contact_count);
        if !row.category.is_empty() {
            *group.categories.entry(row.category).or_insert(0) += 1;
        }
    }
    let length = |s: &str| utf16_len(s) as f64;
    let mut scored: Vec<(f64, Group)> = groups
        .into_values()
        .map(|g| {
            let model = fold(&g.model);
            let mut s: f64 = if model == wanted {
                100.0
            } else if model.starts_with(&wanted) {
                60.0
            } else if model.contains(&wanted) {
                40.0
            } else {
                20.0
            };
            s -= (length(&model) - length(&wanted)).abs() * 0.5;
            s += g.demand.min(100.0) * 0.05 + f64::from(g.rows.min(20)) * 0.2;
            (s, g)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (_, best) = scored.into_iter().next()?;
    let mut categories: Vec<(String, u32)> = best.categories.into_iter().collect();
    categories.sort_by_key(|c| std::cmp::Reverse(c.1));
    Some(Found {
        brand: best.brand,
        model: Some(best.model),
        category: categories.into_iter().next().map(|c| c.0),
    })
}

#[cfg(test)]
#[path = "search_resolve_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
