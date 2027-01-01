//! `src/lib/rental-size-pages.ts` and `src/lib/goplus-seller.ts`: the rentals pages by district and bedrooms.

use crate::rent_index::{MAX_MONTHLY_VND, MIN_CELL_N, MIN_MONTHLY_VND, is_monthly_rent};
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Clone, PartialEq, Eq, Deserialize, Debug)]
pub struct RentalSizePage {
    pub slug: String,
    /// A `DISTRICTS` slug.
    pub district: String,
    pub bedrooms: u8,
}

#[derive(Default, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RentalSizePages {
    /// The shop whose homes are for Vietnamese tenants only. ⛔ No page counts them.
    pub closed_to_foreigners: String,
    pub pages: Vec<RentalSizePage>,
}

/// `rust/contract/rental-size-pages.json`.
pub static RENTAL_SIZE_PAGES: LazyLock<RentalSizePages> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/rental-size-pages.json"))
        .inspect_err(|error| tracing::error!(%error, "rental-size-pages.json"))
        .unwrap_or_default()
});

/// What a page's rents are read from.
#[derive(Clone, Debug)]
pub struct SizeRow {
    pub price: Option<f64>,
    pub price_unit: Option<String>,
    pub currency: Option<String>,
    pub seller_id: String,
}

/// Whether `rentalSizeRents` has a median: ten monthly rents in đồng or more.
#[must_use]
pub fn has_size_median(rows: &[SizeRow]) -> bool {
    let band = MIN_MONTHLY_VND as f64..=MAX_MONTHLY_VND as f64;
    let rent = |r: &&SizeRow| {
        r.currency.as_deref() == Some("₫")
            && is_monthly_rent(r.price_unit.as_deref(), &r.seller_id)
            && r.price.is_some_and(|p| band.contains(&p))
    };
    rows.iter().filter(rent).count() as i64 >= MIN_CELL_N
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read() {
        assert_eq!(RENTAL_SIZE_PAGES.pages.len(), 10);
        assert!(!RENTAL_SIZE_PAGES.closed_to_foreigners.is_empty());
    }

    /// The cases of `rental-size-pages.test.ts`.
    #[test]
    fn a_median_needs_ten_monthly_rents() {
        let row = |price: f64, unit: &str, currency: &str| SizeRow {
            price: Some(price),
            price_unit: Some(unit.to_owned()),
            currency: Some(currency.to_owned()),
            seller_id: "s".to_owned(),
        };
        let mut rows = vec![row(12e6, "VND/month", "₫"); 9];
        assert!(!has_size_median(&rows));
        rows.push(row(12e6, "VND/day", "₫"));
        rows.push(row(900.0, "VND/month", "$"));
        rows.push(row(900_000.0, "VND/month", "₫"));
        assert!(!has_size_median(&rows));
        rows.push(row(12e6, "VND/month", "₫"));
        assert!(has_size_median(&rows));
    }
}
