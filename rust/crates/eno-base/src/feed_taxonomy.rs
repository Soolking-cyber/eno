//! `src/lib/feed-taxonomy.ts`; unit `shared:lib#17`, note `shared-lib-17.md`.
//!
//! What pages and servers call: the category and subcategory a title files under. `brandFor` and `refreshPlacement` are called by
//! importers alone, which stay TypeScript. The patterns come from `contract/feed.json`.
//!
//! Others also import `ACCESSORY_SHELVES`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use js_compat::text::{trim, utf16_len};
use serde::Deserialize;

use crate::feed_model::{Compiled, Pattern, units};

/// Shelves whose products are made for another device.
pub const ACCESSORY_SHELVES: [&str; 5] = [
    "phone-cases",
    "screen-protectors",
    "cables-chargers",
    "power-banks",
    "accessories",
];

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tables {
    default_category: String,
    rules: Vec<(Pattern, String)>,
    subcategories: IndexMap<String, Vec<(Pattern, String)>>,
    lead_noise: Vec<Pattern>,
    gift_clauses: Vec<Pattern>,
    #[cfg(test)]
    accessory_shelves: Vec<String>,
}

#[derive(Deserialize)]
struct File {
    taxonomy: Tables,
}

fn read_tables() -> serde_json::Result<Tables> {
    serde_json::from_str::<File>(include_str!("../../../contract/feed.json"))
        .map(|file| file.taxonomy)
}

type Rules = Vec<(Compiled, String)>;

struct Taxonomy {
    default_category: String,
    rules: Rules,
    subcategories: IndexMap<String, Rules>,
    lead_noise: Vec<Compiled>,
    gift_clauses: Vec<Compiled>,
}

fn compile(rules: &[(Pattern, String)]) -> Rules {
    rules
        .iter()
        .filter_map(|(pattern, slug)| Some((Compiled::new(pattern)?, slug.clone())))
        .collect()
}

static TAXONOMY: LazyLock<Taxonomy> = LazyLock::new(|| {
    let tables = read_tables().unwrap_or_else(|error| {
        tracing::error!(%error, "feed.json: taxonomy");
        Tables::default()
    });
    Taxonomy {
        rules: compile(&tables.rules),
        subcategories: tables
            .subcategories
            .iter()
            .map(|(category, rules)| (category.clone(), compile(rules)))
            .collect(),
        lead_noise: tables.lead_noise.iter().filter_map(Compiled::new).collect(),
        gift_clauses: tables
            .gift_clauses
            .iter()
            .filter_map(Compiled::new)
            .collect(),
        default_category: tables.default_category,
    }
});

fn first_match<'a>(rules: &'a Rules, text: &[u16]) -> Option<&'a str> {
    rules
        .iter()
        .find(|(re, _)| re.test(text))
        .map(|(_, slug)| slug.as_str())
}

/// `categoryFor`: the first rule that matches the title as it is, else `electronics`.
#[must_use]
pub fn category_for(name: &str) -> String {
    first_match(&TAXONOMY.rules, &units(name))
        .unwrap_or(&TAXONOMY.default_category)
        .to_owned()
}

/// `subcategoryFor`: judged on the title without its decorative prefix and its gift clause.
///
/// A name every JavaScript object has (`toString`) throws there; here it is an unknown category.
#[must_use]
pub fn subcategory_for(category_slug: &str, name: &str) -> Option<String> {
    let clean = without_gift_clause(&without_lead_noise(name));
    let rules = TAXONOMY.subcategories.get(category_slug)?;
    first_match(rules, &units(&clean)).map(str::to_owned)
}

/// `withoutLeadNoise`: emoji, marketing tags and marketing words in front of the product's noun.
fn without_lead_noise(name: &str) -> String {
    let mut out = units(name);
    for _ in 0..4 {
        let next = TAXONOMY
            .lead_noise
            .iter()
            .fold(out.clone(), |text, re| re.replace(&text, "", false));
        if next == out {
            break;
        }
        out = next;
    }
    let out = String::from_utf16_lossy(&out);
    match trim(&out) {
        "" => trim(name).to_owned(),
        kept => kept.to_owned(),
    }
}

/// `withoutGiftClause`: the title without the free gift it advertises, unless that takes most of it.
#[must_use]
pub fn without_gift_clause(name: &str) -> String {
    let cut = TAXONOMY
        .gift_clauses
        .iter()
        .fold(units(name), |text, re| re.replace(&text, " ", true));
    let cut = String::from_utf16_lossy(&cut);
    let cut = trim(&cut);
    if utf16_len(cut) as f64 >= utf16_len(name) as f64 * 0.4 {
        cut.to_owned()
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;

    use super::*;

    const CASES: &str = include_str!("../tests/fixtures/feed_taxonomy.jsonl");
    /// The shelves, in the order the recording lists them.
    const SHELVES: [&str; 4] = [
        "electronics",
        "furniture-appliances",
        "books-stationery",
        "vehicles",
    ];

    fn check(line: &str) {
        let case: Value = serde_json::from_str(line).unwrap();
        let text = case[0].as_str().unwrap();
        assert_eq!(category_for(text), case[1].as_str().unwrap(), "{line}");
        assert_eq!(
            without_gift_clause(text),
            case[2].as_str().unwrap(),
            "{line}"
        );
        assert_eq!(
            without_lead_noise(text),
            case[3].as_str().unwrap(),
            "{line}"
        );
        for (at, shelf) in SHELVES.iter().enumerate() {
            let got = subcategory_for(shelf, text);
            assert_eq!(got.as_deref(), case[4][at].as_str(), "{shelf} {line}");
        }
    }

    /// `ENO_FEED_FULL=<folder>` runs the whole recording (oracle/full, unpacked) instead.
    #[test]
    fn answers_as_the_typescript_does() {
        let full = std::env::var("ENO_FEED_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/feed_taxonomy.jsonl")).unwrap());
        let cases = full.as_deref().unwrap_or(CASES);
        cases.lines().for_each(check);
        assert!(cases.lines().count() > 200);
    }

    #[test]
    fn a_dotless_i_is_no_i() {
        for title in [
            "\u{131}Phone 15 Pro",
            "\u{131}Pad Air M2",
            "T\u{131}vi Samsung 55",
        ] {
            assert_eq!(subcategory_for("electronics", title), None, "{title}");
        }
    }

    /// Decision 28. The titles of `oracle/hostile.ts`.
    /// `HOSTILE_UNITS`: their length, 250 unless given.
    #[test]
    #[ignore = "a measurement: run it with --release --nocapture"]
    fn hostile_titles_in_time() {
        let parts = [
            "(",
            "(tặng",
            "tặng ",
            " ",
            "1",
            "combo 1",
            "combo (tặng ",
            "case ",
            "macbook ",
            "iphone case for ",
            " - ",
            " -  kèm",
            "sale - ",
            "[sale ",
            "mua 1 ",
            "pin ",
            "galaxy z ",
            "xiaomi 1",
            "màn hình ",
            "dây sạc ",
            "a",
        ];
        let length = std::env::var("HOSTILE_UNITS").map_or(250, |n| n.parse().unwrap());
        // The patterns are compiled on first use: not part of a title's time.
        let start = std::time::Instant::now();
        crate::feed_model::model_for("");
        subcategory_for("electronics", "");
        println!("the patterns {:?}", start.elapsed());
        for part in parts {
            let title: String = part.chars().cycle().take(length).collect();
            let start = std::time::Instant::now();
            crate::feed_model::model_for(&title);
            category_for(&title);
            for shelf in SHELVES {
                subcategory_for(shelf, &title);
            }
            let took = start.elapsed();
            println!("{length} {part:?} {took:?}");
            assert!(took.as_secs() < 5, "{part:?} {took:?}");
        }
    }

    #[test]
    fn every_pattern_compiles() {
        let tables = read_tables().unwrap();
        assert_eq!(TAXONOMY.rules.len(), tables.rules.len());
        assert_eq!(TAXONOMY.rules.len(), 9);
        assert_eq!(TAXONOMY.subcategories.len(), 3);
        for (category, rules) in &tables.subcategories {
            assert_eq!(
                TAXONOMY.subcategories[category].len(),
                rules.len(),
                "{category}"
            );
        }
        assert_eq!(TAXONOMY.lead_noise.len(), 3);
        assert_eq!(TAXONOMY.gift_clauses.len(), 4);
        assert_eq!(tables.accessory_shelves, ACCESSORY_SHELVES);
        assert_eq!(category_for(""), "electronics");
        assert_eq!(subcategory_for("toString", "laptop"), None);
    }
}
