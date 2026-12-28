//! Expected values were recorded from the TypeScript by `w/area-page-og-1/oracle/x.ts`.

use eno_imports::coffee_prices::{CoffeeKind, DayPrice};
use eno_imports::robusta_coffee_price_vietnam_load_coffee_prices::CoffeeLot;
use eno_listings::rent_index::{DistrictRow, RentIndex, Stats};
use serde::Deserialize;
use serde_json::{Value, json};

use super::*;
use crate::guide_cards::{
    guide_card_params, guide_card_paths, guide_card_slugs, guide_card_text, parse_guide_card,
};

const RENT: &str = include_str!("../tests/fixtures/area-page-og-1-rent.jsonl");
const COFFEE: &str = include_str!("../tests/fixtures/area-page-og-1-coffee.jsonl");
const REST: &str = include_str!("../tests/fixtures/area-page-og-1-rest.jsonl");

#[derive(Deserialize)]
struct Case {
    f: String,
    i: Value,
    o: Value,
}

#[derive(Deserialize)]
struct Rent {
    /// `[slug, partOf, n, median, p25, p75]`
    d: Vec<(
        String,
        Option<String>,
        f64,
        Option<f64>,
        Option<f64>,
        Option<f64>,
    )>,
    city: Option<f64>,
    at: String,
    lang: String,
}

#[derive(Deserialize)]
struct Lot {
    t: String,
    vi: Option<String>,
    k: String,
    s: Vec<(String, f64)>,
}

#[derive(Deserialize)]
struct Coffee {
    lots: Vec<Lot>,
    at: String,
    lang: String,
    drop: String,
}

#[derive(Deserialize)]
struct Labels {
    /// `[n, price]`
    s: Vec<(f64, f64)>,
    h: f64,
}

#[derive(Deserialize)]
struct Meta {
    origin: String,
    name: String,
    lang: String,
    title: String,
    alt: String,
    at: String,
    usage: Option<String>,
}

fn rent(c: Rent) -> Value {
    let stats = |n, median, p25, p75| Stats {
        n,
        median,
        p25,
        p75,
        ..Stats::default()
    };
    let index = RentIndex {
        rules_version: 1.0,
        computed_at: c.at,
        read: 0.0,
        used: 0.0,
        excluded: Default::default(),
        city_wide: [("apartment".to_owned(), stats(0.0, c.city, None, None))].into(),
        city_bands: Default::default(),
        districts: c
            .d
            .into_iter()
            .map(|(slug, part_of, n, median, p25, p75)| DistrictRow {
                name: format!("Quận {slug}"),
                name_en: format!("District {slug}"),
                slug,
                part_of,
                total: n,
                cells: [("apartment".to_owned(), stats(n, median, p25, p75))].into(),
                bands: Default::default(),
            })
            .collect(),
        unassigned: 0.0,
        sources: Vec::new(),
        source_shares: None,
    };
    json!(rent_chart(&index, chart_lang(&c.lang)))
}

fn coffee(c: Coffee) -> Value {
    let lots: Vec<CoffeeLot> = c
        .lots
        .into_iter()
        .enumerate()
        .map(|(i, l)| CoffeeLot {
            id: i.to_string(),
            title: l.t,
            title_vi: l.vi,
            seller_name: String::new(),
            kind: if l.k == "commercial" {
                CoffeeKind::Commercial
            } else {
                CoffeeKind::Specialty
            },
            price: 0.0,
            per_bag: 0.0,
            per_tonne: 0.0,
            series: l
                .s
                .into_iter()
                .map(|(day, price)| DayPrice { day, price })
                .collect(),
        })
        .collect();
    let at = DbTime::from_millis(date::parse(&c.at).unwrap() as i64).unwrap();
    let keep = |ch: char| is_space(ch) || (ch <= '\u{ffff}' && !c.drop.contains(ch));
    json!(coffee_chart(&lots, at, chart_lang(&c.lang), keep))
}

fn labels(c: Labels) -> Value {
    let series: Vec<LineSeries> =
        c.s.into_iter()
            .map(|(n, price)| LineSeries {
                n,
                legend: String::new(),
                points: vec![DayPrice {
                    day: "2026-12-01".to_owned(),
                    price,
                }],
            })
            .collect();
    json!(end_labels(
        &series,
        |d| d.len() as f64 * 3.5,
        |v| v - 3.0,
        c.h
    ))
}

fn meta(c: Meta) -> Value {
    let name = parse_chart_file(&format!("{}.png", c.name)).unwrap().0;
    let lang = chart_lang(&c.lang);
    let object = chart_image_object(&ImageObjectOpts {
        origin: &c.origin,
        name,
        lang,
        title: &c.title,
        alt: &c.alt,
        as_of: &c.at,
        usage_info: c.usage.as_deref(),
    });
    let page = format!("{}/p", c.origin);
    json!([
        object,
        chart_share_image(name, lang, &c.alt),
        chart_embed_snippet(&c.origin, name, &page, &c.alt)
    ])
}

fn read<T: serde::de::DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).unwrap()
}

/// The slugs of a recorded list of cards.
fn recorded_slugs(cards: &Value) -> Vec<String> {
    let cards = cards.as_array().unwrap().iter();
    cards
        .map(|card| card[0].as_str().unwrap().to_owned())
        .collect()
}

/// The cards of `slugs`, in order of their addresses. The list grows with every guide, and the recording does not.
fn cards_of(cards: &Value, slugs: &[String]) -> Value {
    let cards = cards.as_array().unwrap().iter();
    let mut kept: Vec<Value> = cards
        .filter(|card| slugs.iter().any(|slug| card[0] == **slug))
        .cloned()
        .collect();
    kept.sort_by_key(Value::to_string);
    json!(kept)
}

fn answer(f: &str, i: Value, want: Value) -> Value {
    match f {
        "rent" => rent(read(i)),
        "coffee" => coffee(read(i)),
        "labels" => labels(read(i)),
        "meta" => meta(read(i)),
        "file" => json!(
            parse_chart_file(&read::<String>(i))
                .map(|(n, l)| json!({ "name": n.as_str(), "lang": l.as_str() }))
        ),
        "parseCard" => {
            let segs: Vec<String> = read(i);
            let segs: Vec<&str> = segs.iter().map(String::as_str).collect();
            json!(parse_guide_card(&segs))
        }
        "card" => {
            let slug: String = read(i);
            json!([guide_card_text(&slug), guide_card_paths(&slug)])
        }
        "params" => cards_of(&json!(guide_card_params()), &recorded_slugs(&want)),
        other => panic!("unknown case {other}"),
    }
}

/// JSON with every number as a double, as JavaScript has it, and the keys in their order.
fn text(v: &Value) -> String {
    match v {
        Value::Number(n) => format!("{}", n.as_f64().unwrap()),
        Value::Array(a) => format!("[{}]", a.iter().map(text).collect::<Vec<_>>().join(",")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("{k:?}:{}", text(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        other => other.to_string(),
    }
}

fn check(cases: &str) -> usize {
    let mut count = 0;
    for line in cases.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        // `to_value` and not the text of a struct: the order of the keys is that of the fields.
        let now: Vec<String> = guide_card_slugs().map(str::to_owned).collect();
        let want = match case.f.as_str() {
            "params" => cards_of(&case.o, &now),
            // A guide that is gone since has no card.
            "card" if !case.o[0].is_null() && !now.iter().any(|slug| case.i == **slug) => continue,
            _ => case.o,
        };
        let got = answer(&case.f, case.i, want.clone());
        assert_eq!(text(&got), text(&want), "{line}");
        count += 1;
    }
    count
}

#[test]
fn rent_charts_are_the_typescript_ones() {
    assert!(check(RENT) >= 20);
}

#[test]
fn coffee_charts_are_the_typescript_ones() {
    assert!(check(COFFEE) >= 15);
}

#[test]
fn the_rest_is_the_typescript_one() {
    assert!(check(REST) >= 150);
}

/// The whole recording, unpacked: `PAGE_PICTURES_CASES=<file>`.
#[test]
#[ignore = "needs the unpacked full recording"]
fn the_full_recording() {
    let path = std::env::var("PAGE_PICTURES_CASES").unwrap();
    let count = check(&std::fs::read_to_string(path).unwrap());
    println!("{count} cases");
    assert!(count > 20_000);
}
