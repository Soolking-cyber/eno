//! `src/lib/core/related-rail.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
//!
//! Under a search that found one to seven things: more of the same kind, in the same answer. Linked listings are in it (owner, 2026-11-09).
//!
//! ⚠️ The answer is kept at the edge by its address, so nothing here may depend on who asks. The shops a viewer blocked come in the address.
//!
//! The scope of the edition, the SQL of a [`ListingWhere`] and the choice of the rail are other units' work, so the reads come in through
//! [`RailSource`].
#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt::Display, future::Future, time::Duration};

use eno_base::{
    listing_where::{Column, ListingWhere, Scalar, Test},
    taxonomy::subcategories_for,
    teachers_constants::TEACHERS_CATEGORY_SLUG,
    types::SerializedListingCard,
};
use eno_db::{BoxFuture, DbTime};
use indexmap::IndexMap;
use serde::Serialize;

use crate::serialize::{BadImages, CardRow, serialize_listing_card};

pub const RELATED_MAX_TOTAL: i64 = 7;
/// With fewer cards the rail would be a void.
pub const RELATED_MIN: usize = 3;
/// How long the answer waits for its rail.
pub const RELATED_DEADLINE: Duration = Duration::from_millis(300);

const POOL: i64 = 48;
const TAKE: usize = 12;

/// The categories in which the whole aisle is "more of the same". Measured, one by one: never a mixed aisle.
pub const WIDEN_TO_CATEGORY: [&str; 1] = ["electronics"];

/// The reads of [`related_rail`].
pub trait RailSource: Sync {
    type Error: From<BadImages> + Display + Send;

    /// `scopedListingWhere(where)`: teachers stay out.
    fn scope(&self, where_: ListingWhere) -> BoxFuture<'_, Result<ListingWhere, Self::Error>>;

    /// `pickRailIds(scoped, TRENDING_ORDER, { pool, take, excludeIds })`, `scoped` being the result of [`RailSource::scope`] or narrower.
    fn pick<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, Self::Error>>;

    /// `findMany({ where, select: LISTING_CARD_SELECT })`, in any order.
    fn cards(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, Self::Error>>;
}

/// `work`, or `fallback` once `limit` is over. ⚠️ The work goes on then, in a task of its own, and nobody sees how it ends: it logs its own
/// failures. A `work` that gives a `Result` hands its error on when it fails in time.
pub async fn within_deadline<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
    limit: Duration,
    fallback: T,
) -> T {
    match tokio::time::timeout(limit, tokio::spawn(work)).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(error)) => {
            tracing::error!(%error, op = "feed.related-rail");
            fallback
        }
        Err(_) => fallback,
    }
}

/// One subcategory of one category, or the whole category: then the three `sub` fields are null.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedRail {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
    pub subcategory: Option<String>,
    pub sub_name: Option<String>,
    pub sub_name_vi: Option<String>,
    pub listings: Vec<SerializedListingCard>,
}

/// What the rail needs to know of a row of the answer.
#[derive(Clone, Copy, Debug)]
pub struct AnswerRow<'a> {
    pub id: &'a str,
    pub category_slug: Option<&'a str>,
    pub subcategory_slug: Option<&'a str>,
}

impl<'a> From<&'a CardRow> for AnswerRow<'a> {
    fn from(row: &'a CardRow) -> Self {
        Self {
            id: &row.id,
            category_slug: Some(&row.category.slug),
            subcategory_slug: row.subcategory_slug.as_deref(),
        }
    }
}

/// The first page of a search with words that found one to seven things.
#[must_use]
pub fn wants_related_rail(offset: i64, q: Option<&str>, total: i64) -> bool {
    offset == 0
        && q.is_some_and(|q| !js_compat::text::trim(q).is_empty())
        && (1..=RELATED_MAX_TOTAL).contains(&total)
}

fn named(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

/// The category asked for, else that of most rows. ⛔ Never teachers: people are not "more of the same".
#[must_use]
pub fn related_category_slug<'a>(
    rows: &[AnswerRow<'a>],
    requested: Option<&'a str>,
) -> Option<&'a str> {
    named(requested)
        .filter(|slug| *slug != "all")
        .or_else(|| modal(rows.iter().map(|row| row.category_slug)))
        .filter(|slug| *slug != TEACHERS_CATEGORY_SLUG)
}

/// The subcategory asked for, else that of most rows in the category.
#[must_use]
pub fn related_subcategory_slug<'a>(
    rows: &[AnswerRow<'a>],
    category: &str,
    requested: Option<&'a str>,
) -> Option<&'a str> {
    let here = |row: &&AnswerRow<'a>| row.category_slug == Some(category);
    named(requested).or_else(|| modal(rows.iter().filter(here).map(|row| row.subcategory_slug)))
}

/// The most frequent value; of two, the one seen first, which is the best row's.
fn modal<'a>(values: impl Iterator<Item = Option<&'a str>>) -> Option<&'a str> {
    let mut counts = IndexMap::<&str, usize>::new();
    for value in values.filter_map(named) {
        *counts.entry(value).or_default() += 1;
    }
    let mut best = None;
    for (value, count) in counts {
        if best.is_none_or(|(_, most)| count > most) {
            best = Some((value, count));
        }
    }
    best.map(|(value, _)| value)
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

fn texts<'a>(values: impl IntoIterator<Item = &'a String>) -> Vec<Scalar> {
    values.into_iter().cloned().map(Scalar::Text).collect()
}

/// More of the kind of `rows`, the answer. `None`: the page shows what is popular everywhere.
///
/// The whole category is read only where [`WIDEN_TO_CATEGORY`] allows it, nobody asked for a subcategory, and the subcategory has too little
/// or cannot be read; one read after the other.
///
/// # Errors
/// Those of `source`.
pub async fn related_rail<S: RailSource>(
    source: &S,
    rows: &[AnswerRow<'_>],
    category: Option<&str>,
    subcategory: Option<&str>,
    hidden_seller_ids: &[String],
    now: DbTime,
) -> Result<Option<RelatedRail>, S::Error> {
    let Some(slug) = related_category_slug(rows, category) else {
        return Ok(None);
    };
    let live = ListingWhere::And(vec![
        is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        is(
            Column::Status,
            Test::Equals(Scalar::Text("active".to_owned())),
        ),
        ListingWhere::CategorySlug(vec![slug.to_owned()]),
    ]);
    let mut base = source.scope(live).await?;
    if !hidden_seller_ids.is_empty() {
        let hidden = is(Column::SellerId, Test::NotIn(texts(hidden_seller_ids)));
        base = ListingWhere::And(vec![base, hidden]);
    }
    // A rail of "Other" says nothing.
    let sub = related_subcategory_slug(rows, slug, subcategory)
        .filter(|sub| !sub.ends_with("-other"))
        .and_then(|sub| subcategories_for(slug).iter().find(|def| def.slug == sub));
    let widens = WIDEN_TO_CATEGORY.contains(&slug) && named(subcategory).is_none();
    let exclude: Vec<String> = rows.iter().map(|row| row.id.to_owned()).collect();
    let rail = |listings: Vec<SerializedListingCard>| {
        let first = listings
            .first()
            .filter(|_| listings.len() >= RELATED_MIN)?
            .category
            .clone();
        Some(RelatedRail {
            slug: slug.to_owned(),
            name: first.name,
            name_vi: first.name_vi,
            subcategory: None,
            sub_name: None,
            sub_name_vi: None,
            listings,
        })
    };
    if let Some(sub) = sub {
        let of_sub = is(
            Column::SubcategorySlug,
            Test::Equals(Scalar::Text(sub.slug.clone())),
        );
        let narrow = ListingWhere::And(vec![base.clone(), of_sub]);
        let found = match cards_for(source, narrow, &exclude, now).await {
            Err(error) if widens => {
                tracing::error!(%error, op = "feed.related-rail.subcategory");
                Vec::new()
            }
            found => found?,
        };
        if let Some(rail) = rail(found) {
            return Ok(Some(RelatedRail {
                subcategory: Some(sub.slug.clone()),
                sub_name: Some(sub.name.clone()),
                sub_name_vi: Some(sub.name_vi.clone()),
                ..rail
            }));
        }
    }
    if !widens {
        return Ok(None);
    }
    Ok(rail(cards_for(source, base, &exclude, now).await?))
}

/// The cards of the rail's choice, in its order. A row that is gone by the second read is left out.
async fn cards_for<S: RailSource>(
    source: &S,
    scoped: ListingWhere,
    exclude: &[String],
    now: DbTime,
) -> Result<Vec<SerializedListingCard>, S::Error> {
    let ids = source.pick(scoped.clone(), POOL, TAKE, exclude).await?;
    if ids.len() < RELATED_MIN {
        return Ok(Vec::new());
    }
    let among = is(Column::Id, Test::In(texts(&ids)));
    let found = source.cards(ListingWhere::And(vec![scoped, among])).await?;
    ids.iter()
        .filter_map(|id| found.iter().find(|row| row.id == *id))
        .map(|row| serialize_listing_card(row, now).map_err(S::Error::from))
        .collect()
}

#[cfg(test)]
#[path = "related_rail_tests.rs"]
mod tests;
