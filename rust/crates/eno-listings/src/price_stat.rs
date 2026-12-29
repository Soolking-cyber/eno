//! `src/lib/price-stat.ts`; unit `shared:lib#41`, note `shared-lib-41.md`.
//!
//! Others also import `ELIGIBLE_SQL`, `SEGMENT_SQL`. A statement that has them is built with `concat!` and the macros
//! `segment_sql!()` and `eligible_sql!()`, which need no bind: `'sell'` and `'*'` are written into the text.
#![warn(clippy::all, clippy::todo)]

use crate::price_fallback::{
    Attrs, FALLBACK_BRAND_KEY, FALLBACK_MIN_SELLERS, FallbackMapRow, fallback_band_key,
    fallback_map_rows,
};
use eno_db::Db;
use eno_db::DbError;
use js_compat::{json, number, text};
use serde::Serialize;
use sqlx::PgExecutor;

pub const PRICE_STAT_MIN_SAMPLE: i64 = 5;

/// A band whose top is more than this times its bottom is not shown.
pub const PRICE_STAT_MAX_SPREAD: i64 = 3;

/// The largest amount a `PriceStat` column (INT) holds: a band above it is not written.
pub const PRICE_STAT_MAX_DONG: i64 = 2_147_483_647;

pub const SALE_LISTING_TYPE: &str = "sell";

/// The segment of a `"Listing" l JOIN "Category" c`; it must match [`listing_segment`]. Postgres `\s`, not `btrim`.
macro_rules! segment_sql {
    () => {
        r#"(regexp_replace(c.slug, '^\s+|\s+$', '', 'g') || '/' || regexp_replace(l."subcategorySlug", '^\s+|\s+$', '', 'g') || '|' || COALESCE(NULLIF(regexp_replace(l.condition, '^\s+|\s+$', '', 'g'), ''), 'any')
  || CASE WHEN l.year IS NOT NULL THEN ':' || ((l.year / 2) * 2)::text ELSE '' END)"#
    };
}

/// A live sale listing on a shelf, priced in đồng.
macro_rules! sale_eligible_sql {
    () => {
        r#"l.status = 'active' AND l.verified = true
  AND NULLIF(regexp_replace(l."subcategorySlug", '^\s+|\s+$', '', 'g'), '') IS NOT NULL
  AND l."listingType" = 'sell'
  AND l.currency = '₫' AND l.price > 0"#
    };
}

/// Which listings may form a brand+model band and be judged against one.
macro_rules! eligible_sql {
    () => {
        concat!(
            sale_eligible_sql!(),
            r#"
  AND l."brandSlug" IS NOT NULL AND l."brandSlug" <> '*' AND l.model IS NOT NULL"#
        )
    };
}

pub(crate) use {eligible_sql, sale_eligible_sql, segment_sql};

pub const SEGMENT_SQL: &str = segment_sql!();

pub const ELIGIBLE_SQL: &str = eligible_sql!();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PriceBandBasis {
    Model,
    Similar,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PriceBand {
    pub n: i64,
    pub p25: i64,
    pub median: i64,
    pub p75: i64,
    pub basis: PriceBandBasis,
}

#[derive(Clone, Debug)]
pub struct PriceBandQuery<'a> {
    pub brand_slug: Option<&'a str>,
    pub model: Option<&'a str>,
    pub category_slug: Option<&'a str>,
    pub subcategory_slug: Option<&'a str>,
    pub listing_type: Option<&'a str>,
    pub condition: Option<&'a str>,
    pub year: Option<f64>,
    /// `Listing.attributes` or a form's facet values; read only for the fallback's facet.
    pub attributes: Option<Attrs<'a>>,
}

/// A `PriceStat` row as the reader selects it.
#[derive(Clone, Debug)]
pub struct PriceStatRow {
    pub brand_slug: String,
    pub model: String,
    pub n: i64,
    pub p25: i64,
    pub median: i64,
    pub p75: i64,
}

/// `<category>/<subcategory>|<condition>`, plus a 2-year band when there is a year.
#[must_use]
pub fn listing_segment(
    category: Option<&str>,
    sub: Option<&str>,
    condition: Option<&str>,
    year: Option<f64>,
) -> Option<String> {
    let category = text::trim(category.unwrap_or_default());
    let sub = text::trim(sub.unwrap_or_default());
    if category.is_empty() || sub.is_empty() {
        return None;
    }
    let condition = match text::trim(condition.unwrap_or_default()) {
        "" => "any",
        c => c,
    };
    let shelf = format!("{category}/{sub}|{condition}");
    Some(match year {
        Some(year) => format!("{shelf}:{}", number::to_string((year / 2.0).floor() * 2.0)),
        None => shelf,
    })
}

fn band_from(row: &PriceStatRow, basis: PriceBandBasis) -> Option<PriceBand> {
    if row.n < PRICE_STAT_MIN_SAMPLE || row.p75 > row.p25.saturating_mul(PRICE_STAT_MAX_SPREAD) {
        return None;
    }
    Some(PriceBand {
        n: row.n,
        p25: row.p25,
        median: row.median,
        p75: row.p75,
        basis,
    })
}

/// The brand+model band when it has data, even if the answer is then nothing; otherwise the fallback band.
#[must_use]
pub fn pick_price_band(
    rows: &[PriceStatRow],
    brand_slug: Option<&str>,
    model: Option<&str>,
    fallback_key: Option<&str>,
) -> Option<PriceBand> {
    let filled = |s: Option<&str>| s.is_some_and(|s| !s.is_empty());
    let own = if filled(brand_slug) && filled(model) {
        rows.iter()
            .find(|r| Some(r.brand_slug.as_str()) == brand_slug && Some(r.model.as_str()) == model)
    } else {
        None
    };
    if let Some(own) = own.filter(|r| r.n >= PRICE_STAT_MIN_SAMPLE) {
        return band_from(own, PriceBandBasis::Model);
    }
    let key = fallback_key.filter(|k| !k.is_empty())?;
    let similar = rows
        .iter()
        .find(|r| r.brand_slug == FALLBACK_BRAND_KEY && r.model == key)?;
    band_from(similar, PriceBandBasis::Similar)
}

/// The market band of a listing, or `None` when there is no reliable one. One query for both keys; any error is logged and is `None`.
pub async fn get_price_band(db: &Db, q: PriceBandQuery<'_>) -> Option<PriceBand> {
    let (segment, brand, model) = read_keys(&q)?;
    let key = fallback_band_key(q.category_slug, q.subcategory_slug, q.attributes);
    read_price_band(db, &segment, brand, model, key.as_deref()).await
}

/// The segment, brand and model a read asks for, or `None` when it asks for nothing.
fn read_keys<'a>(q: &PriceBandQuery<'a>) -> Option<(String, Option<&'a str>, Option<&'a str>)> {
    if q.listing_type != Some(SALE_LISTING_TYPE) {
        return None;
    }
    let segment = listing_segment(q.category_slug, q.subcategory_slug, q.condition, q.year)?;
    // The sentinel is never a brand.
    let brand = q
        .brand_slug
        .filter(|b| !b.is_empty() && *b != FALLBACK_BRAND_KEY);
    let model = brand.and(q.model).filter(|m| !m.is_empty());
    Some((segment, brand, model))
}

/// The query of [`get_price_band`], with its keys already made.
async fn read_price_band(
    db: &Db,
    segment: &str,
    brand: Option<&str>,
    model: Option<&str>,
    key: Option<&str>,
) -> Option<PriceBand> {
    let key = key.filter(|k| !k.is_empty());
    if model.is_none() && key.is_none() {
        return None;
    }
    let read = sqlx::query_as(
        r#"SELECT "brandSlug", model, n, p25, median, p75 FROM "PriceStat"
      WHERE segment = $1 AND (($3::text IS NOT NULL AND "brandSlug" = $2 AND model = $3) OR ($4::text IS NOT NULL AND "brandSlug" = '*' AND model = $4))
      LIMIT 2"#,
    )
    .bind(segment)
    .bind(brand)
    .bind(model)
    .bind(key)
    .fetch_all(db)
    .await;
    let rows: Vec<(String, String, i32, i32, i32, i32)> = match read {
        Ok(rows) => rows,
        Err(error) => {
            // Logged, so that a missing right is seen.
            tracing::error!(error = %DbError::from(error), "[price-stat] band lookup");
            return None;
        }
    };
    let rows: Vec<PriceStatRow> = rows
        .into_iter()
        .map(|(brand_slug, model, n, p25, median, p75)| PriceStatRow {
            brand_slug,
            model,
            n: n.into(),
            p25: p25.into(),
            median: median.into(),
            p75: p75.into(),
        })
        .collect();
    pick_price_band(&rows, brand, model, key)
}

/// The edition scope of the listings, typed. Whoever builds it from `marketplaceListingScope()` must refuse any other
/// key (fail closed), as `sellerScopeSql` does in TypeScript.
#[derive(Clone, Debug)]
pub struct ListingSellerScope {
    /// `sellerId.in`: an empty list admits nobody.
    pub allow: Option<Vec<String>>,
    /// `sellerId.notIn`.
    pub deny: Vec<String>,
}

/// The nightly upsert of every fallback band. Returns the rows written.
pub async fn upsert_fallback_stats(
    e: impl PgExecutor<'_>,
    scope: &ListingSellerScope,
) -> Result<u64, DbError> {
    upsert_fallback_rows(e, &fallback_map_rows(), scope).await
}

/// The statement of [`upsert_fallback_stats`], for the given allow-map.
async fn upsert_fallback_rows(
    e: impl PgExecutor<'_>,
    map: &[FallbackMapRow],
    scope: &ListingSellerScope,
) -> Result<u64, DbError> {
    // Serialising strings cannot fail; an empty map would write nothing.
    let map = json::stringify(map).unwrap_or_else(|_| String::from("[]"));
    let done = sqlx::query(concat!(
        r#"INSERT INTO "PriceStat" ("brandSlug", model, segment, n, p25, median, p75, "updatedAt")
    SELECT
      '*'::text,
      CASE WHEN k.facet IS NULL THEN '*'::text ELSE k.facet || '=' || k.val END,
      k.segment,
      count(*)::int,
      round(percentile_cont(0.25) WITHIN GROUP (ORDER BY k.price))::int,
      round(percentile_cont(0.5)  WITHIN GROUP (ORDER BY k.price))::int,
      round(percentile_cont(0.75) WITHIN GROUP (ORDER BY k.price))::int,
      now()
    FROM (
      SELECT "#,
        segment_sql!(),
        r#" AS segment, l.price, l."sellerId", m.facet, m.val
      FROM "Listing" l
      JOIN "Category" c ON c.id = l."categoryId"
      JOIN jsonb_to_recordset($1::jsonb)
             AS m(cat text, sub text, facet text, val text, pattern text)
        ON m.cat = regexp_replace(c.slug, '^\s+|\s+$', '', 'g') AND m.sub = regexp_replace(l."subcategorySlug", '^\s+|\s+$', '', 'g')
       AND (m.facet IS NULL OR substring(l.attributes from m.pattern) = m.val)
      WHERE "#,
        sale_eligible_sql!(),
        r#" AND ($2::text[] IS NULL OR l."sellerId" = ANY($2)) AND l."sellerId" <> ALL($3::text[])
    ) k
    GROUP BY k.segment, k.facet, k.val
    HAVING count(*) >= $4 AND count(DISTINCT k."sellerId") >= $5
      AND percentile_cont(0.75) WITHIN GROUP (ORDER BY k.price) <= $6
    ON CONFLICT ("brandSlug", model, segment)
      DO UPDATE SET n = EXCLUDED.n, p25 = EXCLUDED.p25, median = EXCLUDED.median,
                    p75 = EXCLUDED.p75, "updatedAt" = now()"#
    ))
    .bind(map)
    .bind(scope.allow.as_deref())
    .bind(scope.deny.as_slice())
    .bind(PRICE_STAT_MIN_SAMPLE)
    .bind(FALLBACK_MIN_SELLERS)
    .bind(PRICE_STAT_MAX_DONG)
    .execute(e)
    .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "price_stat_tests.rs"]
mod tests;
