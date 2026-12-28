//! `src/lib/explorer-url-keys.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
#![warn(unused, clippy::all, clippy::todo)]

/// The names in an address that lead the feed away from the home page's own listings. A test holds them to the TypeScript through
/// `rust/contract/small-lists.json`.
pub const MASK_KEYS: [&str; 17] = [
    "q",
    "category",
    "subcategory",
    "brand",
    "model",
    "line",
    "type",
    "condition",
    "deal",
    "sort",
    "priceMin",
    "priceMax",
    "district",
    "match",
    "view",
    "province",
    "ward",
];

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_the_typescript_one() {
        let lists: serde_json::Value =
            serde_json::from_str(include_str!("../../../contract/small-lists.json")).unwrap();
        assert_eq!(lists["explorerMaskKeys"], serde_json::json!(MASK_KEYS));
    }
}
