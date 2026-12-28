//! `src/app/api/listings/ranked-page.ts`; unit `shared:app/api/listings#2`, note `shared-app_api_listings-2.md`.
//!
//! One page of a ranked search: the page's slice of a ranked id list, then the rest of the matches in the feed's order. Both rankers use it.
//! The reads and the edition's scope are other units' files, so they come in through [`PageSource`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::serialize::CardRow;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, Scalar, Test};
use eno_db::BoxFuture;
use std::collections::HashMap;
use std::fmt::Display;
use std::time::Duration;

/// How long one query's ranked ids are reused across its pages. It must outlive the edge's `s-maxage` plus `stale-while-revalidate`.
pub const RANKED_SET_TTL: Duration = Duration::from_secs(900);

/// The reads of a ranked page.
pub trait PageSource: Send + Sync + 'static {
    type Error: Display + Send + Sync + 'static;

    /// `scopedListingWhere(where, { teachers })`.
    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, Self::Error>>;

    /// `findMany({ where, select: LISTING_CARD_SELECT })`: no order, no limit.
    fn cards(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, Self::Error>>;

    /// The same with `orderBy`, `skip` and `take`.
    fn card_page<'a>(
        &'a self,
        where_: ListingWhere,
        order: &'a [ListingOrder],
        skip: usize,
        take: usize,
    ) -> BoxFuture<'a, Result<Vec<CardRow>, Self::Error>>;
}

#[derive(Clone, Debug)]
pub struct PageArgs<'a> {
    pub ranked_ids: &'a [String],
    /// Applied again to the page's ranked rows.
    pub page_where: Option<&'a ListingWhere>,
    /// Everything the query matches; the tail is this without the ranked ids.
    pub tail_where: &'a ListingWhere,
    pub order_by: &'a [ListingOrder],
    pub offset: i64,
    /// `min(limit, 100)` of the request, which has no floor: it may be negative.
    pub limit: i64,
    pub teachers: bool,
}

/// What `feedPagePlan` and `rankedIds.slice` give together, for a `limit` of either sign.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    /// `[start, end)` of the ranked list.
    head: (usize, usize),
    tail_skip: i64,
    tail_take: i64,
}

fn plan(len: usize, offset: i64, limit: i64) -> Plan {
    let r = i64::try_from(len).unwrap_or(i64::MAX);
    if offset >= r {
        return Plan {
            head: (0, 0),
            tail_skip: offset.saturating_sub(r),
            tail_take: limit,
        };
    }
    let end = offset.saturating_add(limit).min(r);
    // `Array.prototype.slice`: a negative index counts from the end.
    let at = |i: i64| {
        let i = if i < 0 { r.saturating_add(i) } else { i };
        usize::try_from(i.clamp(0, r)).unwrap_or(0)
    };
    let (start, stop) = (at(offset), at(end));
    Plan {
        head: (start, stop.max(start)),
        tail_skip: 0,
        tail_take: limit.saturating_sub(end.saturating_sub(offset)),
    }
}

fn ids(list: &[String]) -> Vec<Scalar> {
    list.iter().map(|id| Scalar::Text(id.clone())).collect()
}

/// `pageRankedThenTail`. The page may be short (a ranked row that is gone or out of scope is not replaced).
///
/// # Errors
/// The scope or a read failed.
pub async fn page_ranked_then_tail<S: PageSource>(
    src: &S,
    a: PageArgs<'_>,
) -> Result<Vec<CardRow>, S::Error> {
    let plan = plan(a.ranked_ids.len(), a.offset, a.limit);
    let page_ids = a
        .ranked_ids
        .get(plan.head.0..plan.head.1)
        .unwrap_or_default();
    let mut ranked = Vec::new();
    if !page_ids.is_empty() {
        let id_in = ListingWhere::Is(Column::Id, Test::In(ids(page_ids)));
        let where_ = match a.page_where {
            Some(page) => ListingWhere::And(vec![page.clone(), id_in]),
            None => id_in,
        };
        let rows = src.cards(src.scope(where_, a.teachers).await?).await?;
        // `id IN (…)` returns the rows in any order: back to the ranked one.
        let by_id: HashMap<&str, &CardRow> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
        ranked.extend(
            page_ids
                .iter()
                .filter_map(|id| by_id.get(id.as_str()).map(|r| (*r).clone())),
        );
    }
    if plan.tail_take <= 0 {
        return Ok(ranked);
    }
    let not_ranked = ListingWhere::Is(Column::Id, Test::NotIn(ids(a.ranked_ids)));
    let tail = ListingWhere::And(vec![a.tail_where.clone(), not_ranked]);
    let tail = src.scope(tail, a.teachers).await?;
    let skip = usize::try_from(plan.tail_skip).unwrap_or(0);
    let take = usize::try_from(plan.tail_take).unwrap_or(0);
    ranked.extend(src.card_page(tail, a.order_by, skip, take).await?);
    Ok(ranked)
}

#[cfg(test)]
pub(crate) mod tests;
