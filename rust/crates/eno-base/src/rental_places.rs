//! `src/lib/rental-places.ts`; unit `shared:lib#46`, note `shared-lib-46.md`.
//!
//! Others also import `PLACES_KIND_PARAM`, `RENTAL_PLACES`, `VEHICLE_RENTAL_SUBCATS`.

/// The `rentals` subcategories that are vehicle hire.
pub const VEHICLE_RENTAL_SUBCATS: [&str; 4] = [
    "motorbike-rental",
    "car-rental",
    "bicycle-rental",
    "ebike-rental",
];

/// `RENTAL_PLACES`: a rentals row that is a place. One bracketed condition on the `Listing` table, to be ANDed. A row without a
/// subcategory is a place. The names are those of [`VEHICLE_RENTAL_SUBCATS`] (a test holds it).
pub const RENTAL_PLACES_SQL: &str = r#"("subcategorySlug" IS NULL OR "subcategorySlug" NOT IN ('motorbike-rental', 'car-rental', 'bicycle-rental', 'ebike-rental'))"#;

/// `PLACES_KIND_PARAM.key`.
pub const PLACES_KIND_PARAM_KEY: &str = "kind";
/// `PLACES_KIND_PARAM.value`.
pub const PLACES_KIND_PARAM_VALUE: &str = "places";

/// An imported vehicle-hire listing: an outbound booking link on a vehicle-hire row.
#[must_use]
pub fn is_vehicle_hire_reference(url: Option<&str>, sub: Option<&str>, category: &str) -> bool {
    url.is_some_and(|u| !u.is_empty())
        && category == "rentals"
        && sub.is_some_and(|s| VEHICLE_RENTAL_SUBCATS.contains(&s))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-46-places.jsonl").lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            if let Some(list) = v.get("subcats") {
                assert_eq!(serde_json::json!(VEHICLE_RENTAL_SUBCATS), *list);
                assert_eq!(v["key"], PLACES_KIND_PARAM_KEY);
                assert_eq!(v["value"], PLACES_KIND_PARAM_VALUE);
                continue;
            }
            let at = |i: usize| v["in"][i].as_str();
            assert_eq!(
                is_vehicle_hire_reference(at(0), at(1), at(2).unwrap_or_default()),
                v["out"] == true,
                "{v}"
            );
            n += 1;
        }
        assert!(n > 60, "{n}");
    }

    #[test]
    fn the_sql_names_every_vehicle_kind() {
        let listed = VEHICLE_RENTAL_SUBCATS.map(|s| format!("'{s}'")).join(", ");
        assert!(RENTAL_PLACES_SQL.contains(&format!("NOT IN ({listed})")));
    }
}
