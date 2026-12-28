#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use serde_json::Value;

/// Written by `w/shared-lib-29/oracle/llms.ts` from the TypeScript with made-up registries, so no guide or tool carry changes it.
const CASES: &str = include_str!("../tests/fixtures/shared-lib-29-llms.jsonl");
const POOL: [&str; 2] = [
    include_str!("../tests/fixtures/shared-lib-29-llms-pool-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib-29-llms-pool-2.jsonl"),
];

fn counts(v: &Value) -> IndexMap<String, u64> {
    // Pairs, so the order of the database is kept.
    serde_json::from_value::<Vec<(String, u64)>>(v.clone())
        .unwrap()
        .into_iter()
        .collect()
}

fn facts(v: &Value) -> Option<SiteFacts> {
    (!v.is_null()).then(|| SiteFacts {
        live: v["live"].as_u64().unwrap(),
        linked: v["linked"].as_u64().unwrap(),
        home_feed: v["homeFeed"].as_u64().unwrap(),
        by_category: counts(&v["byCategory"]),
        motorbikes: v["motorbikes"].as_u64().unwrap(),
        by_city: ["hcmc", "hanoi", "daNang"].map(|c| counts(&v["byCity"][c])),
        read_at_ms: None,
    })
}

struct Pool {
    texts: Texts,
    shelves: Vec<Shelves>,
    lines: Vec<String>,
}

/// One thing a row: the texts, a set of registries, or a line of an answer.
fn pool() -> Pool {
    let mut texts = None;
    let (mut shelves, mut lines) = (Vec::new(), Vec::new());
    for row in POOL.iter().flat_map(|file| file.lines()) {
        let mut v: Value = serde_json::from_str(row).unwrap();
        if let Some(part) = v.get("part") {
            lines.push(part.as_str().unwrap().to_owned());
        } else if let Some(t) = v.get_mut("texts") {
            texts = Some(serde_json::from_value(t.take()).unwrap());
        } else {
            shelves.push(serde_json::from_value(v["shelves"].take()).unwrap());
        }
    }
    Pool {
        texts: texts.unwrap(),
        shelves,
        lines,
    }
}

#[test]
fn bodies_are_those_of_the_typescript() {
    let pool = pool();
    let index = |v: &Value| usize::try_from(v.as_u64().unwrap()).unwrap();
    let mut seen = 0;
    for row in CASES.lines() {
        let case: Value = serde_json::from_str(row).unwrap();
        let want: Vec<&str> = case["out"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| pool.lines[index(i)].as_str())
            .collect();
        let page = Page {
            origin: case["origin"].as_str().unwrap(),
            texts: &pool.texts,
            shelves: &pool.shelves[index(&case["shelf"])],
            now_ms: case["now"].as_i64().unwrap(),
        };
        let got = match case["kind"].as_str().unwrap() {
            "guides" => page.guides_body(),
            "teach" => page.teach_body(),
            kind => page.body(facts(&case["facts"]).as_ref(), kind == "full"),
        };
        assert_eq!(got, want.join("\n"), "case {seen}: {case}");
        seen += 1;
    }
    assert!(seen > 70, "{seen}");
}

#[test]
fn stamps_are_those_of_the_typescript() {
    let rows: Vec<(i64, String)> =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-29-stamps.json")).unwrap();
    assert!(rows.len() > 100);
    for (ms, want) in rows {
        assert_eq!(counts_stamp(ms), want, "{ms}");
    }
}

/// The export is whole and the address is put in everywhere, for the registries of today.
#[test]
fn todays_files_are_whole() {
    let texts = read().unwrap();
    assert_eq!(texts.language_names.len(), LANGUAGES.len());
    let cfg = SiteCfg::new(None);
    let now = 1_798_250_000_000;
    let short = marketplace_body(&cfg, None, false, now);
    let full = marketplace_body(&cfg, None, true, now);
    let guides = marketplace_guides_body(&cfg, now);
    let teach = teach_guides_body(&cfg, now);
    for body in [&short, &full, &guides, &teach] {
        assert!(!body.contains("{origin}") && !body.contains("origin.invalid"));
        assert!(body.ends_with('\n'));
    }
    assert!(short.encode_utf16().count() < 30_000);
    assert!(!short.contains("export ENO_BASE_URL"));
    assert!(full.contains("## Guide library") && full.contains("## Teaching in Vietnam"));
    assert!(full.contains(&format!("{}/tools/", "https://eno.vn")));
    assert_eq!(
        full.split("## For developers and agents").nth(1),
        short.split("## For developers and agents").nth(1)
    );
    let lower = full.to_lowercase();
    let head = lower.split("## guide library").next().unwrap();
    for word in ["e-visa", "evisa", "itinerary", "paypal", "passport"] {
        assert!(!head.contains(word), "{word}");
    }
}

/// The recording against the real registries (`oracle/llms-real.ts`): run once after an export.
#[test]
#[ignore = "needs ENO_LLMS_REAL, the file written by w/shared-lib-29/oracle/llms-real.ts"]
fn the_real_registries_give_the_typescript_bodies() {
    let path = std::env::var("ENO_LLMS_REAL").expect("ENO_LLMS_REAL");
    let recorded = std::fs::read_to_string(path).unwrap();
    let mut seen = 0;
    for row in recorded.lines() {
        let case: Value = serde_json::from_str(row).unwrap();
        let cfg = SiteCfg::new(case["origin"].as_str());
        let now = case["now"].as_i64().unwrap();
        let got = match case["kind"].as_str().unwrap() {
            "guides" => marketplace_guides_body(&cfg, now),
            "teach" => teach_guides_body(&cfg, now),
            kind => marketplace_body(&cfg, facts(&case["facts"]).as_ref(), kind == "full", now),
        };
        let want = case["out"].as_str().unwrap();
        let differs = got.lines().zip(want.lines()).find(|(a, b)| a != b);
        assert_eq!(differs, None, "{} at {now}", case["kind"]);
        assert_eq!(got, want);
        seen += 1;
    }
    assert!(seen >= 8, "{seen}");
}
