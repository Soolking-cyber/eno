//! `src/app/[lang]/hcmc-rent-index/load-rent-reference.ts`; unit `area:admin-rent-reference#1`, note `area-admin-rent-reference-1.md`.
//!
//! The reads behind the dated comparison. Nothing here looks at `RENT_REFERENCE_ASSET`: the callers do. The route
//! `/api/admin/rent-reference` stays in TypeScript (decision 58), so nothing is mounted.

use std::{collections::HashMap, fmt};

use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};
use eno_db::{Db, DbError, DbTime, sqlx};
use indexmap::IndexSet;
use js_compat::text;
use serde::Serialize;
use serde_json::Value;

use crate::hcmc_rent_index_load_rent_index::parse_images as parse_image_list;
use crate::rent_index::{RentRow, dedupe_candidate_ids, is_import_source};
use crate::rent_reference::{RefAggregate, RefInputRow, build_reference_aggregate};
use crate::rent_reference_store::{Approval, approval_history, current_approved, latest_revision};

/// A read of the stored revisions failed.
#[derive(Debug)]
pub struct StoreError(pub eno_core::cx::Error);

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for StoreError {}

impl From<eno_core::cx::Error> for StoreError {
    fn from(error: eno_core::cx::Error) -> Self {
        Self(error)
    }
}

/// A read behind the computation failed, or the edition scope could not be resolved.
#[derive(Debug)]
pub enum LoadError {
    Scope(ScopeError),
    Db(DbError),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<ScopeError> for LoadError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<sqlx::Error> for LoadError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// Ids in one `IN` list.
pub const PHOTO_CHUNK: usize = 5_000;
/// The default of `approvalHistory`.
const HISTORY_LIMIT: i64 = 50;

/// `JSON.parse(json || '[]')`, the strings of an array; anything else is no photographs.
#[must_use]
pub fn parse_images(json: Option<&str>) -> Vec<String> {
    parse_image_list(json.unwrap_or(""))
}

/// The scope's three parts as bind values; a part that is absent filters nothing.
fn scope_binds(scope: &ListingScope) -> (Option<&[String]>, Option<&[String]>, Option<&str>) {
    let seller = scope.seller.as_ref();
    (
        seller.and_then(|s| s.not_in.as_deref()),
        seller.and_then(|s| s.r#in.as_deref()),
        scope.category_not.as_deref(),
    )
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    price: f64,
    price_unit: Option<String>,
    currency: Option<String>,
    listing_type: Option<String>,
    subcategory_slug: Option<String>,
    district: Option<String>,
    #[sqlx(rename = "areaM2")]
    area_m2: Option<f64>,
    seller_id: String,
    attributes: Option<String>,
    affiliate_url: Option<String>,
    posted_at: Option<DbTime>,
    status: String,
    verified: bool,
}

/// Every live HCMC rental, in the order that decides which cross-post is kept.
/// The four patterns are `provinceWhere('Ho Chi Minh')`: the sent spelling on city or location, the others on city.
async fn read_rows(db: &Db, scope: &ListingScope) -> Result<Vec<RefInputRow>, sqlx::Error> {
    let (not_in, allowed, category_not) = scope_binds(scope);
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT l.id, l.price, l."priceUnit", l.currency, l."listingType", l."subcategorySlug", l.district,
                  l."areaM2", l."sellerId", l.attributes, l."affiliateUrl", l."postedAt", l.status, l.verified
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
            WHERE c.slug = 'rentals' AND l.status = 'active' AND l.verified
              AND (l.city LIKE $1 OR l.location LIKE $1 OR l.city LIKE $2 OR l.city LIKE $3 OR l.city LIKE $4)
              AND ($5::text[] IS NULL OR l."sellerId" <> ALL($5))
              AND ($6::text[] IS NULL OR l."sellerId" = ANY($6))
              AND ($7::text IS NULL OR l."categoryId" <> $7)
            ORDER BY l.id ASC"#,
    )
    .bind("%Ho Chi Minh%")
    .bind("%Hồ Chí Minh%")
    .bind("%TP. Hồ Chí Minh%")
    .bind("%Ho Chi Minh City%")
    .bind(not_in)
    .bind(allowed)
    .bind(category_not)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| RefInputRow {
            row: RentRow {
                id: r.id,
                price: r.price,
                price_unit: r.price_unit,
                currency: r.currency,
                listing_type: r.listing_type,
                subcategory_slug: r.subcategory_slug,
                district: r.district,
                area_m2: r.area_m2,
                seller_id: r.seller_id,
                attributes: r.attributes,
            },
            affiliate_url: r.affiliate_url,
            posted_at: r.posted_at.map(DbTime::millis),
            status: r.status,
            verified: r.verified,
        })
        .collect())
}

/// The photographs of the candidates, chunk by chunk. The scope is asked again for each chunk and applied; no other
/// filter is. A candidate that does not come back has no entry.
async fn read_photos(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    candidates: &[String],
) -> Result<HashMap<String, Vec<String>>, LoadError> {
    let mut photos = HashMap::new();
    for chunk in candidates.chunks(PHOTO_CHUNK) {
        let scope = scope.scoped_listing(memo, false).await?;
        let (not_in, allowed, category_not) = scope_binds(&scope);
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(
            r#"SELECT id, images FROM "Listing"
                WHERE id = ANY($1)
                  AND ($2::text[] IS NULL OR "sellerId" <> ALL($2))
                  AND ($3::text[] IS NULL OR "sellerId" = ANY($3))
                  AND ($4::text IS NULL OR "categoryId" <> $4)"#,
        )
        .bind(chunk)
        .bind(not_in)
        .bind(allowed)
        .bind(category_not)
        .fetch_all(db)
        .await?;
        photos.extend(
            rows.into_iter()
                .map(|(id, images)| (id, parse_images(images.as_deref()))),
        );
    }
    Ok(photos)
}

/// The sellers to ask about: each once, as first seen. An import storefront is never asked.
fn partner_ids(rows: &[RefInputRow]) -> Vec<&str> {
    let ids: IndexSet<&str> = rows
        .iter()
        .map(|r| r.row.seller_id.as_str())
        .filter(|id| !is_import_source(id))
        .collect();
    ids.into_iter().collect()
}

/// The official partners among them, id to storefront name.
async fn read_partners(db: &Db, ids: &[&str]) -> Result<HashMap<String, String>, sqlx::Error> {
    let mut names = HashMap::new();
    for chunk in ids.chunks(PHOTO_CHUNK) {
        let partners: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT id, name FROM "Seller" WHERE id = ANY($1) AND "officialPartner""#,
        )
        .bind(chunk)
        .fetch_all(db)
        .await?;
        names.extend(
            partners
                .into_iter()
                .map(|(id, name)| (id, text::trim(&name).to_owned())),
        );
    }
    Ok(names)
}

/// The dated aggregate over what is live now. `now_ms` is the caller's clock, taken before this is called. The reads run
/// one after another, not in one transaction, and nothing is written.
///
/// # Errors
/// The edition scope cannot be resolved, or a read fails.
pub async fn compute_reference_now(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    now_ms: i64,
) -> Result<RefAggregate, LoadError> {
    let rows = read_rows(db, &scope.scoped_listing(memo, false).await?).await?;
    let plain: Vec<RentRow> = rows.iter().map(|r| r.row.clone()).collect();
    let candidates = dedupe_candidate_ids(&plain);
    let photos = read_photos(db, scope, memo, &candidates).await?;
    let partners = read_partners(db, &partner_ids(&rows)).await?;
    Ok(build_reference_aggregate(&rows, now_ms, &photos, &partners))
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicReference {
    pub aggregate: Value,
    pub approval: Approval,
    pub history: Vec<Approval>,
}

async fn read_public(db: &Db) -> Result<Option<PublicReference>, eno_core::cx::Error> {
    let Some((aggregate, approval)) = current_approved(db).await? else {
        return Ok(None);
    };
    Ok(Some(PublicReference {
        aggregate,
        approval,
        history: approval_history(db, HISTORY_LIMIT).await?,
    }))
}

/// The approved revision and its history. `None` when nothing is approved, and when a read fails (logged): the page then
/// shows nothing new.
pub async fn load_public_reference(db: &Db) -> Option<PublicReference> {
    match read_public(db).await {
        Ok(found) => found,
        Err(error) => {
            tracing::error!(%error, "[rent-reference] read failed");
            None
        }
    }
}

/// The members are in the order TypeScript writes them.
#[derive(Clone, Debug, Serialize)]
pub struct PreviewReference {
    pub latest: Option<Value>,
    pub approved: Option<Value>,
    pub approval: Option<Approval>,
    pub history: Vec<Approval>,
}

/// The newest revision beside the approved one, for the staff.
///
/// # Errors
/// Any of the three reads fails.
pub async fn load_preview_reference(db: &Db) -> Result<PreviewReference, StoreError> {
    let (latest, current, history) = tokio::try_join!(
        latest_revision(db),
        current_approved(db),
        approval_history(db, HISTORY_LIMIT)
    )?;
    let (approved, approval) = current.unzip();
    // A stored JSON `null` is JavaScript's `null`, the same as no row.
    Ok(PreviewReference {
        latest: latest.filter(|v| !v.is_null()),
        approved: approved.filter(|v| !v.is_null()),
        approval,
        history,
    })
}

#[cfg(test)]
#[path = "hcmc_rent_index_load_rent_reference_tests.rs"]
mod tests;
