//! `src/lib/secondhand-showcase.ts`; unit `shared:lib#50`, note `shared-lib-50.md`.
//!
//! Others also import `RETIRING_REASONS`, `RULE_DEPENDENT`, `SHELF_CAPS`, `SHOWCASE_SHELVES`.
//!
//! Where the TypeScript throws (a `null` variant, an entity out of range), the `try_` functions return `Err`. The plain ones, which the run
//! calls, answer an unknown verdict instead: no row is retired or restored on it.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_base::fold::fold;
use eno_base::partner_stores::ShowcaseSignals;
use indexmap::IndexMap;
use js_compat::number::{round, to_string};
use js_compat::text::{to_lower_case, utf16_truncate};
use js_compat::value::{to_number, to_text, truthy};
use serde::Deserialize;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::secondhand_page::{
    Availability, OFF_SITE, PageRead, Verdict, available, compiled, is_bot_wall, name_of, norm_url,
    offer_facts, pattern, product_nodes, same_page, unavailable, unknown,
};
use crate::secondhand_shop_rules::{RuleError, shop_follow_up, shop_page_rule};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRead {
    pub status: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub json: Option<IndexMap<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedFacts {
    pub complete: bool,
    pub by_id: IndexMap<String, Value>,
    pub seen: HashSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sold_ids: Option<HashSet<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sold_unknown: Option<HashSet<String>>,
}

pub const CANDIDATE_BUDGET: usize = 25;

/// One listing on a category shelf, and two phones.
pub const SHOWCASE_PER_CATEGORY: usize = 1;

pub const CATEGORY_TARGETS: [(&str, usize); 1] = [("electronics/phones-tablets", 2)];

/// A price that moves more than this share is reported, not written.
pub const MAX_PRICE_SWING: f64 = 0.5;

/// The cap's record of what it hid.
pub const CAP_POOL_TABLE: &str = "_hide_secondhand_20261016";

/// The shelves the curation left: each is planned every week, also when it starts empty.
pub const SHOWCASE_SHELVES: [&str; 12] = [
    "electronics/audio",
    "electronics/cables-chargers",
    "electronics/cameras",
    "electronics/gaming",
    "electronics/laptops-pcs",
    "electronics/phones-tablets",
    "electronics/power-banks",
    "electronics/storage",
    "electronics/tv-monitors",
    "furniture-appliances/sofa-seating",
    "furniture-appliances/storage",
    "furniture-appliances/white-goods",
];

/// A shelf held at its size by trimming only.
#[derive(Clone, Copy, Debug)]
pub struct ShelfCap {
    pub shelf: &'static str,
    pub subcategory: &'static str,
    pub sellers: &'static [&'static str],
    pub per_seller: usize,
    pub total: usize,
}

pub const SHELF_CAPS: [ShelfCap; 2] = [
    ShelfCap {
        shelf: "esim",
        subcategory: "esim",
        sellers: &[
            "iTel",
            "Local",
            "MobiFone",
            "SIM FPT",
            "Vietnamobile",
            "Viettel",
            "VinaPhone",
            "VNSKY",
            "Wintel",
        ],
        per_seller: 2,
        total: 10,
    },
    ShelfCap {
        shelf: "car-rental",
        subcategory: "car-rental",
        sellers: &["Mioto", "BonbonCar"],
        per_seller: 3,
        total: 6,
    },
];

/// The only reasons that may retire a live row.
pub const RETIRING_REASONS: [&str; 14] = [
    "http-404",
    "jsonld-out-of-stock",
    "shop-not-found",
    "shop-sold",
    "shop-preorder",
    "buy-disabled",
    "no-price",
    "zero-stock",
    "feed-out-of-stock",
    "api-404",
    "api-out-of-stock",
    "api-trashed",
    "api-sold-category",
    "different-item",
];

/// Computed evidence: it retires only beside a live page of the same shop read as available.
pub const RULE_DEPENDENT: [&str; 2] = ["zero-stock", "different-item"];

pub fn shelf_key(category: Option<&str>, sub: Option<&str>) -> String {
    format!("{}/{}", category.unwrap_or("-"), sub.unwrap_or("-"))
}

pub fn shelf_target(key: &str) -> usize {
    if key.ends_with("/-") {
        return 0;
    }
    CATEGORY_TARGETS
        .iter()
        .find(|(shelf, _)| *shelf == key)
        .map_or(SHOWCASE_PER_CATEGORY, |(_, target)| *target)
}

/// What a classifier that would have thrown answers to a caller that takes no error.
fn thrown(error: RuleError) -> Verdict {
    unknown(&format!("rule-error: {error}"))
}

/// `error.slice(0, 80)` of a read's `error`, when it has one that is not empty.
fn failure(error: Option<&str>) -> Option<String> {
    error
        .filter(|e| !e.is_empty())
        .map(|e| utf16_truncate(e, 80))
}

/// `v ?? …`: absent and `null` are the same.
fn present(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| !v.is_null())
}

/// `String(v ?? '')`.
fn text_or_empty(v: Option<&Value>) -> String {
    present(v).map_or_else(String::new, |v| to_text(Some(v)))
}

/// `classifyProductPage(read, { domain })`. `Err` where it throws.
pub fn try_classify_product_page(read: &PageRead, domain: &str) -> Result<Verdict, RuleError> {
    if read.error.as_deref() == Some(OFF_SITE) {
        return Ok(unknown("off-site"));
    }
    if let Some(error) = failure(read.error.as_deref()) {
        return Ok(unknown(&format!("fetch-error: {error}")));
    }
    if read.status == 404 || read.status == 410 {
        return Ok(unavailable("http-404", None));
    }
    if is_bot_wall(read.status, &read.html) {
        return Ok(Verdict::Unknown {
            reason: "blocked".to_owned(),
            blocked: true,
            follow_up: None,
        });
    }
    if read.status != 200 {
        return Ok(unknown(&format!("http-{}", read.status)));
    }
    if let Some(rule) = shop_page_rule(domain) {
        return rule(read);
    }
    generic(read)
}

/// A page read by its JSON-LD alone.
fn generic(read: &PageRead) -> Result<Verdict, RuleError> {
    let nodes = product_nodes(&read.html);
    let here = norm_url(read.landed());
    let named = |n: &Map<String, Value>| {
        norm_url(&text_or_empty(
            present(n.get("url")).or_else(|| n.get("@id")),
        ))
    };
    let node = nodes.iter().find(|n| named(n) == here).or_else(|| {
        // The only node counts unless it names another address.
        match nodes.as_slice() {
            [only] if named(only).is_empty() => Some(only),
            _ => None,
        }
    });
    let Some(node) = node else {
        return Ok(unknown(match nodes.len() {
            0 => "no-product-node",
            1 => "product-elsewhere",
            _ => "several-products",
        }));
    };
    let facts = offer_facts(node)?;
    if facts.availability == Availability::Out {
        return Ok(if same_page(read) {
            unavailable("jsonld-out-of-stock", name_of(Some(node))?.as_deref())
        } else {
            unknown("redirected")
        });
    }
    let priced = facts.price.is_some_and(|p| p != 0.0 && !p.is_nan());
    if facts.availability == Availability::In && priced {
        let moved = Some(read.final_url.as_str()).filter(|to| !to.is_empty() && *to != read.url);
        return Ok(available(
            "jsonld-in-stock",
            facts.one_price,
            name_of(Some(node))?.as_deref(),
            moved,
        ));
    }
    Ok(if facts.availability == Availability::Other {
        unknown(&format!("jsonld-{}", facts.values.join("+")))
    } else {
        unknown("no-availability")
    })
}

pub fn classify_product_page(read: &PageRead, domain: &str) -> Verdict {
    try_classify_product_page(read, domain).unwrap_or_else(thrown)
}

/// `classifyFollowUp`. `Err` where it throws.
pub fn try_classify_follow_up(
    domain: &str,
    page: &PageRead,
    data: &PageRead,
) -> Result<Verdict, RuleError> {
    match shop_follow_up(domain) {
        Some(rule) => rule(page, data),
        None => Ok(unknown("no-follow-up-rule")),
    }
}

pub fn classify_follow_up(domain: &str, page: &PageRead, data: &PageRead) -> Verdict {
    try_classify_follow_up(domain, page, data).unwrap_or_else(thrown)
}

/// What the shop's feed says about one product. `None` is `absent`: the caller confirms it per row.
pub fn classify_feed_row(feed: &FeedFacts, external_id: &str) -> Option<Verdict> {
    let holds =
        |set: &Option<HashSet<String>>| set.as_ref().is_some_and(|s| s.contains(external_id));
    if holds(&feed.sold_ids) {
        return Some(unavailable("api-sold-category", None));
    }
    if holds(&feed.sold_unknown) {
        return Some(unknown("sold-list-unread"));
    }
    if let Some(p) = feed.by_id.get(external_id) {
        // A back order is neither stock nor a sale, whatever the flag beside it says.
        if truthy(p.get("backorder")) {
            return Some(unknown("backorder"));
        }
        let name = present(p.get("name")).map(|n| to_text(Some(n)));
        if !truthy(p.get("inStock")) {
            return Some(unavailable("feed-out-of-stock", name.as_deref()));
        }
        let price = p.get("price").and_then(Value::as_f64);
        return Some(available("feed-in-stock", price, name.as_deref(), None));
    }
    if feed.seen.contains(external_id) {
        return Some(unknown("listed-unpriced"));
    }
    (!feed.complete).then(|| unknown("feed-incomplete"))
}

/// `classifyApiRow`. `Err` where it throws.
pub fn try_classify_api_row(
    read: &ApiRead,
    s: Option<&ShowcaseSignals>,
) -> Result<Verdict, RuleError> {
    if let Some(error) = failure(read.error.as_deref()) {
        return Ok(unknown(&format!("api-error: {error}")));
    }
    if read.status == 404.0 || read.status == 410.0 {
        return Ok(unavailable("api-404", None));
    }
    let (true, Some(json)) = (read.status == 200.0, &read.json) else {
        return Ok(unknown(&format!("api-http-{}", to_string(read.status))));
    };
    // `json.product` when it is an object, else the answer itself. A list has none of the fields.
    let product = json
        .get("product")
        .filter(|p| p.is_object() || p.is_array());
    let field = |key: &'static str| match product {
        Some(product) => product.get(key),
        None => json.get(key),
    };
    let name = present(field("name")).or_else(|| present(field("title")));
    let name = Some(try_clean(&text_or_empty(name))?).filter(|n| !n.is_empty());
    let name = name.as_deref();
    let prices = field("prices");
    let amount = |key: &'static str| present(prices.and_then(|p| p.get(key)));
    let minor = amount("currency_minor_unit").map_or(0.0, |v| to_number(Some(v)));
    let price = amount("price").map_or(f64::NAN, |v| to_number(Some(v)))
        / 10_f64.powf(if minor.is_nan() { 0.0 } else { minor });
    let trashed = text_or_empty(field("slug")).ends_with("__trashed")
        || text_or_empty(field("permalink")).contains("?post_type=product&p=")
        || (field("is_purchasable") == Some(&Value::Bool(false)) && price > 0.0);
    if trashed {
        return Ok(unavailable("api-trashed", name));
    }
    if field("is_in_stock") == Some(&Value::Bool(false)) {
        return Ok(unavailable("api-out-of-stock", name));
    }
    if let Some(Value::Array(variants)) = field("variants")
        && !variants.is_empty()
        && all_sold(variants)?
    {
        return Ok(unavailable("api-out-of-stock", name));
    }
    if s.is_some_and(|s| s.empty_categories_means_sold)
        && matches!(field("categories"), Some(Value::Array(c)) if c.is_empty())
    {
        return Ok(unavailable("api-sold-category", name));
    }
    Ok(unknown("absent-from-feed-but-served"))
}

/// `variants.every((v) => v.available === false)`: a `null` reached before the first that is not sold throws.
fn all_sold(variants: &[Value]) -> Result<bool, RuleError> {
    for v in variants {
        if v.is_null() {
            return Err(RuleError("a key read from null"));
        }
        if v.get("available") != Some(&Value::Bool(false)) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn classify_api_row(read: &ApiRead, s: Option<&ShowcaseSignals>) -> Verdict {
    try_classify_api_row(read, s).unwrap_or_else(thrown)
}

/// `partnerFetch.clean`, which throws on a numeric entity beyond the last code point.
fn try_clean(html: &str) -> Result<String, RuleError> {
    crate::partner_fetch::clean(html).map_err(|_| RuleError("an entity out of range"))
}

/// The words of two letters or more of a cleaned title, folded.
fn words(clean: &str) -> HashSet<String> {
    fold(clean)
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| w.len() >= 2)
        .map(str::to_owned)
        .collect()
}

pattern!(CAPITAL, r"(?<![\p{L}\p{N}])[A-Z](?![\p{L}\p{N}])", "u");

/// A title's model marks: its digit runs, and its capital letters that stand alone.
fn model_marks(clean: &str) -> Result<HashSet<String>, RuleError> {
    let mut marks: HashSet<String> = fold(clean)
        .split(|c: char| !c.is_ascii_digit())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    marks.extend(
        compiled(&CAPITAL)?
            .find_iter(clean)
            .filter_map(|m| clean.get(m.range()))
            .map(to_lower_case),
    );
    Ok(marks)
}

/// The share of the shorter title's words the other also has; at most a half when their model marks conflict. `Err` where `clean` throws.
pub fn try_same_item_score(stored: Option<&str>, fresh: Option<&str>) -> Result<f64, RuleError> {
    let (Some(stored), Some(fresh)) = (
        stored.filter(|t| !t.is_empty()),
        fresh.filter(|t| !t.is_empty()),
    ) else {
        return Ok(0.0);
    };
    let (stored, fresh) = (try_clean(stored)?, try_clean(fresh)?);
    let (a, b) = (words(&stored), words(&fresh));
    if a.is_empty() || b.is_empty() {
        return Ok(0.0);
    }
    let shared = a.intersection(&b).count();
    let score = shared as f64 / a.len().min(b.len()) as f64;
    let (ma, mb) = (model_marks(&stored)?, model_marks(&fresh)?);
    // An empty set is a subset of any: both have marks here.
    if !ma.is_subset(&mb) && !mb.is_subset(&ma) {
        return Ok(score.min(0.5));
    }
    Ok(score)
}

/// The score of a title that cannot be read: between "different" and "the same", so that nothing is retired or restored on it.
const UNREADABLE_SCORE: f64 = 0.5;

pub fn same_item_score(stored: Option<&str>, fresh: Option<&str>) -> f64 {
    try_same_item_score(stored, fresh).unwrap_or(UNREADABLE_SCORE)
}

/// The share of words from which two titles are the same item.
const SAME_ITEM: f64 = 0.6;

pub fn same_item(stored: Option<&str>, fresh: Option<&str>) -> bool {
    same_item_score(stored, fresh) >= SAME_ITEM
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriceDecision {
    pub next: Option<f64>,
    pub refused: Option<String>,
}

/// The price to write, if any; otherwise why not.
pub fn price_decision(stored: f64, fresh: Option<f64>) -> PriceDecision {
    let nothing = PriceDecision {
        next: None,
        refused: None,
    };
    let Some(fresh) = fresh.filter(|f| *f > 0.0) else {
        return nothing;
    };
    let next = round(fresh);
    if next == round(stored) {
        return nothing;
    }
    // `!(stored > 0)`: a stored price that is no number is refused too.
    if stored.is_nan() || stored <= 0.0 || (next - stored).abs() / stored > MAX_PRICE_SWING {
        return PriceDecision {
            next: None,
            refused: Some(format!(
                "price {} → {} moves more than {}%",
                to_string(stored),
                to_string(next),
                to_string(MAX_PRICE_SWING * 100.0)
            )),
        };
    }
    PriceDecision {
        next: Some(next),
        refused: None,
    }
}

#[cfg(test)]
#[path = "secondhand_showcase_tests.rs"]
pub(crate) mod tests;
