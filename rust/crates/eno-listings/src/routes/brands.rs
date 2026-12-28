//! `src/app/api/brands/route.ts`; unit `area:brands#1`, note `area-brands-1.md`.
//!
//! The brand directory: with `category` the brands that have live listings there (`all`: anywhere), without it the catalogue.

#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, collections::HashMap};

use axum::{
    Extension, Router,
    extract::{RawQuery, State},
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::{brand_icons::brand_icon_path, brand_normalize::normalize_brand};
use eno_core::{
    cx::Cx,
    edition_scope::{EditionScope, ListingScope, ScopeError},
};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, Json, only_get};
use js_compat::{
    number,
    order::{Collation, LocaleOrder},
    text::trim,
    url::Query,
};
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder};

const CACHE: &str = "public, max-age=60, s-maxage=300, stale-while-revalidate=900";

/// `scope` is the process's one [`EditionScope`]; [`Cx`] has no place for it.
///
/// ⛔ Mount it only once `eno_base::brand_icons::icon_path_for_slug` has its body: without the drawings it panics for every brand with
/// an `iconSlug` and no logo of its own.
pub fn routes(scope: EditionScope) -> Router<Cx> {
    Router::new()
        .route("/api/brands", only_get(get))
        .layer(Extension(scope))
}

/// Why a catalogue read failed, for the log. All of them are the one 500 of `route()`.
pub(crate) struct Failed(pub(crate) String);

impl From<sqlx::Error> for Failed {
    fn from(error: sqlx::Error) -> Self {
        Self(DbError::from(error).to_string())
    }
}

impl From<ScopeError> for Failed {
    fn from(error: ScopeError) -> Self {
        Self(error.to_string())
    }
}

/// The collation tables, which `js_compat` tests to be there.
pub(crate) fn locale_order() -> Result<LocaleOrder, Failed> {
    LocaleOrder::new(Collation::Default).ok_or_else(|| Failed("no collation tables".to_owned()))
}

/// The answer of a catalogue read, with its `Cache-Control`, or `{"error":"internal_error"}` without one.
pub(crate) fn answer<T: Serialize>(
    path: &str,
    cache: &'static str,
    read: Result<T, Failed>,
) -> Response {
    match read {
        Ok(body) => ([(header::CACHE_CONTROL, cache)], Json(body)).into_response(),
        Err(Failed(error)) => {
            tracing::error!(op = "route.unhandled", path, %error, "a request failed");
            ApiError::internal().into_response()
        }
    }
}

/// `new URL(req.url).searchParams`. The `?` is put back because `URLSearchParams` drops one, and the URL's own is gone.
pub(crate) fn params(query: Option<&str>) -> Query {
    Query::parse(&format!("?{}", query.unwrap_or_default()))
}

/// `get(name)?.trim()`, where the empty text counts as absent.
pub(crate) fn trimmed<'a>(query: &'a Query, name: &str) -> Option<&'a str> {
    query.get(name).map(trim).filter(|value| !value.is_empty())
}

/// What `scopedListingWhere` adds, onto a `WHERE` that has a first condition. Both columns are never NULL.
pub(crate) fn push_scope(sql: &mut QueryBuilder<Postgres>, scope: &ListingScope) {
    if let Some(sellers) = &scope.seller {
        if let Some(only) = &sellers.r#in {
            sql.push(r#" AND "sellerId" = ANY("#)
                .push_bind(only.clone())
                .push(")");
        }
        if let Some(hidden) = &sellers.not_in {
            sql.push(r#" AND "sellerId" <> ALL("#)
                .push_bind(hidden.clone())
                .push(")");
        }
    }
    if let Some(category) = &scope.category_not {
        sql.push(r#" AND "categoryId" <> "#)
            .push_bind(category.clone());
    }
}

/// `Math.min(Math.max(Number(limit) || 60, 1), 200)`. Prisma and `slice` both cut a fraction off (decision 62).
fn brand_limit(raw: Option<&str>) -> usize {
    let asked = raw.map_or(0.0, number::from_text);
    let asked = if asked == 0.0 || asked.is_nan() {
        60.0
    } else {
        asked
    };
    asked.clamp(1.0, 200.0) as usize
}

#[derive(Serialize)]
struct Brands {
    brands: Vec<Brand>,
}

#[derive(Serialize)]
struct Brand {
    slug: String,
    name: String,
    count: i64,
    #[serde(rename = "iconPath")]
    icon_path: Option<String>,
}

/// slug, name, iconSlug, logoPath.
type Row = (String, String, Option<String>, Option<String>);

fn brand((slug, name, icon_slug, logo_path): Row, count: i64) -> Brand {
    let icon_path =
        brand_icon_path(logo_path.as_deref(), icon_slug.as_deref()).map(Cow::into_owned);
    Brand {
        slug,
        name,
        count,
        icon_path,
    }
}

/// The rail: the brands of the live rows. `category` `all` ranks by count, a category by demand first.
async fn live(
    db: &Db,
    scope: &EditionScope,
    query: &Query,
    category: &str,
    limit: usize,
) -> Result<Vec<Brand>, Failed> {
    let all = category == "all";
    let filter = scope.scoped_listing(None, false).await?;
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT "brandSlug", count(*), coalesce(sum(views), 0), coalesce(sum("contactCount"), 0) FROM "Listing" WHERE verified = true AND status = 'active' AND "brandSlug" IS NOT NULL"#,
    );
    if !all {
        sql.push(r#" AND "categoryId" IN (SELECT id FROM "Category" WHERE slug = "#)
            .push_bind(category.to_owned())
            .push(")");
        if let Some(sub) = trimmed(query, "subcategory").filter(|sub| *sub != "all") {
            sql.push(r#" AND "subcategorySlug" = "#)
                .push_bind(sub.to_owned());
        }
    }
    if let Some(seller) = trimmed(query, "seller") {
        sql.push(r#" AND "sellerId" = "#)
            .push_bind(seller.to_owned());
    }
    push_scope(&mut sql, &filter);
    sql.push(r#" GROUP BY "brandSlug""#);
    let groups: Vec<(String, i64, i64, i64)> = sql.build_query_as().fetch_all(db).await?;
    // slug -> (count, demand). The empty slug counts as none.
    let stat: HashMap<String, (i64, i64)> = groups
        .into_iter()
        .filter(|(slug, ..)| !slug.is_empty())
        .map(|(slug, count, views, contacts)| (slug, (count, views + 5 * contacts)))
        .collect();
    if stat.is_empty() {
        return Ok(Vec::new());
    }
    let slugs: Vec<&str> = stat.keys().map(String::as_str).collect();
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT slug, name, "iconSlug", "logoPath" FROM "Brand" WHERE status = 'active' AND slug = ANY($1) ORDER BY id"#,
    )
    .bind(slugs)
    .fetch_all(db)
    .await?;
    let order = locale_order()?;
    let mut rows: Vec<(Row, i64, i64)> = rows
        .into_iter()
        .map(|row| {
            let (count, demand) = stat.get(&row.0).copied().unwrap_or_default();
            (row, count, if all { 0 } else { demand })
        })
        .collect();
    rows.sort_by(|(a, a_count, a_demand), (b, b_count, b_demand)| {
        b_demand
            .cmp(a_demand)
            .then_with(|| b_count.cmp(a_count))
            .then_with(|| order.compare(&a.1, &b.1))
    });
    let rows = rows.into_iter().take(limit);
    Ok(rows.map(|(row, count, _)| brand(row, count)).collect())
}

/// A [`Row`] and its `listingCount`.
type Counted = (String, String, Option<String>, Option<String>, i32);

/// Every active brand, the most listed by the stored counter first.
async fn catalogue(db: &Db, q: &str, limit: usize) -> Result<Vec<Brand>, Failed> {
    // `q` is only a to z and digits, so it holds no wildcard.
    let rows: Vec<Counted> = sqlx::query_as(
        r#"SELECT slug, name, "iconSlug", "logoPath", "listingCount" FROM "Brand"
           WHERE status = 'active' AND ($1 = '' OR normalized LIKE '%' || $1 || '%')
           ORDER BY "listingCount" DESC, name ASC, id LIMIT $2"#,
    )
    .bind(q)
    .bind(limit as i64)
    .fetch_all(db)
    .await?;
    let brands = rows
        .into_iter()
        .map(|(slug, name, icon, logo, count)| brand((slug, name, icon, logo), count.into()));
    Ok(brands.collect())
}

async fn read(db: &Db, scope: &EditionScope, query: Option<&str>) -> Result<Brands, Failed> {
    let query = params(query);
    let limit = brand_limit(query.get("limit"));
    let brands = match trimmed(&query, "category") {
        Some(category) => live(db, scope, &query, category, limit).await?,
        None => {
            let q = normalize_brand(query.get("q").unwrap_or_default());
            catalogue(db, &q, limit).await?
        }
    };
    Ok(Brands { brands })
}

async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<EditionScope>,
    RawQuery(query): RawQuery,
) -> Response {
    answer(
        "/api/brands",
        CACHE,
        read(&cx.db, &scope, query.as_deref()).await,
    )
}

#[cfg(test)]
#[path = "brands_tests.rs"]
pub(crate) mod tests;
