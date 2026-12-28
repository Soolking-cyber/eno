//! `src/lib/evisa-listing.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
#![warn(unused, clippy::all, clippy::todo)]

use crate::taxonomy::is_visa_product_slot;

/// `isEVisaProductListing`: a listing in the e-Visa subcategory, whoever sells it and whatever its attributes say. eno's own visa desk is
/// another question; callers ask both.
#[must_use]
pub fn is_evisa_product_listing(category: &str, subcategory: Option<&str>) -> bool {
    is_visa_product_slot(category, subcategory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expat_guides::recorded;

    #[test]
    fn as_in_typescript() {
        let cases = recorded::<(String, Option<String>), bool>("evisa");
        assert_eq!(cases.iter().filter(|(_, answer)| *answer).count(), 1);
        for ((category, sub), answer) in cases {
            let got = is_evisa_product_listing(&category, sub.as_deref());
            assert_eq!(got, answer, "{category} {sub:?}");
        }
    }
}
