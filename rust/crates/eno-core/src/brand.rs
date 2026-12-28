//! `src/lib/brand.ts`: from what a seller or a visitor typed to a brand of the catalogue, which grows by what sellers type.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{
    brand_icons::icon_for_brand,
    brand_normalize::{brand_slugify, levenshtein, normalize_brand},
    thesvg::fetch_thesvg_logo,
};
use eno_db::{Db, DbError, DbTime, cuid};
use eno_fetch::Fetch;
use js_compat::{
    json,
    text::{is_space, trim, utf16_truncate},
};
use serde_json::Value;
use sqlx::postgres::PgQueryResult;

pub use eno_base::taxonomy::{BRAND_CATEGORY_SLUGS, category_has_brand};

const MOST_NAME: usize = 40;

/// The form brands are compared in; `None` for a text that is no usable brand.
fn usable(raw: &str) -> Option<String> {
    // Only a-z and 0-9 are left, so bytes are characters.
    Some(normalize_brand(raw)).filter(|norm| (2..=MOST_NAME).contains(&norm.len()))
}

/// How many letters may differ for a typed name to be the same brand.
fn fuzzy_budget(length: usize) -> usize {
    match length {
        0..=4 => 1,
        5..=8 => 2,
        _ => 3,
    }
}

#[derive(sqlx::FromRow)]
struct Known {
    id: String,
    slug: String,
    normalized: String,
    aliases: String,
}

impl Known {
    fn has_alias(&self, norm: &str) -> bool {
        match json::parse(&self.aliases) {
            Ok(Value::Array(aliases)) => aliases.iter().any(|alias| alias == norm),
            // `includes` of a text looks inside it.
            Ok(Value::String(alias)) => alias.contains(norm),
            _ => false,
        }
    }
}

/// The nearest brand at most `budget` letters away, the first of several.
fn nearest<'a>(all: &'a [Known], norm: &str, budget: usize) -> Option<&'a Known> {
    all.iter()
        .map(|brand| (levenshtein(norm, &brand.normalized, budget), brand))
        .filter(|(distance, _)| *distance <= budget)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, brand)| brand)
}

/// The slug of the brand a seller typed: the same name, a spelling met before, a near spelling (which is then remembered), or a new
/// brand. `None` when the text is no usable brand. It may write, so a handler calls it inside [`Db::run_to_end`].
///
/// # Errors
/// When the brands cannot be read. A write that fails is no error.
pub async fn resolve_brand(db: &Db, raw: &str) -> Result<Option<String>, DbError> {
    let Some(norm) = usable(raw) else {
        return Ok(None);
    };
    if let Some(slug) = slug_of(db, &norm).await? {
        return Ok(Some(slug));
    }
    let all: Vec<Known> =
        sqlx::query_as(r#"SELECT id, slug, normalized, aliases FROM "Brand" ORDER BY id"#)
            .fetch_all(db)
            .await?;
    if let Some(brand) = all.iter().find(|brand| brand.has_alias(&norm)) {
        return Ok(Some(brand.slug.clone()));
    }
    if let Some(brand) = nearest(&all, &norm, fuzzy_budget(norm.len())) {
        remember_spelling(db, brand, norm).await;
        return Ok(Some(brand.slug.clone()));
    }

    let icon = icon_for_brand(&norm);
    let name = match &icon {
        Some(icon) => icon.title.to_string(),
        None => shown_name(raw),
    };
    let mut slug = brand_slugify(&name);
    if slug.is_empty() {
        slug.clone_from(&norm);
    }
    let taken = sqlx::query_scalar::<_, String>(r#"SELECT id FROM "Brand" WHERE slug = $1"#)
        .bind(&slug)
        .fetch_optional(db)
        .await?;
    if taken.is_some() {
        slug = format!("{slug}-{}", norm.get(..4).unwrap_or(&norm));
    }
    let made = sqlx::query(
        r#"INSERT INTO "Brand"(id, slug, name, normalized, aliases, "iconSlug", "listingCount", status, "createdAt")
           VALUES ($1, $2, $3, $4, '[]', $5, 0, 'active', $6)"#,
    )
    .bind(cuid())
    .bind(&slug)
    .bind(name)
    .bind(&norm)
    .bind(icon.map(|icon| icon.slug.to_string()))
    .bind(DbTime::now())
    .execute(db.one_write())
    .await;
    match made {
        Ok(_) => Ok(Some(slug)),
        // Somebody else was first with this name. After any other failure there is none.
        made @ Err(_) => {
            best_effort("a brand was not made", made);
            slug_of(db, &norm).await
        }
    }
}

/// Whether a row was written. A failure is only logged.
fn best_effort(what: &str, written: Result<PgQueryResult, sqlx::Error>) -> bool {
    match written {
        Ok(written) => written.rows_affected() > 0,
        Err(error) => {
            tracing::warn!(error = %DbError::from(error), "[brand] {what}");
            false
        }
    }
}

async fn slug_of(db: &Db, norm: &str) -> Result<Option<String>, DbError> {
    let slug = sqlx::query_scalar(r#"SELECT slug FROM "Brand" WHERE normalized = $1"#).bind(norm);
    Ok(slug.fetch_optional(db).await?)
}

/// What the seller typed, with single spaces, as long as a name may be.
fn shown_name(raw: &str) -> String {
    let words: Vec<&str> = trim(raw)
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    utf16_truncate(&words.join(" "), MOST_NAME)
}

async fn remember_spelling(db: &Db, brand: &Known, norm: String) {
    let Ok(Value::Array(mut aliases)) = json::parse(&brand.aliases) else {
        return;
    };
    aliases.push(Value::String(norm));
    let Ok(aliases) = json::stringify(&aliases) else {
        return;
    };
    // The next seller who types it finds the brand again by its distance.
    let stored = sqlx::query(r#"UPDATE "Brand" SET aliases = $2 WHERE id = $1"#)
        .bind(&brand.id)
        .bind(aliases)
        .execute(db.one_write())
        .await;
    best_effort("a spelling was not stored", stored);
}

/// Whether a search names a brand: the same name, a remembered spelling, or at most `max_dist` letters away. Writes nothing, and a hidden
/// brand is none. Every caller names its `max_dist`; with 2 some ordinary words become brands.
///
/// # Errors
/// When the brands cannot be read.
pub async fn match_brand(db: &Db, raw: &str, max_dist: usize) -> Result<Option<String>, DbError> {
    let Some(norm) = usable(raw) else {
        return Ok(None);
    };
    let exact: Option<(String, String)> =
        sqlx::query_as(r#"SELECT slug, status FROM "Brand" WHERE normalized = $1"#)
            .bind(&norm)
            .fetch_optional(db)
            .await?;
    if let Some((slug, status)) = exact {
        return Ok((status == "active").then_some(slug));
    }
    let all: Vec<Known> = sqlx::query_as(
        r#"SELECT id, slug, normalized, aliases FROM "Brand" WHERE status = 'active' ORDER BY id"#,
    )
    .fetch_all(db)
    .await?;
    if let Some(brand) = all.iter().find(|brand| brand.has_alias(&norm)) {
        return Ok(Some(brand.slug.clone()));
    }
    let budget = fuzzy_budget(norm.len()).min(max_dist);
    if budget == 0 {
        return Ok(None);
    }
    Ok(nearest(&all, &norm, budget).map(|brand| brand.slug.clone()))
}

/// The number the list of brands is ordered by. Best effort.
pub async fn bump_brand_count(db: &Db, slug: &str, delta: i32) {
    let counted =
        sqlx::query(r#"UPDATE "Brand" SET "listingCount" = "listingCount" + $2 WHERE slug = $1"#)
            .bind(slug)
            .bind(delta)
            .execute(db.one_write())
            .await;
    best_effort("a count was not changed", counted);
}

/// Looks for a logo for a brand that has none, or for any brand with `force`. `true` when one was stored. For after the answer: it asks
/// another site.
///
/// # Errors
/// When the brand cannot be read.
pub async fn enrich_brand_logo_if_missing(
    db: &Db,
    fetch: &Fetch,
    slug: &str,
    force: bool,
) -> Result<bool, DbError> {
    let Some((name, normalized)) = wants_logo(db, slug, force).await? else {
        return Ok(false);
    };
    Ok(
        match fetch_thesvg_logo(fetch, &name, slug, &normalized).await {
            Some(svg) => store_logo(db, slug, &svg).await,
            None => false,
        },
    )
}

/// The name and the compared form of a brand to look for.
async fn wants_logo(db: &Db, slug: &str, force: bool) -> Result<Option<(String, String)>, DbError> {
    let brand: Option<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT name, normalized, "iconSlug", "logoPath" FROM "Brand" WHERE slug = $1"#,
    )
    .bind(slug)
    .fetch_optional(db)
    .await?;
    Ok(brand.and_then(|(name, normalized, icon, logo)| {
        let has_one = icon.is_some_and(|icon| !icon.is_empty())
            || logo.is_some_and(|logo| !trim(&logo).is_empty());
        (force || !has_one).then_some((name, normalized))
    }))
}

async fn store_logo(db: &Db, slug: &str, svg: &str) -> bool {
    let stored =
        sqlx::query(r#"UPDATE "Brand" SET "logoPath" = $2, "curatedAt" = $3 WHERE slug = $1"#)
            .bind(slug)
            .bind(svg)
            .bind(DbTime::now())
            .execute(db.one_write())
            .await;
    best_effort("a logo was not stored", stored)
}

#[cfg(test)]
#[path = "brand_tests.rs"]
pub(crate) mod tests;
