//! `src/app/api/reach/listing-channels/route.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! What each public surface does with a listing, for Reach. ⛔ Off unless `REACH_LISTING_CHANNELS_EXPORT=1` and the token is set.
//! Listings of people (no affiliate link) in the sale categories, in any status, so that a sold one is still reported as such.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::future::Future;
use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::Response,
};
use eno_base::edition::{Edition, EditionConfig};
use eno_base::eno_run_sellers::is_shop_link_seller;
use eno_core::cx::Cx;
use eno_core::edition_scope::{EditionScope, ListingScope};
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbTime};
use eno_guard::{bare_500, only_get};
use eno_listings::product_feed::{feed_categories, row_loop};
use eno_listings::sitemap::submitted_listing_filter;
use eno_pages::indexnow_diff::as_snapshot;
use serde_json::Value;

use crate::listing_channels::{ChannelRow, ListingChannels, listing_channels, listing_public_url};
use crate::listing_channels_export::{ChannelQuery, build_body, parse_query};
use crate::routes::reach_outcomes::{gate, json_reply, query_of, refused};

const SCHEMA_HEADER: HeaderName = HeaderName::from_static("x-reach-listing-channels-schema");
/// The sitemap snapshot holds the addresses of eno.vn, whatever this service calls itself.
const SNAPSHOT_KEY: &str = "indexnow:v1:eno.vn";
const SNAPSHOT_ORIGIN: &str = "https://eno.vn";
/// The furthest a JavaScript date reaches.
const MAX_DATE_MS: f64 = 8.64e15;
/// `0001-01-01T00:00:00Z`: before it Prisma's query fails.
const FIRST_MS: f64 = -62_135_596_800_000.0;
/// `9999-12-31T23:59:59.999Z`: no row is later, so a later bind asks the same.
const LAST_MS: f64 = 253_402_300_799_999.0;

/// What other modules know: the feed, the sitemap and the product markup. The tests answer in their place.
pub(crate) trait Sources: Clone + Send + Sync + 'static {
    fn categories(&self) -> &'static [&'static str];
    /// Those of `ids` that the sitemap takes now. The error is for the log.
    fn submitted(
        &self,
        scope: &EditionScope,
        db: &Db,
        ids: &[String],
    ) -> impl Future<Output = Result<HashSet<String>, String>> + Send;
    fn channels(&self, row: &ChannelRow, origin: &str, now: i64) -> ListingChannels;
}

#[derive(Clone, Copy)]
pub(crate) struct Live;

impl Sources for Live {
    fn categories(&self) -> &'static [&'static str] {
        feed_categories(Edition::Marketplace)
    }

    async fn submitted(
        &self,
        scope: &EditionScope,
        db: &Db,
        ids: &[String],
    ) -> Result<HashSet<String>, String> {
        let filter = submitted_listing_filter(db, scope)
            .await
            .map_err(|e| e.to_string())?;
        let mut sql = QueryBuilder::new(r#"SELECT l.id FROM "Listing" l WHERE l.id = ANY("#);
        sql.push_bind(ids.to_vec()).push(") AND (");
        filter.push_sql(&mut sql);
        sql.push(")");
        let found: Vec<String> = sql
            .build_query_scalar()
            .fetch_all(db)
            .await
            .map_err(|e| e.to_string())?;
        Ok(found.into_iter().collect())
    }

    fn channels(&self, row: &ChannelRow, origin: &str, now: i64) -> ListingChannels {
        listing_channels(row, origin, now)
    }
}

/// The one scope of the router: it remembers the teachers' category.
pub(crate) struct Desks {
    edition: Result<EditionConfig, String>,
    scope: OnceLock<EditionScope>,
}

impl Desks {
    pub(crate) fn new(edition: Result<EditionConfig, String>) -> Self {
        Self {
            edition,
            scope: OnceLock::new(),
        }
    }

    /// From the real environment and not from `Config`, which drops empty values: an empty `HIDDEN_DESK_OWNER_EMAILS`
    /// must refuse, not fall back to the desk lists.
    pub(crate) fn from_env() -> Self {
        Self::new(EditionConfig::from_env(|name| std::env::var(name).ok()))
    }

    fn scope(&self, db: &Db) -> Result<&EditionScope, String> {
        let edition = self.edition.as_ref().map_err(Clone::clone)?;
        Ok(self
            .scope
            .get_or_init(|| EditionScope::new(db.clone(), edition)))
    }
}

pub fn routes() -> Router<Cx> {
    routes_with(Live)
}

pub(crate) fn routes_with<S: Sources>(sources: S) -> Router<Cx> {
    let desks = Arc::new(Desks::from_env());
    Router::new().route(
        "/api/reach/listing-channels",
        only_get(
            move |State(cx): State<Cx>, headers: HeaderMap, RawQuery(query): RawQuery| async move {
                let now = DbTime::now().millis();
                answer(&sources, &desks, &cx, &headers, query.as_deref(), now).await
            },
        ),
    )
}

pub(crate) async fn answer<S: Sources>(
    sources: &S,
    desks: &Desks,
    cx: &Cx,
    headers: &HeaderMap,
    query: Option<&str>,
    now: i64,
) -> Response {
    if let Err(refusal) = gate(&cx.config, headers, "REACH_LISTING_CHANNELS_EXPORT") {
        return refusal;
    }
    let query = query_of(query);
    let q = match parse_query(query.get("limit"), query.get("cursor"), query.get("since")) {
        Ok(q) => q,
        Err(code) => return refused(StatusCode::BAD_REQUEST, code),
    };
    let rows = match fetch_rows(sources, desks, cx, &q).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(%error, "reach/listing-channels failed");
            return bare_500();
        }
    };
    let origin = cx
        .config
        .get("NEXT_PUBLIC_APP_URL")
        .unwrap_or("https://eno.vn")
        .to_owned();
    let sources = sources.clone();
    let made = row_loop(move || {
        build_body(&rows, q.limit, now, |row| {
            sources.channels(row, &origin, now)
        })
    });
    let body = match made.await {
        Ok(body) => body,
        Err(error) => {
            tracing::error!(%error, "reach/listing-channels failed");
            return bare_500();
        }
    };
    let mut answer = json_reply(StatusCode::OK, &body);
    answer
        .headers_mut()
        .insert(SCHEMA_HEADER, HeaderValue::from_static(body.schema_version));
    answer
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    title: String,
    description: String,
    images: String,
    price: f64,
    currency: String,
    #[sqlx(rename = "priceUnit")]
    price_unit: Option<String>,
    #[sqlx(rename = "listingType")]
    listing_type: String,
    #[sqlx(rename = "subcategorySlug")]
    subcategory_slug: Option<String>,
    condition: Option<String>,
    status: String,
    verified: bool,
    #[sqlx(rename = "affiliateUrl")]
    affiliate_url: Option<String>,
    #[sqlx(rename = "sellerId")]
    seller_id: String,
    #[sqlx(rename = "updatedAt")]
    updated_at: DbTime,
    #[sqlx(rename = "postedAt")]
    posted_at: DbTime,
    category_slug: String,
    category_name: String,
}

/// `images` is JSON in a text column: the texts of a list, else nothing.
fn images_of(raw: &str) -> Vec<String> {
    match js_compat::json::parse(raw) {
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter_map(|item| match item {
                Value::String(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `new Date(ms)` as a bind.
fn moment(ms: f64) -> Result<DbTime, String> {
    Some(ms.trunc())
        .filter(|ms| (FIRST_MS..=MAX_DATE_MS).contains(ms))
        .and_then(|ms| DbTime::from_millis(ms.min(LAST_MS) as i64))
        .ok_or_else(|| "a time out of range".to_owned())
}

async fn page(
    db: &Db,
    scope: &ListingScope,
    categories: &[&str],
    q: &ChannelQuery,
) -> Result<Vec<Row>, String> {
    let mut sql: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"SELECT l.id, l.title, l.description, l.images, l.price, l.currency, l."priceUnit", l."listingType", l."subcategorySlug",
                  l.condition, l.status, l.verified, l."affiliateUrl", l."sellerId", l."updatedAt", l."postedAt",
                  c.slug AS category_slug, c.name AS category_name
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
            WHERE l."affiliateUrl" IS NULL AND l."listingType" = 'sell' AND c.slug = ANY("#,
    );
    let categories: Vec<String> = categories.iter().map(|&c| c.to_owned()).collect();
    sql.push_bind(categories).push(")");
    if let Some(seller) = &scope.seller {
        if let Some(ids) = &seller.r#in {
            sql.push(r#" AND l."sellerId" = ANY("#)
                .push_bind(ids.clone())
                .push(")");
        }
        if let Some(ids) = &seller.not_in {
            sql.push(r#" AND l."sellerId" <> ALL("#)
                .push_bind(ids.clone())
                .push(")");
        }
    }
    if let Some(teachers) = &scope.category_not {
        sql.push(r#" AND l."categoryId" <> "#)
            .push_bind(teachers.clone());
    }
    if let Some(since) = q.since {
        sql.push(r#" AND l."updatedAt" >= "#)
            .push_bind(moment(since)?);
    }
    if let Some((t, id)) = &q.cursor {
        let t = moment(*t)?;
        sql.push(r#" AND (l."updatedAt" > "#)
            .push_bind(t)
            .push(r#" OR (l."updatedAt" = "#)
            .push_bind(t)
            .push(" AND l.id > ")
            .push_bind(id.clone())
            .push("))");
    }
    // One more than the page says whether there is another.
    sql.push(r#" ORDER BY l."updatedAt" ASC, l.id ASC LIMIT "#)
        .push_bind(q.limit as i64 + 1);
    sql.build_query_as()
        .fetch_all(db)
        .await
        .map_err(|e| e.to_string())
}

pub(crate) async fn fetch_rows<S: Sources>(
    sources: &S,
    desks: &Desks,
    cx: &Cx,
    q: &ChannelQuery,
) -> Result<Vec<ChannelRow>, String> {
    let scope = desks.scope(&cx.db)?;
    let filter = scope
        .scoped_listing(None, false)
        .await
        .map_err(|e| e.to_string())?;
    let rows = page(&cx.db, &filter, sources.categories(), q).await?;

    // The sitemap's own rule, asked for the live rows of this page: it also leaves out thin and repeated imports.
    let live: Vec<String> = rows
        .iter()
        .filter(|r| r.verified && r.status == "active")
        .map(|r| r.id.clone())
        .collect();
    let submitted = if live.is_empty() {
        HashSet::new()
    } else {
        sources.submitted(scope, &cx.db, &live).await?
    };
    // The snapshot the IndexNow job compares with. Unreadable or never saved: unknown.
    let listed = if submitted.len() < rows.len() {
        cx.db
            .kv()
            .get::<Value>(SNAPSHOT_KEY)
            .await
            .ok()
            .flatten()
            .and_then(|v| as_snapshot(&v))
    } else {
        None
    };
    Ok(rows
        .into_iter()
        .map(|l| ChannelRow {
            images: images_of(&l.images),
            currency: if l.currency == "₫" {
                "VND".to_owned()
            } else {
                l.currency
            },
            shop_link: is_shop_link_seller(Some(&l.seller_id)),
            in_scope: true,
            in_sitemap: submitted.contains(&l.id),
            in_last_sitemap: listed.as_ref().map(|s| {
                s.urls
                    .contains_key(&listing_public_url(&l.id, SNAPSHOT_ORIGIN))
            }),
            updated_at_ms: l.updated_at.millis(),
            posted_at_ms: l.posted_at.millis(),
            id: l.id,
            title: l.title,
            description: l.description,
            price: l.price,
            price_unit: l.price_unit,
            listing_type: l.listing_type,
            category_slug: l.category_slug,
            category_name: l.category_name,
            subcategory_slug: l.subcategory_slug,
            condition: l.condition,
            status: l.status,
            verified: l.verified,
            affiliate_url: l.affiliate_url,
        })
        .collect())
}
