//! `src/lib/rental-homes.ts`; unit `shared:lib#46`, note `shared-lib-46.md`.
//!
//! Others also import `HOME_RENTAL_SUBCATS`.

/// The kinds of rental that are a home.
pub const HOME_RENTAL_SUBCATS: [&str; 4] = [
    "apartment-rental",
    "house-rental",
    "room-rental",
    "homestay-serviced",
];

/// `HOMES_ONLY_PARAM.key`.
pub const HOMES_ONLY_PARAM_KEY: &str = "homes";
/// `HOMES_ONLY_PARAM.value`.
pub const HOMES_ONLY_PARAM_VALUE: &str = "1";

/// Does this view list homes only?
#[must_use]
pub fn homes_only_view(category: Option<&str>, sub: Option<&str>, value: Option<&str>) -> bool {
    category == Some("rentals")
        && matches!(sub, None | Some("" | "all"))
        && value == Some(HOMES_ONLY_PARAM_VALUE)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-46-homes.jsonl").lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
            if let Some(list) = v.get("subcats") {
                assert_eq!(serde_json::json!(HOME_RENTAL_SUBCATS), *list);
                assert_eq!(v["key"], HOMES_ONLY_PARAM_KEY);
                assert_eq!(v["value"], HOMES_ONLY_PARAM_VALUE);
                continue;
            }
            let at = |i: usize| v["in"][i].as_str();
            assert_eq!(
                homes_only_view(at(0), at(1), at(2)),
                v["out"] == true,
                "{v}"
            );
            n += 1;
        }
        assert!(n > 100, "{n}");
    }
}
