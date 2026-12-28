//! `src/app/api/sellers/[id]/route.ts`; unit `area:sellers#1`, note `area-sellers-1.md`.
//!
//! `GET /api/sellers/{id}`: a shop's public page for the apps. No sign-in and no limit. A refusal is `{"error":"Not found"}`; an error nobody
//! caught is a bare 500, as the handler is not wrapped in `route()`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ai::translate::localize_listing_titles;
use eno_base::{
    app_review_gates::Gates,
    business_verification::{VerificationFacts, is_business_verified},
    edition::EditionConfig,
    last_seen::last_seen_bucket,
    service_deal::api_reviews_payload,
    storefront_avatar::storefront_avatar_url,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, ListingScope, RequestMemo},
    storefront_gone::is_storefront_gone,
};
use eno_db::{DbTime, float15};
use eno_guard::{Json, bare_500, error_text, exports};
use eno_listings::{
    seller_metrics::{MetricsSeller, seller_metrics, top_seller_reviews},
    serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow, serialize_listing},
};
use js_compat::url::decode_component;
use serde::Serialize;
use serde_json::Value;
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use uuid::Uuid;

const PATH: &str = "/api/sellers/{id}";
const CACHE: &str = "public, s-maxage=60, stale-while-revalidate=120";
const SHOWN_REVIEWS: usize = 3;
const CONVERSATION_WINDOW_MS: i64 = 90 * 86_400_000;

const SELLER_SQL: &str = r#"SELECT s.id, s.name, s."avatarUrl", s."avatarColor", s.bio, s.location, s."officialPartner",
 s."reviewCount", s.rating, s."trustScore", s."trustTier", s."memberSince", s."responseRate", s."responseTime", s."responseMetricAt",
 s."ownerId", s."legalName", s."legalAddress", s."idNumber", s."taxCode", s."taxCheckedAt", s."taxRegisteredName", s."taxActive",
 s."verifiedIdentityHash", s."verifiedUntil", o."accountType" AS "ownerAccountType", o."lastSeenAt" AS "ownerLastSeenAt",
 o."avatarUrl" AS "ownerAvatarUrl", h.handle
 FROM "Seller" s LEFT JOIN "Profile" o ON o.id = s."ownerId" LEFT JOIN "Handle" h ON h."sellerId" = s.id WHERE s.id = $1"#;

struct Seller {
    id: String,
    name: String,
    avatar_url: Option<String>,
    avatar_color: String,
    bio: Option<String>,
    location: Option<String>,
    official_partner: bool,
    handle: Option<String>,
    owner_id: Option<Uuid>,
    owner_account_type: Option<String>,
    owner_avatar_url: Option<String>,
    metrics: MetricsSeller,
    facts: VerificationFacts,
}

impl FromRow<'_, PgRow> for Seller {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            avatar_url: row.try_get("avatarUrl")?,
            avatar_color: row.try_get("avatarColor")?,
            bio: row.try_get("bio")?,
            location: row.try_get("location")?,
            official_partner: row.try_get("officialPartner")?,
            handle: row.try_get("handle")?,
            owner_id: row.try_get("ownerId")?,
            owner_account_type: row.try_get("ownerAccountType")?,
            owner_avatar_url: row.try_get("ownerAvatarUrl")?,
            metrics: MetricsSeller {
                response_rate: row.try_get("responseRate")?,
                response_time: row.try_get("responseTime")?,
                response_metric_at: row.try_get("responseMetricAt")?,
                member_since: row.try_get("memberSince")?,
                review_count: row.try_get("reviewCount")?,
                rating: float15(row.try_get("rating")?),
                trust_score: row.try_get("trustScore")?,
                trust_tier: row.try_get("trustTier")?,
                last_seen_at: row.try_get("ownerLastSeenAt")?,
            },
            facts: VerificationFacts::from_row(row)?,
        })
    }
}

#[derive(Serialize)]
struct Label {
    en: String,
    vi: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SellerView {
    id: String,
    name: String,
    avatar_url: Option<String>,
    avatar_color: String,
    bio: Option<String>,
    location: Option<String>,
    is_business: bool,
    business_verified: bool,
    official_partner: bool,
    handle: Option<String>,
    trust_score: f64,
    trust_tier: String,
    rating: f64,
    review_count: f64,
    member_since_year: f64,
    response_label: Option<Label>,
    last_seen_label: Option<Label>,
}

#[derive(Serialize)]
struct Answer {
    seller: SellerView,
    listings: Vec<Value>,
    reviews: Value,
}

pub fn routes() -> Router<Cx> {
    let scope: Arc<OnceLock<EditionScope>> = Arc::default();
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, headers: HeaderMap| {
        get_seller(&cx, &scope, &id, lang_cookie(&headers).as_deref()).await
    };
    Router::new().route(PATH, exports().get(get).done())
}

async fn get_seller(
    cx: &Cx,
    scope: &OnceLock<EditionScope>,
    id: &str,
    lang: Option<&str>,
) -> Response {
    match read(cx, scope, id, lang).await {
        Ok(Some(answer)) => {
            let mut response = Json(answer).into_response();
            if response.status() == StatusCode::OK {
                response
                    .headers_mut()
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static(CACHE));
            }
            response
        }
        Ok(None) => error_text(StatusCode::NOT_FOUND, "Not found"),
        Err(error) => {
            tracing::error!(%error, path = PATH, "a seller page failed");
            bare_500()
        }
    }
}

fn scope_of<'a>(cx: &Cx, kept: &'a OnceLock<EditionScope>) -> Result<&'a EditionScope, Error> {
    if let Some(scope) = kept.get() {
        return Ok(scope);
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(kept.get_or_init(|| EditionScope::new(cx.db.clone(), &edition)))
}

fn other(error: impl std::fmt::Display) -> Error {
    Error::Other(error.to_string())
}

/// `None`: the 404, for a shop that is hidden, missing or gone.
async fn read(
    cx: &Cx,
    scope: &OnceLock<EditionScope>,
    id: &str,
    lang: Option<&str>,
) -> Result<Option<Answer>, Error> {
    let scope = scope_of(cx, scope)?;
    let memo = RequestMemo::new();
    if scope
        .is_seller_hidden_here(Some(&memo), Some(id))
        .await
        .map_err(other)?
    {
        return Ok(None);
    }
    // Asked before the seller is read, as in TypeScript: the desk comes first.
    let listing_scope = scope
        .scoped_listing(Some(&memo), false)
        .await
        .map_err(other)?;
    let seller = sqlx::query_as::<_, Seller>(SELLER_SQL)
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(eno_db::DbError::from)?;
    let Some(seller) = seller else {
        return Ok(None);
    };
    let listings = listings_of(cx, &listing_scope, &seller.id).await?;
    if is_storefront_gone(&cx.db, &seller.id, seller.owner_id, listings.len() as u64).await? {
        return Ok(None);
    }

    let gates = Gates::parse(
        cx.config
            .get("NEXT_PUBLIC_APP_REVIEW_GATES")
            .unwrap_or_default(),
    );
    let known = Some((seller.metrics.review_count, seller.metrics.rating));
    let since = DbTime::from_millis(DbTime::now().millis() - CONVERSATION_WINDOW_MS)
        .ok_or_else(|| other("a date out of range"))?;
    let reviews = top_seller_reviews(&cx.db, &gates, &seller.id, SHOWN_REVIEWS, known);
    let conversations = sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*) FROM "Conversation" WHERE "sellerId" = $1 AND "createdAt" >= $2"#,
    )
    .bind(&seller.id)
    .bind(since)
    .fetch_one(&cx.db);
    let (reviews, conversations) = tokio::join!(reviews, conversations);
    let reviews = reviews?;
    let conversations = conversations.map_err(eno_db::DbError::from)?;
    let metrics = seller_metrics(&seller.metrics, conversations);

    let now = DbTime::now();
    let mut cards = Vec::with_capacity(listings.len());
    for listing in &listings {
        let card = serialize_listing(listing, now).map_err(other)?;
        cards.push(serde_json::to_value(card)?);
    }
    let cards = localize_listing_titles(&cx.db, cards, lang).await;

    let bucket = metrics.response_bucket;
    let seen = last_seen_bucket(metrics.last_seen_day.as_deref(), now.millis() as f64);
    let is_business = seller.owner_account_type.as_deref() == Some("business");
    let owner = seller.owner_id.map(|_| {
        (
            seller.owner_avatar_url.as_deref(),
            seller.owner_account_type.as_deref(),
        )
    });
    let avatar_url = storefront_avatar_url(seller.avatar_url.as_deref(), owner).map(str::to_owned);
    Ok(Some(Answer {
        seller: SellerView {
            avatar_url,
            avatar_color: seller.avatar_color,
            bio: seller.bio,
            location: seller.location,
            is_business,
            business_verified: is_business && is_business_verified(&seller.facts, now),
            official_partner: seller.official_partner,
            handle: seller.handle,
            trust_score: metrics.trust_score,
            trust_tier: metrics.trust_tier,
            rating: metrics.rating,
            review_count: metrics.review_count,
            member_since_year: metrics.member_since_year,
            response_label: bucket.key.map(|_| Label {
                en: bucket.en,
                vi: bucket.vi,
            }),
            last_seen_label: seen.key.map(|_| Label {
                en: seen.en.to_string(),
                vi: seen.vi.to_string(),
            }),
            id: seller.id,
            name: seller.name,
        },
        listings: cards,
        reviews: api_reviews_payload(serde_json::to_value(reviews)?),
    }))
}

/// The newest live listings of the shop that this edition shows.
async fn listings_of(
    cx: &Cx,
    scope: &ListingScope,
    seller_id: &str,
) -> Result<Vec<ListingRow>, Error> {
    let mut q = QueryBuilder::<Postgres>::new(format!(
        r#"SELECT {LISTING_COLUMNS} FROM {LISTING_FROM} WHERE l."sellerId" = "#
    ));
    q.push_bind(seller_id);
    q.push(" AND l.verified AND l.status = 'active'");
    if let Some(seller) = &scope.seller {
        if let Some(ids) = &seller.not_in {
            q.push(r#" AND l."sellerId" <> ALL("#);
            q.push_bind(ids.clone());
            q.push(")");
        }
        if let Some(ids) = &seller.r#in {
            q.push(r#" AND l."sellerId" = ANY("#);
            q.push_bind(ids.clone());
            q.push(")");
        }
    }
    if let Some(category) = &scope.category_not {
        q.push(r#" AND l."categoryId" <> "#);
        q.push_bind(category.clone());
    }
    q.push(r#" ORDER BY l."postedAt" DESC, l.id DESC LIMIT 24"#);
    let mut rows: Vec<ListingRow> = q
        .build_query_as()
        .fetch_all(&cx.db)
        .await
        .map_err(eno_db::DbError::from)?;
    // The nested select of TypeScript reads the owner's account type alone: a card shows the shop's own picture or none.
    for owner in rows.iter_mut().filter_map(|row| row.owner.as_mut()) {
        owner.avatar_url = None;
    }
    Ok(rows)
}

/// `req.cookies.get('lang')?.value` of Next: the last `lang` wins, one that does not decode is skipped.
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
#[path = "sellers_id_tests.rs"]
mod tests;
