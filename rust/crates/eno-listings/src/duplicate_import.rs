//! `src/lib/duplicate-import.ts`; unit `shared:lib#11`, note `shared-lib-11.md`.
//!
//! An import that repeats an older one of the same seller is `noindex, follow` and not in the sitemap: the same title at the same price, or
//! the same description. The original must be a page that search engines may keep, so no link to another shop and no thin text.
//! ⛔ Imports only: what a member posts is a person's post, however alike two of them are.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::thin_import::{is_import, is_thin_import};
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError};
use eno_db::{Db, DbError, DbTime, float15};

/// The listing in question. `price` may be the raw column or what TypeScript reads from it.
#[derive(Clone, Debug, PartialEq)]
pub struct DuplicateImportRow {
    pub id: String,
    pub seller_id: String,
    pub external_id: Option<String>,
    pub title: String,
    pub price: f64,
    pub description: String,
    pub created_at: DbTime,
}

/// `isDuplicateImport`. Of the copies, 25 are looked at, the lowest ids first.
///
/// # Errors
/// Those of the edition's scope and the database's.
pub async fn is_duplicate_import(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    row: &DuplicateImportRow,
) -> Result<bool, ScopeError> {
    if !is_import(row.external_id.as_deref()) {
        return Ok(false);
    }
    let scope = scope.scoped_listing(memo, false).await?;
    let seller = scope.seller.as_ref();
    // TypeScript asks with the price as it read it, 15 digits.
    let older: Vec<(Option<String>, String)> = sqlx::query_as(
        r#"SELECT "externalId", description FROM "Listing"
           WHERE "sellerId" = $1 AND id <> $2 AND verified AND status = 'active'
             AND "affiliateUrl" IS NULL AND "externalId" IS NOT NULL AND "externalId" NOT LIKE 'fb:%'
             AND ("createdAt" < $3 OR ("createdAt" = $3 AND id < $2))
             AND ((title = $4 AND price = $5) OR ($6 <> '' AND description = $6))
             AND ($7::text[] IS NULL OR "sellerId" = ANY($7))
             AND ($8::text[] IS NULL OR "sellerId" <> ALL($8))
             AND ($9::text IS NULL OR "categoryId" <> $9)
           ORDER BY id LIMIT 25"#,
    )
    .bind(&row.seller_id)
    .bind(&row.id)
    .bind(row.created_at)
    .bind(&row.title)
    .bind(float15(row.price))
    .bind(&row.description)
    .bind(seller.and_then(|seller| seller.r#in.as_deref()))
    .bind(seller.and_then(|seller| seller.not_in.as_deref()))
    .bind(scope.category_not.as_deref())
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    Ok(older
        .iter()
        .any(|(external_id, text)| !is_thin_import(external_id.as_deref(), Some(text))))
}

/// The same rule for the sitemap: the ids of the imports that no older one repeats. `$1` is
/// [`MIN_IMPORT_DESCRIPTION_CHARS`](eno_base::thin_import::MIN_IMPORT_DESCRIPTION_CHARS) as an `i64`; it also keeps empty descriptions
/// from being one group. Without the edition's scope, which the sitemap adds.
pub const KEPT_IMPORTS_SQL: &str = r#"
  SELECT k.id FROM (
    SELECT l.id,
      row_number() OVER (PARTITION BY l."sellerId", l.title, l.price ORDER BY l."createdAt", l.id) AS same_title,
      row_number() OVER (PARTITION BY l."sellerId", md5(l.description) ORDER BY l."createdAt", l.id) AS same_description
    FROM "Listing" l
    WHERE l.verified AND l.status = 'active' AND l."affiliateUrl" IS NULL
      AND l."externalId" IS NOT NULL AND l."externalId" NOT LIKE 'fb:%'
      AND length(l.description) >= $1
  ) k WHERE k.same_title = 1 AND k.same_description = 1"#;

#[cfg(test)]
#[path = "duplicate_import_tests.rs"]
mod tests;
