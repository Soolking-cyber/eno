//! `src/lib/category-lead.ts`: the categories every list of categories starts with. ⛔ The owner's order, not a measured one.
//!
//! `leadFirst` stays in TypeScript: only pages use it.

#![warn(unused, clippy::all, clippy::todo)]

pub const CATEGORY_LEAD: [&str; 6] = [
    "rentals",
    "jobs",
    "services",
    "teachers",
    "electronics",
    "moving-sale",
];

/// The place in the lead; every other category comes after it.
#[must_use]
pub fn category_lead_rank(slug: &str) -> usize {
    let place = CATEGORY_LEAD.iter().position(|lead| *lead == slug);
    place.unwrap_or(CATEGORY_LEAD.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The printed order of `oracle/pure.ts`.
    #[test]
    fn ranks() {
        let ranks = ["rentals", "jobs", "moving-sale", "constructor", ""].map(category_lead_rank);
        assert_eq!(ranks, [0, 1, 5, 6, 6]);
    }
}
