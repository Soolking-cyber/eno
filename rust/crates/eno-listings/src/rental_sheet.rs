//! `src/lib/rental-sheet.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! Only `isHomeRental`: the rest is used by pages alone and stays there (decision 9).
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::rental_places::VEHICLE_RENTAL_SUBCATS;

/// Whether a listing is a place to rent: the rentals without vehicle hire. One without a subcategory is a place.
#[must_use]
pub fn is_home_rental(category: Option<&str>, subcategory: Option<&str>) -> bool {
    category == Some("rentals")
        && !subcategory.is_some_and(|sub| VEHICLE_RENTAL_SUBCATS.contains(&sub))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-47-home-rental.json");
        let cases: Vec<(Option<String>, Option<String>, bool)> =
            serde_json::from_str(cases).unwrap();
        assert!(cases.len() > 50);
        for (category, sub, home) in cases {
            assert_eq!(
                is_home_rental(category.as_deref(), sub.as_deref()),
                home,
                "{category:?} {sub:?}"
            );
        }
    }
}
