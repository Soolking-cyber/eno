//! `src/lib/vn-ward-pairs.ts` for the code outside this crate: the same tables the routes answer from, built on first use.

use std::sync::LazyLock;

use crate::tables::Tables;

/// None only if rust/contract/geo.json cannot be read: `Geo::new` refuses that at the start, and the tests below would fail.
static TABLES: LazyLock<Option<Tables>> = LazyLock::new(|| Tables::new().ok());

/// `isKnownProvince`: one of the 34 provinces, by its Vietnamese or English name.
#[must_use]
pub fn is_known_province(province: &str) -> bool {
    TABLES
        .as_ref()
        .is_some_and(|tables| tables.province(province).is_some())
}

/// `provinceOf`: the province (its Vietnamese name) a stored city names.
#[must_use]
pub fn province_of(city: &str) -> Option<&'static str> {
    TABLES.as_ref()?.province_of(city)
}

/// `wardOf`: the ward's Vietnamese name when `name` is a ward of that province, each in either spelling.
#[must_use]
pub fn ward_of(name: &str, province: &str) -> Option<&'static str> {
    TABLES.as_ref()?.ward(name, province)
}
