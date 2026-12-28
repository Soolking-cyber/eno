//! Every expected value is the TypeScript's own (`fleet/w/shared-lib-2/oracle/record.ts`).
#![allow(clippy::unwrap_used)]

use super::*;

const CASES: [&str; 4] = [
    include_str!("../tests/fixtures/ad_banned_1.jsonl"),
    include_str!("../tests/fixtures/ad_banned_2.jsonl"),
    include_str!("../tests/fixtures/ad_banned_3.jsonl"),
    include_str!("../tests/fixtures/ad_banned_4.jsonl"),
];
const TEXTS: &str = include_str!("../tests/fixtures/ad_banned_text.jsonl");

fn classify_line(line: &str) -> Option<String> {
    let case: Value = serde_json::from_str(line).unwrap();
    let i = &case["in"];
    let input = AdBanInput {
        title: i["title"].as_str(),
        title_vi: i["titleVi"].as_str(),
        description: i["description"].as_str(),
        description_vi: i["descriptionVi"].as_str(),
        category: i["category"].as_str(),
        subcategory: i["subcategory"].as_str(),
        merchant: i["merchant"].as_str(),
    };
    let got = serde_json::to_value(classify_ad_banned(&input)).unwrap();
    let book = is_book_listing(input.title, input.title_vi, input.category);
    (got != case["out"] || case["book"] != book)
        .then(|| format!("{line}\n  Rust: {got} book {book}"))
}

fn text_line(line: &str) -> Option<String> {
    let r = RULES.as_ref().unwrap();
    let case: Value = serde_json::from_str(line).unwrap();
    let t = case["t"].as_str();
    let prep = prep_ad_text(t);
    let mut got = serde_json::json!({ "prep": prep });
    // The parsers take prepared text; the TypeScript was asked with the same.
    got["abv"] = serde_json::json!(parse_abv(r, &prep, false));
    got["abvDrink"] = serde_json::json!(parse_abv(r, &prep, true));
    got["age"] = parse_infant_age(r, &prep).map_or(Value::Null, |a| {
        let kind = if a.explicit { "explicit" } else { "bare" };
        serde_json::json!({ "loMonths": a.lo_months, "kind": kind })
    });
    got["stage"] = serde_json::json!(parse_stage(r, &prep));
    let number = |v: &Value| v.as_f64();
    let same = got["prep"] == case["prep"]
        && number(&got["abv"]) == number(&case["abv"])
        && number(&got["abvDrink"]) == number(&case["abvDrink"])
        && got["age"] == case["age"]
        && got["stage"] == case["stage"];
    (!same).then(|| format!("{line}\n  Rust: {got}"))
}

fn report(wrong: &[String], n: usize) {
    let first: Vec<&String> = wrong.iter().take(10).collect();
    assert!(
        wrong.is_empty(),
        "{} of {n} differ: {first:#?}",
        wrong.len()
    );
}

#[test]
fn the_patterns_load() {
    let file: Value =
        serde_json::from_str(include_str!("../../../contract/ad-banned.json")).unwrap();
    assert!(load(&file).is_some());
    assert_eq!(serde_json::to_value(AD_BAN_RULES).unwrap(), file["rules"]);
}

#[test]
fn listings_are_classified_as_the_typescript() {
    let lines: Vec<&str> = CASES.iter().flat_map(|f| f.lines()).collect();
    assert!(lines.len() > 900, "{}", lines.len());
    let wrong: Vec<String> = lines.iter().filter_map(|l| classify_line(l)).collect();
    report(&wrong, lines.len());
}

#[test]
fn texts_are_read_as_the_typescript() {
    let wrong: Vec<String> = TEXTS.lines().filter_map(text_line).collect();
    assert!(TEXTS.lines().count() > 300);
    report(&wrong, TEXTS.lines().count());
}

#[test]
#[ignore = "needs the full recording, unpacked: AD_BANNED_FULL=<cases.jsonl> AD_TEXT_FULL=<texts.jsonl>"]
fn the_full_recording() {
    let read = |name: &str| std::fs::read_to_string(std::env::var(name).unwrap()).unwrap();
    let cases = read("AD_BANNED_FULL");
    let wrong: Vec<String> = cases.lines().filter_map(classify_line).collect();
    report(&wrong, cases.lines().count());
    let texts = read("AD_TEXT_FULL");
    let wrong: Vec<String> = texts.lines().filter_map(text_line).collect();
    report(&wrong, texts.lines().count());
    println!(
        "compared {} listings and {} texts",
        cases.lines().count(),
        texts.lines().count()
    );
}
