#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use super::*;

fn lines() -> impl Iterator<Item = Value> {
    include_str!("../tests/fixtures/shared-lib-46-facts.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

fn json_text<T: Serialize>(value: &T) -> String {
    js_compat::json::stringify(value).unwrap()
}

#[test]
fn attributes_as_typescript() {
    let mut n = 0;
    for v in lines().filter(|v| v["fn"] == "attrs") {
        let a = v["a"].as_object();
        let now = v["now"].as_i64().unwrap();
        let rows = rental_cost_rows(a);
        let got = [
            json_text(&rows),
            json_text(&rental_fact_hidden_keys(a)),
            json_text(&rental_fact_rows(a, now)),
            json_text(&bedrooms_of(a)),
            json_text(&deposit_summary(&rows, v["rent"].as_f64())),
        ];
        for (i, got) in got.iter().enumerate() {
            assert_eq!(got, v["out"][i].as_str().unwrap(), "{i} {v}");
        }
        n += 1;
    }
    assert!(n > 100, "{n}");
}

#[test]
fn fees_and_labels_as_typescript() {
    let mut n = 0;
    for v in lines() {
        match v["fn"].as_str() {
            Some("fee") => {
                let got = plausible_fee(v["key"].as_str().unwrap(), &v["v"], v.get("unit"));
                assert_eq!(got, v["out"].as_i64(), "{v}");
                n += 1;
            }
            Some("labels") => {
                let want = v["out"].as_object().unwrap();
                assert_eq!(want.len(), RENTAL_FACT_LABELS.len());
                for (key, pair) in want {
                    assert_eq!(&rental_fact_label(key), pair, "{key}");
                }
                assert_eq!(json!(RENTAL_FACT_KEYS), v["keys"]);
                for (key, min, max) in RENTAL_FEE_RANGE {
                    assert_eq!(v["min"][key], min);
                    assert_eq!(v["max"][key], max);
                }
            }
            _ => {}
        }
    }
    assert!(n > 200, "{n}");
}

#[test]
fn cards_as_typescript() {
    assert!(cards("card") > 150);
}

#[test]
fn amenities_as_typescript() {
    assert!(cards("amenities") > 20);
}

/// The recorded cases of one function.
fn cards(which: &str) -> usize {
    let mut n = 0;
    for v in include_str!("../tests/fixtures/shared-lib-46-cards.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
    {
        if v["fn"] != which {
            continue;
        }
        let s = |k: &str| v["in"][k].as_str().map(str::to_owned);
        match v["fn"].as_str() {
            Some("card") => {
                let input = CardFactsInput {
                    category_slug: s("categorySlug"),
                    subcategory_slug: s("subcategorySlug"),
                    listing_type: s("listingType"),
                    currency: s("currency"),
                    attributes: v["in"]["attributes"].as_object().cloned(),
                    area_m2: v["in"]["areaM2"].as_f64(),
                };
                assert_eq!(
                    rental_facts_apply(
                        input.category_slug.as_deref(),
                        input.subcategory_slug.as_deref(),
                        input.listing_type.as_deref(),
                        input.currency.as_deref()
                    ),
                    v["apply"] == true,
                    "{v}"
                );
                assert_eq!(json_text(&card_home_facts(&input)), v["out"], "{v}");
            }
            Some("amenities") => {
                let got = amenity_options(
                    v["in"][0].as_str(),
                    v["in"][1].as_str().unwrap(),
                    v["in"][2].as_str(),
                );
                assert_eq!(json_text(&got), v["out"], "{v}");
            }
            _ => continue,
        }
        n += 1;
    }
    n
}
