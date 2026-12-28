//! `src/lib/price-unit.ts`; unit `shared:lib#41`, note `shared-lib-41.md`.
//!
//! Others also import `MONTHLY_BARE_VND_SELLERS`, `UNIT_CODES`.
#![warn(clippy::all, clippy::todo)]

use js_compat::text;

/// The monthly unit `listingMoneyFor({ listingType: 'rent' })` writes for every rent listing.
pub const MONTHLY_UNIT: &str = "VND/month";

/// The only sellers whose bare `VND` is proven to be a monthly rent: Batdongsan.com.vn and Rever.vn. Ids, never names.
pub const MONTHLY_BARE_VND_SELLERS: [&str; 2] =
    ["bds-vn-import-seller-0001", "cmub0wead0000zrq418bqq27m"];

/// UN/CEFACT common codes for the units a listing can carry, in the order of the TypeScript `Map`.
pub const UNIT_CODES: [(&str, &str); 5] = [
    ("month", "MON"),
    ("week", "WEE"),
    ("day", "DAY"),
    ("hour", "HUR"),
    ("kg", "KGM"),
];

/// A bare `VND` from one of [`MONTHLY_BARE_VND_SELLERS`] reads `VND/month`; everything else passes through.
#[must_use]
pub fn display_price_unit<'a>(unit: &'a str, seller_id: Option<&str>) -> &'a str {
    match seller_id {
        Some(id) if unit == "VND" && MONTHLY_BARE_VND_SELLERS.contains(&id) => MONTHLY_UNIT,
        _ => unit,
    }
}

/// The unit a price is quoted per; `None` for no unit, a bare `VND`, or `service`.
#[must_use]
pub fn price_unit_suffix(unit: Option<&str>) -> Option<&str> {
    let unit = unit.filter(|u| !u.is_empty() && *u != "VND")?;
    // `/^VND\/?/`: once, at the start, case-sensitive.
    let rest = unit
        .strip_prefix("VND")
        .map_or(unit, |r| r.strip_prefix('/').unwrap_or(r));
    Some(text::trim(rest)).filter(|r| !r.is_empty() && *r != "service")
}

/// `UNIT_CODES.get(suffix)`.
#[must_use]
pub fn unit_code(suffix: &str) -> Option<&'static str> {
    UNIT_CODES
        .iter()
        .find(|(unit, _)| *unit == suffix)
        .map(|(_, code)| *code)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn answers_as_the_typescript_does() {
        let mut lines = 0;
        for line in include_str!("../tests/fixtures/price_unit.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let unit = case["unit"].as_str();
            assert_eq!(price_unit_suffix(unit), case["suffix"].as_str(), "{line}");
            assert_eq!(
                price_unit_suffix(unit).and_then(unit_code),
                case["code"].as_str(),
                "{line}"
            );
            if let Some(unit) = unit {
                let seller = case["seller"].as_str();
                assert_eq!(
                    Some(display_price_unit(unit, seller)),
                    case["display"].as_str(),
                    "{line}"
                );
            }
            lines += 1;
        }
        assert!(lines > 100);
    }
}
