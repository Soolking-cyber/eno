//! `src/lib/price-guidance.ts`; unit `shared:lib#40`, note `shared-lib-40.md`.
//!
//! Only what has a caller: the estimator, the fraction `model-pages.ts` reads and the rule for a one-off sale price.
//! `priceGuidance`, `positionInBand`, `isBelowTypical` and `isAskAboveBand` serve a component nobody mounts and are not ported.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text;

/// `PRICE_GUIDANCE.BELOW_CREDIBLE_FRACTION`: under this part of P25 a price is bait or a typing error.
pub const BELOW_CREDIBLE_FRACTION: f64 = 0.5;

/// The value at a whole, in-range position; JavaScript reads `undefined` anywhere else, which is NaN in arithmetic.
fn at(sorted: &[f64], index: f64) -> f64 {
    if index >= 0.0 && index < sorted.len() as f64 {
        sorted.get(index as usize).copied().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// Postgres `percentile_cont` over an ascending slice; NaN for an empty one.
#[must_use]
pub fn percentile_cont(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let h = (sorted.len() - 1) as f64 * p;
    let (low, high) = (h.floor(), h.ceil());
    at(sorted, low) + (at(sorted, high) - at(sorted, low)) * (h - low)
}

/// Is this the price of a one-off sale? An allow-list: a unit never heard of is refused.
#[must_use]
pub fn is_sale_unit(price_unit: Option<&str>) -> bool {
    price_unit.is_none_or(|unit| matches!(text::trim(unit), "" | "VND" | "₫"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use serde_json::Value;

    use super::*;

    /// A number as `oracle/pure.ts` writes it: what JSON cannot hold is a string.
    fn number(v: &Value) -> f64 {
        v.as_f64()
            .unwrap_or_else(|| v.as_str().unwrap().parse().unwrap())
    }

    #[test]
    fn percentiles_as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-40-percentile.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let sorted: Vec<f64> = case[0].as_array().unwrap().iter().map(number).collect();
            let (got, want) = (percentile_cont(&sorted, number(&case[1])), number(&case[2]));
            assert!(
                got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan()),
                "{line}: {got}"
            );
            n += 1;
        }
        assert!(n > 500);
    }

    #[test]
    fn sale_units_as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-40-unit.jsonl").lines() {
            let (unit, sale): (Option<String>, bool) = serde_json::from_str(line).unwrap();
            assert_eq!(is_sale_unit(unit.as_deref()), sale, "{line}");
            n += 1;
        }
        assert!(n > 20);
    }
}
