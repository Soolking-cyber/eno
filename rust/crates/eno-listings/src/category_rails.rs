//! `src/lib/core/category-rails.ts`: the home page's shelves, one for each category. The owner's order comes first, then demand.
//!
//! Only listings dealt on eno, both where the categories are ranked and where the shelves are filled: a category must not win its place
//! with rows it cannot show.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_ai::translate::localize_listing_titles;
use eno_base::{
    category_lead::category_lead_rank, retired_categories::is_retired_nav_category,
    types::SerializedListingCard,
};
use eno_core::{
    cx::Error,
    edition_scope::{EditionScope, ListingScope, RequestMemo},
};
use eno_db::{BoxFuture, Db, DbError, DbTime};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Serialize;
use serde_json::Value;
use sqlx::QueryBuilder;

use crate::{
    business_rail::{other, push_live},
    feed_diversity::{Diversifiable, RailOptions, RailRow, crowding_sellers, diversify_rail},
    serialize::{CardRow, LISTING_FROM, SHELF_COLUMNS, serialize_listing_card},
};

const PER_RAIL: usize = 8;
const MAX_RAILS: usize = 10;
/// A shelf with fewer is not shown.
const MIN_LISTINGS: usize = 4;
/// What a shelf chooses its cards from: the best eight alone were often one seller's eight variants of one telephone.
const RAIL_POOL: usize = 40;
/// How many shelves are read at once (decision 5).
const AT_ONCE: usize = 4;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CategoryRailRow {
    pub slug: String,
    pub listings: Vec<SerializedListingCard>,
}

pub struct RailOpts<'a> {
    /// What the page shows above the shelves. They leave it out while they keep [`MIN_LISTINGS`] cards; a failure excludes nothing. It is
    /// awaited beside the shelves' own reads.
    pub exclude_ids: Option<BoxFuture<'a, Result<Vec<String>, Error>>>,
    pub per_rail: usize,
}

impl Default for RailOpts<'_> {
    fn default() -> Self {
        Self {
            exclude_ids: None,
            per_rail: PER_RAIL,
        }
    }
}

/// The shelves. ⛔ `only_title_lang` comes from the caller's address, never from a cookie: caches keep the answer for everybody.
///
/// # Errors
/// Those of the edition's scope and the database's, and a listing whose pictures are no list.
pub async fn home_category_rails(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    only_title_lang: Option<&str>,
    opts: RailOpts<'_>,
) -> Result<Vec<CategoryRailRow>, Error> {
    rails(db, scope, memo, only_title_lang, opts, DbTime::now()).await
}

pub(crate) async fn rails(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    only_title_lang: Option<&str>,
    opts: RailOpts<'_>,
    now: DbTime,
) -> Result<Vec<CategoryRailRow>, Error> {
    let take = opts.per_rail;
    let pools = async {
        let scope = scope.scoped_listing(memo, false).await.map_err(other)?;
        let scope = &scope;
        stream::iter(ranked(db, scope).await?)
            .map(|shelf| pool(db, scope, shelf, take, now))
            .buffered(AT_ONCE)
            .try_collect::<Vec<Pool>>()
            .await
    };
    let above = async {
        let ids = match opts.exclude_ids {
            Some(ids) => ids.await.unwrap_or_default(),
            None => Vec::new(),
        };
        Ok(HashSet::from_iter(ids))
    };
    let (pools, above): (_, HashSet<String>) = tokio::try_join!(pools, above)?;

    let mut slugs = Vec::with_capacity(pools.len());
    let mut cards = Vec::new();
    for pool in pools {
        let shelf = pool.shelf(&above, take);
        slugs.push((pool.slug, shelf.len()));
        cards.extend(shelf);
    }
    // One question for the titles of all shelves.
    let mut cards = localize_listing_titles(db, cards, only_title_lang)
        .await
        .into_iter();
    let row = |(slug, len)| CategoryRailRow {
        slug,
        listings: cards.by_ref().take(len).collect(),
    };
    Ok(slugs.into_iter().map(row).collect())
}

/// `(id, slug)` of the categories that get a shelf, in their order.
async fn ranked(db: &Db, scope: &ListingScope) -> Result<Vec<(String, String)>, DbError> {
    let mut q = QueryBuilder::new(
        r#"SELECT c.id, c.slug FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE "#,
    );
    push_live(&mut q, scope);
    q.push(" GROUP BY c.id HAVING count(*) >= ");
    q.push(MIN_LISTINGS);
    q.push(r#" ORDER BY sum(l.views) + 5 * sum(l."contactCount") DESC, count(*) DESC, c.id"#);
    let mut found: Vec<(String, String)> = q.build_query_as().fetch_all(db).await?;
    // Before the cut, so that the next category takes the place.
    found.retain(|(_, slug)| !is_retired_nav_category(Some(slug)));
    found.sort_by_key(|(_, slug)| category_lead_rank(slug));
    found.truncate(MAX_RAILS);
    found.retain(|(_, slug)| !slug.is_empty());
    Ok(found)
}

/// What one shelf chooses from.
struct Pool {
    slug: String,
    cards: Vec<SerializedListingCard>,
    /// Some sellers alone filled the first read.
    crowded: bool,
}

async fn pool(
    db: &Db,
    scope: &ListingScope,
    (category, slug): (String, String),
    take: usize,
    now: DbTime,
) -> Result<Pool, Error> {
    let mut cards = best(db, scope, &category, &[], now).await?;
    let crowding = if cards.len() == RAIL_POOL {
        crowding_sellers(&cards, take, 2)
    } else {
        Vec::new()
    };
    if !crowding.is_empty() {
        let mut more = best(db, scope, &category, &crowding, now).await?;
        more.retain(|card| cards.iter().all(|have| have.id != card.id));
        cards.extend(more);
    }
    Ok(Pool {
        slug,
        cards,
        crowded: !crowding.is_empty(),
    })
}

/// The best [`RAIL_POOL`] of a category, without the sellers of `without`.
async fn best(
    db: &Db,
    scope: &ListingScope,
    category: &str,
    without: &[String],
    now: DbTime,
) -> Result<Vec<SerializedListingCard>, Error> {
    let mut q = QueryBuilder::new(format!(
        r#"SELECT {SHELF_COLUMNS} FROM {LISTING_FROM} WHERE l."categoryId" = "#
    ));
    q.push_bind(category);
    q.push(r#" AND l."sellerId" <> ALL("#);
    q.push_bind(without);
    q.push(") AND ");
    push_live(&mut q, scope);
    q.push(r#" ORDER BY l."rankScore" DESC, l.views DESC, l.id DESC LIMIT "#);
    q.push(RAIL_POOL);
    let rows: Vec<CardRow> = q
        .build_query_as()
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
    let cards = rows.iter().map(|row| serialize_listing_card(row, now));
    cards.collect::<Result<_, _>>().map_err(other)
}

impl Pool {
    fn shelf(&self, above: &HashSet<String>, take: usize) -> Vec<SerializedListingCard> {
        let mut cards = self.cards.clone();
        cards.retain(|card| !above.contains(&card.id));
        if cards.len() < MIN_LISTINGS {
            cards.clone_from(&self.cards);
        }
        let options = RailOptions {
            min: MIN_LISTINGS,
            fill_capped: self.crowded,
            ..RailOptions::new(take)
        };
        diversify_rail(cards, options)
    }
}

impl Diversifiable for SerializedListingCard {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.seller_id)
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.subcategory_slug.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        Some(&self.listing_type)
    }
    fn condition(&self) -> Option<&str> {
        self.condition.as_deref()
    }
    fn category_slug(&self) -> Option<&str> {
        Some(&self.category.slug)
    }
}

impl RailRow for SerializedListingCard {
    fn cover(&self) -> Option<&str> {
        self.images.first().and_then(Value::as_str)
    }
    fn brand_slug(&self) -> Option<&str> {
        self.brand_slug.as_deref()
    }
    fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }
}

#[cfg(test)]
#[path = "category_rails_tests.rs"]
mod tests;
