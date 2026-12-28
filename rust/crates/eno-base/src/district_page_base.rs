//! `src/lib/district-page-base.ts`; unit `shared:lib#10`, note `shared-lib-10.md`.

#![warn(unused, clippy::all, clippy::todo)]

use crate::{
    listing_where::{Column, ListingWhere, Scalar, Test},
    rental_places::VEHICLE_RENTAL_SUBCATS,
};

/// `districtPageRows`: the rows that `/c/<category>/<district>` counts, before the district. Among rentals only places, no vehicles.
///
/// ⛔ Without the edition's scope: every caller adds it where it reads.
#[must_use]
pub fn page_rows(category_id: &str, slug: &str) -> ListingWhere {
    let text = |s: &str| Scalar::Text(s.to_owned());
    let live = ListingWhere::And(vec![
        ListingWhere::Is(Column::CategoryId, Test::Equals(text(category_id))),
        ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        ListingWhere::Is(Column::Status, Test::Equals(text("active"))),
    ]);
    if slug != "rentals" {
        return live;
    }
    let vehicles = VEHICLE_RENTAL_SUBCATS.map(text).to_vec();
    let place = ListingWhere::Or(vec![
        ListingWhere::Is(Column::SubcategorySlug, Test::Null),
        ListingWhere::Is(Column::SubcategorySlug, Test::NotIn(vehicles)),
    ]);
    ListingWhere::And(vec![live, place])
}
