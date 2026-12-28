//! `src/lib/core/business-rail.ts`: the home page's "Outstanding businesses", one listing for each storefront.
//!
//! Only listings dealt on eno, and never a teacher. Both rules choose the storefronts too, so that nobody takes a place without a card.

#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, fmt::Display};

use eno_base::types::SerializedListing;
use eno_core::{
    cx::Error,
    edition_scope::{EditionScope, ListingScope, RequestMemo},
};
use eno_db::{Db, DbError, DbTime};
use sqlx::{Postgres, QueryBuilder};

use crate::{
    c_category_category_data::push_scope,
    in_app_listing::push_in_app_only,
    rail_listing::{RailListing, rail_listing},
    serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow, serialize_listing},
};

/// A storefront of the rail: a business account, or trust of 110 and more. `s` is the seller, `p` its owner.
const FEATURED: &str = r#"(p."accountType" = 'business' OR s."trustScore" >= 110)"#;

/// The most viewed listing of the twelve storefronts with the most trust.
///
/// # Errors
/// Those of the edition's scope and the database's, and a listing whose pictures are no list.
pub async fn top_business_listings(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
) -> Result<Vec<RailListing>, Error> {
    let top = top(db, scope, memo, DbTime::now()).await?;
    Ok(top.into_iter().map(rail_listing).collect())
}

/// The cards of `ids`, in that order. An id answers only while its listing could stand in the rail; its rank is not asked again.
///
/// # Errors
/// As [`top_business_listings`].
pub async fn business_rail_cards(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    ids: &[String],
) -> Result<Vec<RailListing>, Error> {
    let cards = by_id(db, scope, memo, ids, DbTime::now()).await?;
    Ok(cards.into_iter().map(rail_listing).collect())
}

async fn top(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    now: DbTime,
) -> Result<Vec<SerializedListing>, Error> {
    let scope = scope.scoped_listing(memo, false).await.map_err(other)?;
    let mut q = QueryBuilder::new(format!(
        r#"SELECT {LISTING_COLUMNS} FROM {LISTING_FROM} JOIN (
             SELECT f."trustScore", f."reviewCount", f.id AS "sellerId", best.id FROM (
               SELECT s.id, s."trustScore", s."reviewCount" FROM "Seller" s LEFT JOIN "Profile" p ON p.id = s."ownerId"
               WHERE {FEATURED} AND EXISTS (SELECT 1 FROM "Listing" l WHERE l."sellerId" = s.id AND "#
    ));
    push_live(&mut q, &scope);
    q.push(
        r#") ORDER BY s."trustScore" DESC, s."reviewCount" DESC, s.id DESC LIMIT 12) f
             CROSS JOIN LATERAL (SELECT l.id FROM "Listing" l WHERE l."sellerId" = f.id AND "#,
    );
    push_live(&mut q, &scope);
    q.push(
        r#" ORDER BY l.views DESC, l."postedAt" DESC, l.id DESC LIMIT 1) best
           ) top ON top.id = l.id ORDER BY top."trustScore" DESC, top."reviewCount" DESC, top."sellerId" DESC"#,
    );
    let rows: Vec<ListingRow> = q
        .build_query_as()
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    rows.into_iter().map(|row| card(row, now)).collect()
}

/// ⚠️ The rail does not read the owner's photo, so a shop without a picture of its own has none here, unlike on its page.
fn card(mut row: ListingRow, now: DbTime) -> Result<SerializedListing, Error> {
    if let Some(owner) = &mut row.owner {
        owner.avatar_url = None;
    }
    serialize_listing(&row, now).map_err(other)
}

async fn by_id(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    ids: &[String],
    now: DbTime,
) -> Result<Vec<SerializedListing>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let scope = scope.scoped_listing(memo, false).await.map_err(other)?;
    let mut q = QueryBuilder::new(format!(
        "SELECT {LISTING_COLUMNS} FROM {LISTING_FROM} WHERE {FEATURED} AND l.id = ANY("
    ));
    q.push_bind(ids);
    q.push(") AND ");
    push_live(&mut q, &scope);
    let rows: Vec<ListingRow> = q
        .build_query_as()
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    let rows: HashMap<&str, &ListingRow> = rows.iter().map(|row| (row.id.as_str(), row)).collect();
    ids.iter()
        .filter_map(|id| rows.get(id.as_str()))
        .map(|row| card((*row).clone(), now))
        .collect()
}

/// What a shelf of the home page may show of `"Listing" l`: live, dealt on eno, of this edition and no teacher.
pub(crate) fn push_live(q: &mut QueryBuilder<Postgres>, scope: &ListingScope) {
    q.push("l.verified AND l.status = 'active' AND ");
    push_in_app_only(q, "l");
    push_scope(q, scope);
}

pub(crate) fn other(error: impl Display) -> Error {
    Error::Other(error.to_string())
}

#[cfg(test)]
#[path = "business_rail_tests.rs"]
mod tests;
