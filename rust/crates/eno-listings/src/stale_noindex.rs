//! `src/lib/stale-noindex.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! May a page with few listings say `noindex`? Only when it was under its floor for the whole window: Google comes back to such a page
//! slowly, so a short dip must not cost weeks. What left the page inside the window is counted, never what is on it.
//!
//! The scope of the edition and the SQL of a [`ListingWhere`] are other units' work, so the read comes in through [`Departures`].

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{
    index_floor::{below_floor_through_window, stale_window_start_ms},
    listing_where::{Column, ListingWhere, Scalar, Test},
};
use eno_db::{BoxFuture, DbTime};

/// The two reads of [`stale_below_floor`].
pub trait Departures: Sync {
    type Error;

    /// `scopedListingWhere(where, { teachers })`. An error of it is the answer: nothing is counted without the scope.
    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, Self::Error>>;

    /// `count({ where, take })`: the rows of `"Listing"`, counted no further than `take`.
    fn count(&self, where_: ListingWhere, take: i64) -> BoxFuture<'_, Result<i64, Self::Error>>;
}

/// True when the page of `where_`, which holds `live` listings now, has held fewer than `floor` for the whole window. `teachers`: the page
/// is the teachers' own.
///
/// # Errors
/// Those of `source`. TypeScript lets the page fail then, too.
pub async fn stale_below_floor<S: Departures>(
    source: &S,
    where_: ListingWhere,
    live: i64,
    floor: i64,
    now_ms: i64,
    teachers: bool,
) -> Result<bool, S::Error> {
    if !below_floor_through_window(live, 0, floor) {
        return Ok(false);
    }
    // No such moment: nothing is proved, and the page stays.
    let Some(since) = DbTime::from_millis(stale_window_start_ms(now_ms)) else {
        return Ok(false);
    };
    let left = source.scope(left_since(where_, since), teachers).await?;
    let left = source.count(left, floor.saturating_sub(live)).await?;
    Ok(below_floor_through_window(live, left, floor))
}

/// The rows of a page that are not live any more and were touched, sold or taken down after `since`.
fn left_since(where_: ListingWhere, since: DbTime) -> ListingWhere {
    let after = |column| ListingWhere::Is(column, Test::Above(Scalar::Time(since)));
    ListingWhere::And(vec![
        where_,
        ListingWhere::Or(vec![
            ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(false))),
            ListingWhere::Is(
                Column::Status,
                Test::Differs(Scalar::Text("active".to_owned())),
            ),
        ]),
        ListingWhere::Or(vec![
            after(Column::UpdatedAt),
            after(Column::SoldAt),
            after(Column::TakenDownAt),
        ]),
    ])
}

#[cfg(test)]
#[path = "stale_noindex_tests.rs"]
mod tests;
