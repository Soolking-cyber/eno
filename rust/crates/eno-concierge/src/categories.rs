//! `src/lib/concierge/categories.ts`; unit `area:concierge#2`, note `area-concierge-2.md`.
//!
//! Both lists are exported (`rust/contract/concierge-brief.json`): the order of the shelves is part of the model's cached instructions.
#![warn(unused, clippy::all, clippy::todo)]

use crate::brief::contract;

/// `CONCIERGE_CATEGORIES`: the shelves the concierge may open, eno's lead order first.
#[must_use]
pub fn concierge_categories() -> &'static [String] {
    &contract().categories
}

#[must_use]
pub fn is_concierge_category(slug: &str) -> bool {
    concierge_categories().iter().any(|c| c == slug)
}

/// `CONCIERGE_HIDDEN_SUBCATEGORIES`: what the concierge never opens or names.
#[must_use]
pub fn is_hidden_subcategory(slug: &str) -> bool {
    contract().hidden_subcategories.iter().any(|s| s == slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eno_base::taxonomy::{CATEGORY_BY_SLUG, subcategories_for};

    #[test]
    fn a_shelf_is_named_exactly() {
        assert_eq!(concierge_categories().len(), 11);
        assert_eq!(concierge_categories()[0], "rentals");
        for slug in concierge_categories() {
            assert!(is_concierge_category(slug));
            assert!(CATEGORY_BY_SLUG.contains_key(slug.as_str()), "{slug}");
        }
        for slug in ["", "Rentals", " rentals", "visa-legal"] {
            assert!(!is_concierge_category(slug), "{slug}");
        }
    }

    #[test]
    fn the_visa_aisles_are_hidden() {
        let hidden = |s: &&eno_base::taxonomy::SubcatDef| is_hidden_subcategory(&s.slug);
        let of = |shelf: &str| subcategories_for(shelf).iter().filter(hidden).count();
        assert!(concierge_categories().iter().map(|c| of(c)).sum::<usize>() > 0);
        assert!(is_hidden_subcategory("visa-legal") && is_hidden_subcategory("visa-runs"));
        assert!(!is_hidden_subcategory("") && !is_hidden_subcategory("esim"));
    }
}
