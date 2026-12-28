//! `src/lib/licence-whitelist.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! Shops eno vouches for (owner, 2026-10-15): in the aisles named here their listings need no licence check. ⛔ The id alone decides.
#![warn(unused, clippy::all, clippy::todo)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Whitelisted {
    pub seller_id: &'static str,
    /// The shop's handle, for the reader only.
    pub name: &'static str,
    /// Of `LICENCE_CHECK_SUBCATEGORIES`. VietKite's licence covers e-Visa and not Legal & permits.
    pub aisles: &'static [&'static str],
}

pub const LICENCE_WHITELIST: [Whitelisted; 1] = [Whitelisted {
    seller_id: "b6b7b817-6af9-4d37-a762-cf54f6ec74e6",
    name: "vietkite",
    aisles: &["visa-legal"],
}];

#[must_use]
pub fn is_licence_whitelisted(seller: Option<&str>, sub: Option<&str>) -> bool {
    let (Some(seller), Some(sub)) = (seller, sub) else {
        return false;
    };
    LICENCE_WHITELIST
        .iter()
        .any(|w| w.seller_id == seller && w.aisles.contains(&sub))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eno_base::taxonomy::LICENCE_CHECK_SUBCATEGORIES;

    /// What the TypeScript checks when it loads. The ids stand in SQL text.
    #[test]
    fn ids_and_aisles() {
        for w in LICENCE_WHITELIST {
            let id = uuid::Uuid::try_parse(w.seller_id).map(|id| id.to_string());
            assert_eq!(id.as_deref(), Ok(w.seller_id));
            assert!(!w.aisles.is_empty());
            assert!(
                w.aisles
                    .iter()
                    .all(|aisle| LICENCE_CHECK_SUBCATEGORIES.contains(aisle))
            );
        }
    }
}
