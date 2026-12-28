//! `src/lib/accesstrade-restore.ts`; unit `shared:lib#2`, note `shared-lib-2.md`.
//!
//! What the nightly price job needs of it: the rule of the used shelves. `pickRestores`, `isUndoJournal` and the four SQL texts
//! serve `scripts/restore-accesstrade-used.ts` alone, which stays TypeScript (decided 2026-12-25). `scripts/import-accesstrade.ts`
//! runs the TypeScript `usedForShelf` too: the two must give one answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::{feed_text::decode_entities, used_signal::is_used_title};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::{nfc, trim};
use regress::Regex;

/// "thu cũ" / "đổi cũ" (trade in your old one) with any punctuation between: shops print it on NEW stock.
const TRADE_IN_WORDING: &str = r"(?<![\p{L}\p{N}])(?:thu|đổi)[\s\p{P}]*cũ(?![\p{L}\p{N}])";

/// `None` only if it does not compile; a test says it does.
static TRADE_IN: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(TRADE_IN_WORDING, "iu").ok());

/// A rule that is not there leaves the row out, which is the safe side of this shelf.
fn trade_in_wording(name: &str) -> bool {
    TRADE_IN.as_ref().is_none_or(|r| r.find(name).is_some())
}

/// The name of a feed row as the shelf rules read it.
fn shelf_name(name: &str) -> String {
    nfc(&decode_entities(name))
}

/// The shop calls it second-hand and prints no trade-in wording.
#[must_use]
pub fn used_for_shelf(name: &str, url: &str) -> bool {
    let n = shelf_name(name);
    is_used_title(Some(&n), None, Some(url)) && !trade_in_wording(&n)
}

/// A row of the datafeed whose price was unusable.
#[derive(Clone, Debug)]
pub struct NameUrl {
    pub name: String,
    pub url: String,
}

/// Today's datafeed entry for a SKU.
#[derive(Clone, Debug)]
pub struct FeedItem {
    pub price: f64,
    pub affiliate_url: Option<String>,
    pub name: String,
    pub url: String,
}

/// For a used-only campaign: takes out of `prices` every row the shelf rule does not accept and hands back the SKUs it refuses.
/// A row with no name leaves `prices` and is not handed back.
pub fn keep_used_rows(
    prices: &mut IndexMap<String, FeedItem>,
    unpriced: &IndexMap<String, NameUrl>,
) -> IndexSet<String> {
    keep_rows(prices, unpriced, used_for_shelf)
}

fn keep_rows(
    prices: &mut IndexMap<String, FeedItem>,
    unpriced: &IndexMap<String, NameUrl>,
    used: impl Fn(&str, &str) -> bool,
) -> IndexSet<String> {
    let mut not_used = IndexSet::new();
    prices.retain(|sku, item| {
        if trim(&item.name).is_empty() {
            return false;
        }
        let keep = used(&item.name, &item.url);
        if !keep {
            not_used.insert(sku.clone());
        }
        keep
    });
    for (sku, item) in unpriced {
        if !trim(&item.name).is_empty() && !used(&item.name, &item.url) {
            not_used.insert(sku.clone());
        }
    }
    not_used
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    const NAMES: &str = include_str!("../tests/fixtures/used_for_shelf.jsonl");
    const ROWS: &str = include_str!("../tests/fixtures/keep_used_rows.jsonl");

    fn text(v: &Value) -> String {
        v.as_str().unwrap().to_owned()
    }

    /// Runs one recorded call of `keepUsedRows` with `used` as the shelf rule.
    fn check(line: &str, used: impl Fn(&str, &str) -> bool) {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut prices: IndexMap<String, FeedItem> = case["prices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let item = FeedItem {
                    price: 1.0,
                    affiliate_url: None,
                    name: text(&r[1]),
                    url: text(&r[2]),
                };
                (text(&r[0]), item)
            })
            .collect();
        let unpriced: IndexMap<String, NameUrl> = case["unpriced"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let item = NameUrl {
                    name: text(&r[1]),
                    url: text(&r[2]),
                };
                (text(&r[0]), item)
            })
            .collect();
        let refused = keep_rows(&mut prices, &unpriced, used);
        let refused: Vec<&String> = refused.iter().collect();
        let left: Vec<&String> = prices.keys().collect();
        assert_eq!(serde_json::json!(refused), case["refused"], "{line}");
        assert_eq!(serde_json::json!(left), case["left"], "{line}");
    }

    #[test]
    fn trade_in_wording_and_decoding_as_the_typescript() {
        assert!(TRADE_IN.is_some());
        let mut n = 0;
        for line in NAMES.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let name = shelf_name(case["name"].as_str().unwrap());
            assert_eq!(name, case["shelfName"].as_str().unwrap(), "{line}");
            assert_eq!(trade_in_wording(&name), case["tradeIn"], "{line}");
            n += 1;
        }
        assert!(n > 300, "{n}");
    }

    #[test]
    fn rows_are_kept_as_the_typescript_keeps_them() {
        let mut n = 0;
        for line in ROWS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            // The recorded answers of `usedForShelf` stand in for it.
            let used = |name: &str, url: &str| {
                case["used"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|u| u[0] == name && u[1] == url)
            };
            check(line, used);
            n += 1;
        }
        assert!(n > 100, "{n}");
    }

    #[test]
    fn the_whole_rule_as_the_typescript() {
        for line in NAMES.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let name = case["name"].as_str().unwrap();
            let url = case["url"].as_str().unwrap();
            assert_eq!(used_for_shelf(name, url), case["used"], "{line}");
        }
        for line in ROWS.lines() {
            check(line, used_for_shelf);
        }
        // The full recording, when its path is given.
        if let Ok(path) = std::env::var("SHELF_FULL") {
            for line in std::fs::read_to_string(path).unwrap().lines() {
                let case: Value = serde_json::from_str(line).unwrap();
                let name = case["name"].as_str().unwrap();
                let url = case["url"].as_str().unwrap();
                assert_eq!(used_for_shelf(name, url), case["used"], "{line}");
            }
        }
    }
}
