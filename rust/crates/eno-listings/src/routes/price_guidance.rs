//! `src/app/api/price-guidance/route.ts`; unit `area:price-guidance#1`, note `area-price-guidance-1.md`.
//!
//! Price guidance for the post wizard: the same `PriceStat` band the product page shows. Public aggregated data. Every answer is
//! a 200; `{"n":0}` means "no reliable band", and a refusal by the limiter or any failure is answered that way too.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Extension, RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::brand_normalize::normalize_brand;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, Window, sqlx};
use eno_guard::{ClientIp, only_get};
use js_compat::{json, number, text, url::Query};
use serde_json::{Map, Value};

use crate::price_fallback::{
    Attrs, FALLBACK_BRAND_KEY, Fallback, fallback_band_key, fallback_facet_for,
};
use crate::price_stat::{PriceBand, PriceBandQuery, SALE_LISTING_TYPE, get_price_band};

const EMPTY: &str = r#"{"n":0}"#;

/// Public figures refreshed by a daily cron, so the CDN may absorb repeat lookups.
const CACHE: &str = "public, max-age=300, stale-while-revalidate=3600";

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/price-guidance", only_get(get))
}

async fn get(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    RawQuery(query): RawQuery,
) -> Response {
    answer(&cx.db, &ip, query.as_deref()).await
}

/// `(p.get(name) || '').trim().slice(0, max)`.
fn param(p: &Query, name: &str, max: usize) -> String {
    text::utf16_truncate(text::trim(p.get(name).unwrap_or_default()), max)
}

/// What the address asks for.
struct Asked {
    model: String,
    brand_slug: String,
    brand: String,
    category: String,
    subcategory: String,
}

async fn answer(db: &Db, ip: &str, query: Option<&str>) -> Response {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let p = Query::parse(&format!("?{}", query.unwrap_or_default()));
    let asked = Asked {
        model: param(&p, "model", 80),
        brand_slug: param(&p, "brandSlug", 60),
        brand: param(&p, "brand", 60),
        category: param(&p, "category", 60),
        subcategory: param(&p, "subcategory", 60),
    };
    // No shelf chosen yet, no guidance.
    if asked.category.is_empty() || asked.subcategory.is_empty() {
        return reply(EMPTY.to_owned(), false);
    }
    let wants_model =
        !asked.model.is_empty() && !(asked.brand_slug.is_empty() && asked.brand.is_empty());
    let (category, subcategory) = (
        Some(asked.category.as_str()),
        Some(asked.subcategory.as_str()),
    );
    // Only the shelf's own facet is read, from `attr_<key>`.
    let mut attributes = Map::new();
    if let Fallback::Facet(facet) = fallback_facet_for(category, subcategory) {
        let value = param(&p, &format!("attr_{facet}"), 40);
        if !value.is_empty() {
            attributes.insert(facet.to_owned(), Value::String(value));
        }
    }
    let attributes = (!attributes.is_empty()).then_some(Attrs::Form(&attributes));
    // Nothing either band could answer: no database, and no budget spent.
    if !wants_model && fallback_band_key(category, subcategory, attributes.clone()).is_none() {
        return reply(EMPTY.to_owned(), false);
    }

    let limit = db
        .rate_limit("price-guidance", ip, 60, Window::minutes(1))
        .await;
    if !limit.success {
        return reply(EMPTY.to_owned(), false);
    }

    let condition = text::trim(p.get("condition").unwrap_or_default());
    let year = number::parse_int(p.get("year").unwrap_or_default(), Some(10));
    let listing_type = param(&p, "type", 20);

    // A failure here hides the guidance, as in TypeScript; it says nothing there.
    let (brand_slug, model) = if wants_model {
        match brand_and_model(db, &asked).await {
            Ok(found) => found,
            Err(error) => {
                tracing::error!(%error, "[price-guidance] brand or model lookup");
                return reply(EMPTY.to_owned(), false);
            }
        }
    } else {
        (None, None)
    };
    // The caller's own intent, not a hardcoded 'sell': the reader refuses anything else.
    let band = get_price_band(
        db,
        PriceBandQuery {
            brand_slug: brand_slug.as_deref(),
            model: model.as_deref(),
            category_slug: category,
            subcategory_slug: subcategory,
            listing_type: Some(if listing_type.is_empty() {
                SALE_LISTING_TYPE
            } else {
                &listing_type
            }),
            condition: (!condition.is_empty()).then_some(condition),
            year: year.is_finite().then_some(year),
            attributes,
        },
    )
    .await;
    reply(body(band.as_ref()), true)
}

/// The brand's slug and the model as the statistics spell it; both `None` when there is no brand+model band to look for.
async fn brand_and_model(
    db: &Db,
    asked: &Asked,
) -> Result<(Option<String>, Option<String>), DbError> {
    let mut brand_slug = asked.brand_slug.clone();
    // Read only: resolving a brand by writing would mint a row for every keystroke.
    if brand_slug.is_empty() {
        let normalized = normalize_brand(&asked.brand);
        if normalized.len() >= 2 {
            let hit: Option<String> =
                sqlx::query_scalar(r#"SELECT slug FROM "Brand" WHERE normalized = $1 LIMIT 1"#)
                    .bind(&normalized)
                    .fetch_optional(db)
                    .await?;
            brand_slug = hit.unwrap_or_default();
        }
    }
    if brand_slug.is_empty() || brand_slug == FALLBACK_BRAND_KEY {
        return Ok((None, None));
    }
    // A free-typed model takes the casing of the rows; TypeScript has no order here and takes any one of two casings.
    let canonical: Option<String> = sqlx::query_scalar(
        r#"SELECT model FROM "PriceStat"
          WHERE "brandSlug" = $1 AND lower(model) = lower($2)
          ORDER BY model, segment
          LIMIT 1"#,
    )
    .bind(&brand_slug)
    .bind(&asked.model)
    .fetch_optional(db)
    .await?;
    let model = canonical.unwrap_or_else(|| asked.model.clone());
    Ok((Some(brand_slug), Some(model)))
}

/// `band ?? { n: 0 }`, as `JSON.stringify` writes it.
fn body(band: Option<&PriceBand>) -> String {
    // A band is numbers and a word: serialising it cannot fail.
    band.and_then(|band| json::stringify(band).ok())
        .unwrap_or_else(|| EMPTY.to_owned())
}

/// `NextResponse.json`; only the answer after the band's read carries the cache header.
fn reply(body: String, cached: bool) -> Response {
    let mut response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json;charset=utf-8")],
        body,
    )
        .into_response();
    if cached {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static(CACHE),
        );
    }
    response
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "price_guidance_tests.rs"]
mod tests;
