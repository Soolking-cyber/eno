//! `src/lib/duplicate-guard.ts`; unit `shared:lib#11`, note `shared-lib-11.md`.
//!
//! A seller may not post a product again while a copy of it is live. Only the seller's own active listings count. Any one of these is a
//! duplicate: most of the same photos in the same category; the same title there at a price within 25 %; nearly the same whole text with a
//! similar title at a price within 10 %. A business that is known in the tax register is held to the exact repost only, because a catalogue
//! is made of nearly equal rows. The measurements behind the numbers stand in the TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use std::{borrow::Cow, collections::HashSet};

use eno_base::fold::fold;
use eno_base::image_hash::is_image_repost;
use eno_core::catalogue_seller::DeskScope;
use eno_core::catalogue_seller::is_verified_catalogue_seller;
use eno_db::{Db, DbError, float15};
use indexmap::IndexMap;
use js_compat::{json, value};
use serde_json::Value;

/// The listing about to be made.
#[derive(Clone, Debug)]
pub struct DuplicateInput<'a> {
    pub seller_id: &'a str,
    pub category_id: &'a str,
    pub title: &'a str,
    /// As the create will store it.
    pub search_text: &'a str,
    pub price: f64,
    /// The stored addresses, which carry the photo's hash.
    pub images: &'a [String],
    /// Its facets. Another value than the live listing's is another product.
    pub attributes: Option<&'a IndexMap<String, String>>,
    pub exclude_id: Option<&'a str>,
}

/// The live listing that is posted again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateMatch {
    pub id: String,
    pub title: String,
}

/// Share of common words that makes two titles the same.
const TITLE_SAME: f64 = 0.9;
/// The least share of common words when the whole text decides.
const TITLE_NEAR: f64 = 0.7;
const TEXT_SAME: f64 = 0.95;
const PRICE_TITLE: f64 = 0.25;
const PRICE_TEXT: f64 = 0.1;
const PRICE_EXACT: f64 = 0.02;
/// The threshold of `isImageRepost`: bits in which two hashes of one photo may differ.
const SAME_PHOTO: u32 = 10;

#[derive(sqlx::FromRow)]
struct Live {
    id: String,
    title: String,
    price: f64,
    category_id: String,
    images: String,
    attributes: Option<String>,
    score: f32,
}

fn price_delta(a: f64, b: f64) -> f64 {
    (a - b).abs() / a.max(b).max(1.0)
}

/// The number TypeScript reads from a `real`: the server writes six digits. 0.95 is stored a little below 0.95 and must still reach it.
fn score6(score: f32) -> f64 {
    let score = f64::from(score);
    format!("{score:.5e}").parse().unwrap_or(score)
}

fn parse_images(text: &str) -> Vec<String> {
    let Ok(Value::Array(items)) = json::parse(text) else {
        return Vec::new();
    };
    let text = |item| match item {
        Value::String(s) => Some(s),
        _ => None,
    };
    items.into_iter().filter_map(text).collect()
}

fn words(folded: &str) -> HashSet<&str> {
    folded.split(' ').filter(|word| !word.is_empty()).collect()
}

/// The words of both titles: how many each has and how many they share.
fn title_words(a: &str, b: &str) -> (usize, usize, usize) {
    let (a, b) = (fold(a), fold(b));
    let (a, b) = (words(&a), words(&b));
    (a.len(), b.len(), a.intersection(&b).count())
}

/// Order and repetition do not count. Deliberately lenient: a word more is another product ("Airport Transfer SUV").
fn same_words((a, b, both): (usize, usize, usize)) -> bool {
    a > 0 && a == b && a == both
}

fn jaccard((a, b, both): (usize, usize, usize)) -> f64 {
    if a == 0 || b == 0 {
        return 0.0;
    }
    both as f64 / (a + b - both) as f64
}

/// An own property of stored attributes, as `Object.hasOwn` sees them: an array has its places and its length. An empty one counts as no
/// attributes.
fn own<'a>(stored: &'a Value, key: &str) -> Option<Cow<'a, Value>> {
    match stored {
        Value::Object(fields) => fields.get(key).map(Cow::Borrowed),
        Value::Array(items) if items.is_empty() => None,
        Value::Array(items) if key == "length" => Some(Cow::Owned(Value::from(items.len()))),
        Value::Array(items) => {
            let at: usize = key
                .parse()
                .ok()
                .filter(|at: &usize| at.to_string() == key)?;
            items.get(at).map(Cow::Borrowed)
        }
        _ => None,
    }
}

/// Do both name a facet and disagree about it? A facet that only one side has says nothing, or one more field would switch the guard off;
/// neither do attributes that cannot be read.
fn differs_by_facet(new: Option<&IndexMap<String, String>>, stored: Option<&str>) -> bool {
    let (Some(new), Some(stored)) = (new, stored) else {
        return false;
    };
    let Ok(stored) = json::parse(stored) else {
        return false;
    };
    new.iter().any(|(key, value)| {
        own(&stored, key).is_some_and(|had| {
            let had = Some(&*had).filter(|had| !had.is_null());
            had.map_or_else(String::new, |had| value::to_text(Some(had))) != *value
        })
    })
}

/// `findDuplicateListing`. Never an error: a failed scan is logged and lets the post through.
pub async fn find_duplicate_listing(
    db: &Db,
    desks: &DeskScope,
    input: DuplicateInput<'_>,
) -> Option<DuplicateMatch> {
    let exact_only = is_verified_catalogue_seller(db, desks, input.seller_id)
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, "[duplicate-guard] exemption lookup failed (applying the full guard)");
            false
        });
    let rows = if exact_only {
        same_price(db, &input).await
    } else {
        most_similar(db, &input).await
    };
    rows.inspect_err(
        |error| tracing::error!(%error, "[duplicate-guard] check failed (allowing post)"),
    )
    .ok()?
    .into_iter()
    .find(|row| is_duplicate(&input, row, exact_only))
    .map(|row| DuplicateMatch {
        id: row.id,
        title: row.title,
    })
}

/// Everything the exact rule could accept. The upper edge is `price / (1 - p)` because [`price_delta`] divides by the larger price.
async fn same_price(db: &Db, input: &DuplicateInput<'_>) -> Result<Vec<Live>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT id, title, price, "categoryId" AS category_id, images, attributes, 0::float4 AS score
           FROM "Listing"
           WHERE "sellerId" = $1 AND status = 'active' AND "categoryId" = $2 AND price BETWEEN $3 AND $4
             AND ($5::text IS NULL OR id <> $5)
           ORDER BY id"#,
    )
    .bind(input.seller_id)
    .bind(input.category_id)
    .bind((input.price * (1.0 - PRICE_EXACT)).floor())
    .bind((input.price / (1.0 - PRICE_EXACT)).ceil())
    .bind(input.exclude_id.filter(|id| !id.is_empty()))
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// The 25 listings whose text is closest.
async fn most_similar(db: &Db, input: &DuplicateInput<'_>) -> Result<Vec<Live>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT id, title, price, "categoryId" AS category_id, images, attributes, similarity("searchText", $2) AS score
           FROM "Listing"
           WHERE "sellerId" = $1 AND status = 'active' AND ($3::text IS NULL OR id <> $3)
           ORDER BY score DESC, id
           LIMIT 25"#,
    )
    .bind(input.seller_id)
    .bind(input.search_text)
    .bind(input.exclude_id.filter(|id| !id.is_empty()))
    .fetch_all(db)
    .await?;
    Ok(rows)
}

fn is_duplicate(input: &DuplicateInput<'_>, row: &Live, exact_only: bool) -> bool {
    if differs_by_facet(input.attributes, row.attributes.as_deref()) {
        return false;
    }
    let same_category = row.category_id == input.category_id;
    let price = price_delta(input.price, float15(row.price));
    let words = title_words(input.title, &row.title);
    if exact_only {
        return same_category && same_words(words) && price <= PRICE_EXACT;
    }
    let title = jaccard(words);
    let same_photos = || {
        !input.images.is_empty()
            && is_image_repost(input.images, &parse_images(&row.images), SAME_PHOTO)
    };
    same_category && (same_photos() || title >= TITLE_SAME && price <= PRICE_TITLE)
        // As in TypeScript, the category does not count here.
        || score6(row.score) >= TEXT_SAME && title >= TITLE_NEAR && price <= PRICE_TEXT
}

#[cfg(test)]
#[path = "duplicate_guard_tests.rs"]
mod tests;
