//! `src/lib/schema-feed.ts`; unit `shared:lib#48`, note `shared-lib-48.md`.
//!
//! The NLWeb Schema Feed: the sitemap's listings minus every row of a teacher's shop, newest first, each line the listing
//! page's own JSON-LD plus `url`. ⛔ No seller contact column is read.

#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::Arc};

use eno_base::{
    edition::{Edition, EditionConfig},
    stale::listed_at,
    teachers_constants::TEACHER_LISTING_TYPE,
};
use eno_core::{
    analytics::currency_code,
    edition_scope::{EditionScope, ScopeError},
};
use eno_db::{Db, DbError, DbTime, sqlx};
use js_compat::{date::to_iso_string, json};
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder};

use crate::{
    apply_by::vn_day,
    listing_jsonld::{ListingLdInput, listing_json_ld},
    product_feed::{AttrSource, Identifiers, feed_identifiers},
    serialize::safe_parse,
    sitemap::{SubmittedFilter, submitted_listing_filter},
};

pub const SCHEMA_FEED_PATH: &str = "/schema-feed.jsonl";
/// 1,000: the full 5,000 took 80 s to build.
pub const SCHEMA_FEED_CAP: i64 = 1000;

/// What `listingJsonLd` reads of a listing.
#[derive(Clone, sqlx::FromRow)]
pub struct SchemaFeedRow {
    pub id: String,
    pub title: String,
    pub description: String,
    pub images: String,
    pub price: f64,
    pub currency: String,
    pub price_unit: String,
    pub listing_type: String,
    pub subcategory_slug: Option<String>,
    pub condition: Option<String>,
    pub status: String,
    pub seller_id: String,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub attributes: Option<String>,
    pub area_m2: Option<f64>,
    pub year: Option<i32>,
    pub mileage_km: Option<i32>,
    pub district: Option<String>,
    pub city: String,
    pub posted_at: DbTime,
    pub created_at: DbTime,
    pub category_slug: String,
    pub category_name: String,
    pub seller_name: String,
    pub seller_has_owner: bool,
    pub official_partner: bool,
    pub owner_account_type: Option<String>,
}

/// The public set both agent feeds publish (`publicFeedListingWhere`): the schema feed, the Atom feed and the app's.
#[derive(Clone, Debug)]
pub struct PublicFeedScope {
    /// `submittedListingWhere()`.
    pub submitted: SubmittedFilter,
    pub teachers_category: Option<String>,
    pub teacher_shops: Vec<String>,
}

impl PublicFeedScope {
    /// Writes one condition over `"Listing" l`.
    pub fn push_where(&self, sql: &mut QueryBuilder<Postgres>) {
        sql.push("(");
        self.submitted.push_sql(sql);
        sql.push(")");
        push_without_teachers(sql, self.teachers_category.as_deref(), &self.teacher_shops);
    }
}

/// ` AND …`: no row of the teachers' category, none of a teacher's shop. An empty list leaves nothing out.
fn push_without_teachers(
    sql: &mut QueryBuilder<Postgres>,
    category: Option<&str>,
    shops: &[String],
) {
    if let Some(category) = category {
        sql.push(r#" AND l."categoryId" <> "#)
            .push_bind(category.to_owned());
    }
    sql.push(r#" AND l."sellerId" <> ALL("#)
        .push_bind(shops.to_vec())
        .push(")");
}

/// `teacherExclusion()`.
async fn teachers_category(db: &Db) -> Result<Option<String>, DbError> {
    // The desk lists play no part in this read.
    let config = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: Vec::new(),
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    let read = EditionScope::new(db.clone(), &config)
        .teacher_exclusion(false)
        .await;
    read.map_err(database_error)
}

/// A refusal of the edition's scope as the error of the database.
fn database_error(error: ScopeError) -> DbError {
    let text = error.to_string();
    let own = match error {
        ScopeError::Db(error) => Arc::into_inner(error),
        ScopeError::Desk(_) => None,
    };
    own.unwrap_or_else(|| DbError::from(sqlx::Error::Protocol(text)))
}

/// The shops with a teacher profile or any teacher row. Read as a short list: as a filter inside the sorted query Postgres
/// checked it row by row (81 s).
// edition-lint-allow: a refusal-only read of shop ids, never rendered.
async fn teacher_shops(db: &Db) -> Result<Vec<String>, DbError> {
    Ok(sqlx::query_scalar::<_, String>(
        r#"SELECT s.id FROM "Seller" s
WHERE EXISTS (SELECT 1 FROM "TeacherProfile" t WHERE t."profileId" = s."ownerId")
   OR EXISTS (SELECT 1 FROM "Listing" l WHERE l."sellerId" = s.id AND l."listingType" = $1)"#,
    )
    .bind(TEACHER_LISTING_TYPE)
    .fetch_all(db)
    .await?)
}

/// `publicFeedListingWhere`.
///
/// # Errors
/// A read that fails.
pub async fn public_feed_scope(db: &Db, scope: &EditionScope) -> Result<PublicFeedScope, DbError> {
    let teachers_category = teachers_category(db).await?;
    let teacher_shops = teacher_shops(db).await?;
    let submitted = submitted_listing_filter(db, scope)
        .await
        .map_err(database_error)?;
    Ok(PublicFeedScope {
        submitted,
        teachers_category,
        teacher_shops,
    })
}

/// `listingJsonLd`'s input for one row, as `schemaFeedItem` makes it. `attributes` is the parsed column.
fn ld_input(
    row: &SchemaFeedRow,
    attributes: Option<Value>,
    ids: Identifiers,
    brand_name: Option<&str>,
    origin: &str,
    today: &str,
) -> ListingLdInput {
    let images = match safe_parse(Some(&row.images)) {
        Some(Value::Array(images)) => images
            .into_iter()
            .filter_map(|image| match image {
                Value::String(image) => Some(image),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let listed = listed_at(row.posted_at, Some(row.created_at), Some(&row.listing_type));
    ListingLdInput {
        id: row.id.clone(),
        url: format!("{origin}/listings/{}", row.id),
        title: row.title.clone(),
        description: row.description.clone(),
        images,
        price: row.price,
        currency: currency_code(&row.currency).to_owned(),
        price_unit: Some(row.price_unit.clone()),
        listing_type: row.listing_type.clone(),
        category_slug: row.category_slug.clone(),
        category_name: row.category_name.clone(),
        subcategory_slug: row.subcategory_slug.clone(),
        condition: row.condition.clone(),
        status: row.status.clone(),
        seller_id: row.seller_id.clone(),
        seller_name: row.seller_name.clone(),
        seller_has_owner: row.seller_has_owner,
        seller_is_business: row.owner_account_type.as_deref() == Some("business"),
        seller_official_partner: row.official_partner,
        // The set holds no affiliate row: not imported, not a booking.
        imported: false,
        is_booking: false,
        brand_name: brand_name.map(str::to_owned),
        gtin: ids.gtin,
        mpn: ids.mpn,
        area_m2: row.area_m2,
        year: row.year,
        mileage_km: row.mileage_km,
        // Any other JSON than an object has none of the names that are read from it.
        attributes: match attributes {
            Some(Value::Object(attributes)) => Some(attributes),
            _ => None,
        },
        district: row.district.clone(),
        city: Some(row.city.clone()),
        posted_at: iso_millis(listed),
        today: today.to_owned(),
    }
}

/// `Date#toISOString()`.
fn iso_millis(at: DbTime) -> String {
    // Milliseconds of a `timestamp(3)` column are exact in a double and always a date.
    #[allow(clippy::cast_precision_loss)]
    let millis = at.millis() as f64;
    to_iso_string(millis).unwrap_or_default()
}

/// `schemaFeedItem`: the page's JSON-LD plus `url`, or nothing where the page publishes none. `today` is the Vietnamese day
/// the feed is built on.
#[must_use]
pub fn schema_feed_item(
    row: &SchemaFeedRow,
    brand_name: Option<&str>,
    origin: &str,
    today: &str,
) -> Option<Value> {
    let attributes = safe_parse(row.attributes.as_deref());
    // `feedIdentifiers` parses a text once more: attributes stored as a JSON string of JSON are read through.
    let source = match &attributes {
        Some(Value::String(inner)) => Some(inner.as_str()),
        _ => row.attributes.as_deref(),
    };
    let ids = feed_identifiers(source.map(AttrSource::Text), row.brand_slug.as_deref());
    let input = ld_input(row, attributes, ids, brand_name, origin, today);
    let mut item = listing_json_ld(&input)?;
    // An `url` that is there keeps its place.
    item.insert("url".to_owned(), Value::from(input.url));
    Some(Value::Object(item))
}

/// The newest rows that `condition` lets through, then the names of their brands.
async fn newest(
    db: &Db,
    condition: impl FnOnce(&mut QueryBuilder<Postgres>),
) -> Result<(Vec<SchemaFeedRow>, HashMap<String, String>), DbError> {
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT l.id, l.title, l.description, l.images, l.price, l.currency, l."priceUnit" AS price_unit,
  l."listingType" AS listing_type, l."subcategorySlug" AS subcategory_slug, l.condition, l.status,
  l."sellerId" AS seller_id, l."brandSlug" AS brand_slug, l.model, l.attributes, l."areaM2" AS area_m2,
  l.year, l."mileageKm" AS mileage_km, l.district, l.city, l."postedAt" AS posted_at,
  l."createdAt" AS created_at, c.slug AS category_slug, c.name AS category_name, s.name AS seller_name,
  s."ownerId" IS NOT NULL AS seller_has_owner, s."officialPartner" AS official_partner,
  p."accountType" AS owner_account_type
FROM "Listing" l
JOIN "Category" c ON c.id = l."categoryId"
JOIN "Seller" s ON s.id = l."sellerId"
LEFT JOIN "Profile" p ON p.id = s."ownerId"
WHERE "#,
    );
    condition(&mut sql);
    sql.push(r#" ORDER BY l."postedAt" DESC, l.id DESC LIMIT "#)
        .push_bind(SCHEMA_FEED_CAP);
    let rows: Vec<SchemaFeedRow> = sql.build_query_as().fetch_all(db).await?;

    let mut slugs: Vec<String> = rows
        .iter()
        .filter_map(|row| row.brand_slug.clone())
        .filter(|slug| !slug.is_empty())
        .collect();
    slugs.sort_unstable();
    slugs.dedup();
    let brands = if slugs.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (String, String)>(
            r#"SELECT slug, name FROM "Brand" WHERE slug = ANY($1)"#,
        )
        .bind(slugs)
        .fetch_all(db)
        .await?
        .into_iter()
        .collect()
    };
    Ok((rows, brands))
}

/// A row's brand name; an empty one is none.
fn brand_of<'a>(row: &SchemaFeedRow, brands: &'a HashMap<String, String>) -> Option<&'a str> {
    let name = row.brand_slug.as_ref().and_then(|slug| brands.get(slug));
    name.map(String::as_str).filter(|name| !name.is_empty())
}

/// `JSON.stringify(item) + "\n"` for every row that has an item.
fn json_lines(items: impl Iterator<Item = Option<Value>>) -> String {
    let mut body = String::new();
    for item in items.flatten() {
        // A parsed or built value always serialises.
        if let Ok(line) = json::stringify(&item) {
            body.push_str(&line);
            body.push('\n');
        }
    }
    body
}

/// `schemaFeedBody`: newest first, capped before the rows without an item drop out, one object for each line.
///
/// # Errors
/// A read that fails.
pub async fn schema_feed_body(
    db: &Db,
    edition: &EditionScope,
    origin: &str,
    now_ms: i64,
) -> Result<String, DbError> {
    let scope = public_feed_scope(db, edition).await?;
    let (rows, brands) = newest(db, |sql| scope.push_where(sql)).await?;
    let today = vn_day(now_ms);
    let items = rows
        .iter()
        .map(|row| schema_feed_item(row, brand_of(row, &brands), origin, &today));
    Ok(json_lines(items))
}

/// `schemamapXml`: one feed. The origin is not escaped.
#[must_use]
pub fn schemamap_xml(origin: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:sf="http://schema.org/schemas/schemafeed/0.1">
  <url>
    <loc>{origin}{SCHEMA_FEED_PATH}</loc>
    <sf:contentType>structuredData/schema.org</sf:contentType>
  </url>
</urlset>
"#
    )
}

#[cfg(test)]
#[path = "schema_feed_tests.rs"]
mod tests;
