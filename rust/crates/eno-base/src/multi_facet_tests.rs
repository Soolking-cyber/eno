//! `multi-facet.jsonl` is what `oracle/facet.ts` recorded from TypeScript. `MULTI_FACET_FULL=<the unpacked full recording>` runs that too.

#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::json;

use super::*;

const CASES: &str = include_str!("../tests/fixtures/multi-facet.jsonl");

fn place(v: &Value) -> SellerFacetPlace<'_> {
    SellerFacetPlace {
        category_slug: v[0].as_str().unwrap(),
        subcategory_slug: v[1].as_str(),
        listing_type: v[2].as_str(),
    }
}

fn check(lines: &str) -> usize {
    let mut seen = 0;
    for line in lines.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let got = match c[0].as_str().unwrap() {
            "value" => {
                let (key, raw) = (c[1].as_str().unwrap(), c[2].as_str());
                json!([
                    is_multi_facet_key(key),
                    multi_facet_values(key, raw),
                    raw.and_then(|raw| canonical_facet_value(key, raw))
                ])
            }
            "facets" => {
                let place = place(&c[1]);
                let facets = seller_multi_facets(
                    place.category_slug,
                    place.subcategory_slug,
                    place.listing_type,
                );
                facets.iter().map(|f| f.key.as_str()).collect()
            }
            "tokens" => {
                // `[]` where the bag is `undefined`, `[bag]` otherwise.
                let was = (!c[4].is_null()).then(|| place(&c[4]));
                match seller_facet_tokens(c[1].as_str(), c[2].get(0), place(&c[3]), was) {
                    TokenWrite::Keep => json!("keep"),
                    TokenWrite::Null => Value::Null,
                    TokenWrite::Set(tokens) => json!([tokens]),
                }
            }
            other => panic!("{other}"),
        };
        assert_eq!(got, *c.as_array().unwrap().last().unwrap(), "{line}");
        seen += 1;
    }
    seen
}

#[test]
fn as_in_typescript() {
    let seen = check(CASES);
    assert!(seen > 300, "{seen}");
    if let Ok(path) = std::env::var("MULTI_FACET_FULL") {
        let seen = check(&std::fs::read_to_string(path).unwrap());
        assert!(seen > 30_000, "{seen}");
        println!("{seen} cases");
    }
}
