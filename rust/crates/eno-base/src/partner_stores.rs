//! `src/lib/partner-stores.ts`; unit `shared:lib#38`, note `shared-lib-38.md`.
//!
//! The partner shops and what was measured to reach each one. The table is `contract/partner-stores.json`, exported from the TypeScript and
//! never edited by hand. It holds crawl notes and stays on the server: `StoreConfig` cannot be serialised.
//! `url_match` and `html_price` are JavaScript patterns: compile them with `regress`, `html_price` with the flag `i`. One known difference:
//! with `i`, `regress` 0.12 takes a dotless `ı` for an `i`, which JavaScript does not. The flag `u` is no way out: the pattern escapes a quote.

use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Adapter {
    Woocommerce,
    Haravan,
    Sapo,
    SitemapJsonld,
    CollectionCrawl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Condition {
    Used,
    New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdFrom {
    Slug,
    Path,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShowcaseSignals {
    /// A feed shop whose feed is refused is read through its product pages.
    #[serde(default)]
    pub page_fallback: bool,
    /// `WooCommerce`: the category a sold product is filed under, whatever its `is_in_stock` says.
    pub sold_category_id: Option<u64>,
    /// `WooCommerce`: a product served without any category is in the sold category only.
    #[serde(default)]
    pub empty_categories_means_sold: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StoreConfig {
    pub domain: String,
    pub name: String,
    pub city: String,
    pub adapter: Adapter,
    pub endpoint: String,
    /// A claim about the goods; `None` where the shop gives no signal.
    pub condition: Option<Condition>,
    /// `sitemap-jsonld` only: the sitemaps to enumerate; an index is not followed.
    #[serde(default)]
    pub sitemaps: Vec<String>,
    /// `collection-crawl` only: the collection pages to page through.
    #[serde(default)]
    pub collections: Vec<String>,
    /// How the collection paginates, `{n}` being the page; `?page={n}` when absent.
    pub page_param: Option<String>,
    /// Pages read per collection; 40 when absent.
    pub max_pages: Option<u32>,
    /// The pattern a product address must match.
    pub url_match: Option<String>,
    /// A pattern whose one group holds the price, for pages whose JSON-LD has no usable offer.
    pub html_price: Option<String>,
    /// Where the external id comes from; the slug when absent.
    pub id_from: Option<IdFrom>,
    pub note: Option<String>,
    /// Why the shop is neither imported nor fetched any more. Its row stays for the listings already imported.
    pub retired: Option<String>,
    /// Why the importer creates nothing for the shop, though its live rows refresh.
    pub refresh_only: Option<String>,
    pub showcase: Option<ShowcaseSignals>,
}

fn read_stores() -> serde_json::Result<Vec<StoreConfig>> {
    serde_json::from_str(include_str!("../../../contract/partner-stores.json"))
}

/// The shops in the order of the TypeScript, which the rotation and the reports follow.
///
/// The file is compiled in and a test reads it, so the empty list is never served.
pub static PARTNER_STORES: LazyLock<Vec<StoreConfig>> = LazyLock::new(|| {
    read_stores().unwrap_or_else(|error| {
        tracing::error!(%error, "partner-stores.json");
        Vec::new()
    })
});

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use regress::Regex;
    use serde_json::{Map, Value, json};
    use std::collections::HashSet;

    /// A page and the price in it.
    type Read = (String, Option<String>);

    /// Written by `oracle/cases.ts` from the TypeScript.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Cases {
        /// For each shop, by path: a text's UTF-16 length and hash, a list's length, any other value as it is.
        fields: Vec<Vec<Value>>,
        live: Vec<String>,
        retired: Vec<String>,
        refresh_only: Vec<String>,
        /// The shop; a page and the price the pattern reads from it.
        prices: Vec<(String, Vec<Read>)>,
        /// The shop; addresses and whether its pattern matches them.
        matches: Vec<(String, Vec<(String, bool)>)>,
    }

    fn cases() -> Cases {
        let text = include_str!("../tests/fixtures/shared-lib-38.json");
        serde_json::from_str(text).unwrap()
    }

    /// The parsed shop as the TypeScript object, absent keys left out.
    fn as_object(s: &StoreConfig) -> Map<String, Value> {
        let adapter = match s.adapter {
            Adapter::Woocommerce => "woocommerce",
            Adapter::Haravan => "haravan",
            Adapter::Sapo => "sapo",
            Adapter::SitemapJsonld => "sitemap-jsonld",
            Adapter::CollectionCrawl => "collection-crawl",
        };
        let condition = s.condition.map(|c| match c {
            Condition::Used => "used",
            Condition::New => "new",
        });
        let id_from = s.id_from.map(|i| match i {
            IdFrom::Slug => "slug",
            IdFrom::Path => "path",
        });
        let mut all = Map::new();
        let mut put = |key: &str, value: Value| all.insert(key.to_owned(), value);
        put("domain", json!(s.domain));
        put("name", json!(s.name));
        put("city", json!(s.city));
        put("adapter", json!(adapter));
        put("endpoint", json!(s.endpoint));
        put("condition", json!(condition));
        for (key, list) in [("sitemaps", &s.sitemaps), ("collections", &s.collections)] {
            if !list.is_empty() {
                put(key, json!(list));
            }
        }
        for (key, value) in [
            ("pageParam", json!(s.page_param)),
            ("maxPages", json!(s.max_pages)),
            ("urlMatch", json!(s.url_match)),
            ("htmlPrice", json!(s.html_price)),
            ("idFrom", json!(id_from)),
            ("note", json!(s.note)),
            ("retired", json!(s.retired)),
            ("refreshOnly", json!(s.refresh_only)),
        ] {
            if !value.is_null() {
                put(key, value);
            }
        }
        if let Some(signals) = &s.showcase {
            let mut inner = Map::new();
            if signals.page_fallback {
                inner.insert("pageFallback".to_owned(), json!(true));
            }
            if let Some(id) = signals.sold_category_id {
                inner.insert("soldCategoryId".to_owned(), json!(id));
            }
            if signals.empty_categories_means_sold {
                inner.insert("emptyCategoriesMeansSold".to_owned(), json!(true));
            }
            put("showcase", Value::Object(inner));
        }
        all
    }

    fn walk(value: &Value, at: &str, out: &mut Vec<Value>) {
        let below = |key: &str| match at {
            "" => key.to_owned(),
            _ => format!("{at}.{key}"),
        };
        match value {
            Value::String(text) => {
                let hash = text.encode_utf16().fold(0_u32, |hash, unit| {
                    hash.wrapping_mul(31).wrapping_add(u32::from(unit))
                });
                out.push(json!([at, text.encode_utf16().count(), hash]));
            }
            Value::Array(list) => {
                out.push(json!([at, "list", list.len()]));
                for (i, item) in list.iter().enumerate() {
                    walk(item, &below(&i.to_string()), out);
                }
            }
            Value::Object(object) => {
                for (key, item) in object {
                    walk(item, &below(key), out);
                }
            }
            other => out.push(json!([at, other])),
        }
    }

    #[test]
    fn every_field_is_the_one_of_the_typescript() {
        assert_eq!(read_stores().unwrap().len(), PARTNER_STORES.len());
        let fields = cases().fields;
        assert_eq!((PARTNER_STORES.len(), fields.len()), (23, 23));
        for (ours, mut theirs) in PARTNER_STORES.iter().zip(fields) {
            let mut out = Vec::new();
            walk(&Value::Object(as_object(ours)), "", &mut out);
            // The order of the keys means nothing to any reader of the table.
            let path = |row: &Value| row[0].as_str().unwrap().to_owned();
            out.sort_by_key(path);
            theirs.sort_by_key(path);
            assert_eq!(out, theirs, "{}", ours.domain);
        }
    }

    #[test]
    fn domains_and_names_are_unique_and_plain() {
        let domains: HashSet<_> = PARTNER_STORES.iter().map(|s| &s.domain).collect();
        let names: HashSet<_> = PARTNER_STORES.iter().map(|s| &s.name).collect();
        assert_eq!((domains.len(), names.len()), (23, 23));
        for s in PARTNER_STORES.iter() {
            assert_eq!(s.domain, s.domain.to_lowercase());
            assert!(!s.domain.starts_with("www."), "{}", s.domain);
            assert_eq!(js_compat::text::nfc(&s.name), s.name);
        }
    }

    /// JavaScript asks `!s.retired`, which an empty reason would pass; there is none, so `is_none()` says the same.
    #[test]
    fn the_same_shops_are_retired_and_refresh_only() {
        let domains = |keep: fn(&StoreConfig) -> bool| -> Vec<String> {
            let kept = PARTNER_STORES.iter().filter(|s| keep(s));
            kept.map(|s| s.domain.clone()).collect()
        };
        let cases = cases();
        assert_eq!(domains(|s| s.retired.is_none()), cases.live);
        assert_eq!(domains(|s| s.retired.is_some()), cases.retired);
        assert_eq!(domains(|s| s.refresh_only.is_some()), cases.refresh_only);
        let empty = |text: &Option<String>| text.as_deref() == Some("");
        let reasons = PARTNER_STORES
            .iter()
            .flat_map(|s| [&s.retired, &s.refresh_only]);
        assert!(!reasons.into_iter().any(empty));
    }

    /// `partner-import-rules.test.ts`, "the partner shop list".
    #[test]
    fn the_shops_removed_in_november_say_so() {
        let earlier = [
            "daitailoc.com",
            "dienmaycholon.com",
            "fptshop.com.vn",
            "hoanghamobile.com",
            "hshop.vn",
            "thegioididong.com",
        ];
        for s in PARTNER_STORES.iter() {
            let reason = s.retired.as_deref().unwrap();
            let november = reason.starts_with("Owner 2026-11-18: removed");
            assert_ne!(
                november,
                earlier.contains(&s.domain.as_str()),
                "{}",
                s.domain
            );
        }
    }

    #[test]
    fn the_address_patterns_match_as_in_javascript() {
        let matches = cases().matches;
        let with_pattern = PARTNER_STORES.iter().filter(|s| s.url_match.is_some());
        assert_eq!(with_pattern.count(), matches.len());
        for (domain, addresses) in matches {
            let shop = PARTNER_STORES.iter().find(|s| s.domain == domain).unwrap();
            let pattern = shop.url_match.as_deref().unwrap();
            let regex = Regex::new(pattern).unwrap();
            for (address, matched) in addresses {
                assert_eq!(
                    regex.find(&address).is_some(),
                    matched,
                    "{domain} {address:?}"
                );
            }
        }
    }

    #[test]
    fn the_price_pattern_reads_as_in_javascript() {
        let prices = cases().prices;
        let with_pattern = PARTNER_STORES.iter().filter(|s| s.html_price.is_some());
        assert_eq!((with_pattern.count(), prices.len()), (1, 1));
        for (domain, pages) in prices {
            let shop = PARTNER_STORES.iter().find(|s| s.domain == domain).unwrap();
            let regex = Regex::with_flags(shop.html_price.as_deref().unwrap(), "i").unwrap();
            for (page, price) in pages {
                let read = regex.find(&page).and_then(|m| m.group(1));
                let read = read.map(|at| page[at].to_owned());
                // The one known difference, see the top of the file. When this fails, `regress` has mended it.
                if page.contains('ı') {
                    assert_eq!((read.as_deref(), price), (Some("5"), None), "{page:?}");
                } else {
                    assert_eq!(read, price, "{page:?}");
                }
            }
        }
    }

    /// The rules of the type: an unknown key, adapter, condition or id source is a fault, not something to pass over.
    #[test]
    fn a_shop_the_type_does_not_know_is_refused() {
        let shop = json!({
            "domain": "a.test", "name": "A", "city": "B", "adapter": "sapo", "endpoint": "", "condition": null, "idFrom": "slug",
        });
        let read = |value: &Value| serde_json::from_value::<StoreConfig>(value.clone());
        assert_eq!(read(&shop).unwrap().id_from, Some(IdFrom::Slug));
        for (key, value) in [
            ("adapter", json!("magento")),
            ("condition", json!("Used")),
            ("idFrom", json!("sku")),
            ("showcase", json!({"sold": 1})),
            ("extra", json!(1)),
        ] {
            let mut wrong = shop.clone();
            wrong[key] = value;
            assert!(read(&wrong).is_err(), "{key}");
        }
    }
}
