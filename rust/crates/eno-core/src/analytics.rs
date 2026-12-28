//! `src/lib/analytics.ts`; unit `shared:lib#5`, note `shared-lib-5.md`.
//!
//! Only the currency: the events are sent by the browser.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

/// The ISO code for the sign a listing shows. Everything but `₫` counts as dollars, the word `VND` too.
#[must_use]
pub fn currency_code(symbol: &str) -> &'static str {
    if symbol == "₫" { "VND" } else { "USD" }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The answers of the TypeScript (`w/shared-lib-5/oracle/pure.ts` prints them).
    #[test]
    fn only_the_sign_is_dong() {
        assert_eq!(currency_code("₫"), "VND");
        for other in ["$", "", "VND", "đ", "₫ ", " ₫", "₫₫", "USD", "€"] {
            assert_eq!(currency_code(other), "USD", "{other:?}");
        }
    }
}
