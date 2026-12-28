//! Expected values are the TypeScript's own, recorded by `w/shared-lib-20/oracle/gen.ts`. The first line of a recording is the table
//! of page fragments; every other line is `[function, input, JSON.stringify(answer)]`.

use std::collections::BTreeMap;

use js_compat::json::stringify;
use serde::Serialize;
use serde_json::{Value, json};

use super::*;

fn text_of_value(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn out<T: Serialize>(v: &T) -> String {
    stringify(v).unwrap_or_default()
}

fn answer(name: &str, x: &Value, fragments: &[String]) -> String {
    let s = text_of_value(x);
    let pair = |i: usize| x.get(i).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let part = |i: usize| x.get(i).and_then(Value::as_str);
    match name {
        "decode" => out(&decode_entities(s)),
        "text" => out(&text_of(s)),
        "area" => out(&parse_area_m2(s)),
        "count" => out(&positive_count(s)),
        "target" => out(&allowed_target(s)),
        "image" => out(&allowed_image(s)),
        "original" => out(&original_image_url(s)),
        "sitemap" => out(&is_property_sitemap(s)),
        "urlset" => out(&parse_urlset(s)),
        "district" => out(&district_of(part(0), part(1))),
        "building" => out(&building_name_key(s)),
        "vnd" => out(&usd_to_vnd(pair(0), pair(1))),
        "rent" => out(&rent_line(x.as_f64().unwrap_or(f64::NAN))),
        "gone" => out(&is_gone_status(
            x.as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .unwrap_or_default(),
        )),
        "city" => {
            let k = match s {
                "hcmc" => CityKey::Hcmc,
                "hanoi" => CityKey::Hanoi,
                _ => CityKey::Danang,
            };
            out(&[city_name(k), city_name_en(k)])
        }
        "stage" => out(&stage_record(x)),
        "page" => {
            let html = x
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| fragments.get(usize::try_from(i.as_u64()?).ok()?))
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("\n");
            let page = match parse_honeycomb_page(&html, "u") {
                Ok(record) => json!(record),
                Err(drop) => json!(drop),
            };
            let fields: BTreeMap<String, &str> = detail_fields(&html).into_iter().collect();
            let fields: Vec<(String, &str)> = fields.into_iter().collect();
            out(&(page, fields, gallery_images(&html)))
        }
        _ => format!("unknown function {name}"),
    }
}

fn mend_halves(json: &str) -> String {
    let mut out = String::new();
    let mut rest = json;
    while let Some((before, after)) = rest.split_once("\\ud") {
        let hex = after.get(..3).filter(|h| {
            h.starts_with(['8', '9', 'a', 'b', 'c', 'd', 'e', 'f'])
                && h.bytes().all(|b| b.is_ascii_hexdigit())
        });
        out.push_str(before);
        if hex.is_some() {
            out.push('\u{fffd}');
            rest = after.get(3..).unwrap_or_default();
        } else {
            out.push_str("\\ud");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Answers every line of a recording; gives how many there were.
fn replay(recording: &str) -> usize {
    let mut lines = recording.lines();
    let fragments: Vec<String> = lines
        .next()
        .and_then(|l| serde_json::from_str(l).ok())
        .unwrap_or_default();
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in lines {
        let case: (String, Value, Option<String>) = serde_json::from_str(line).unwrap_or_default();
        let (name, input, expected) = case;
        let got = answer(&name, &input, &fragments);
        // Half of a surrogate pair is the one thing a Rust text cannot hold: it is U+FFFD here (a listed difference).
        // `JSON.stringify` writes an escape of this shape for nothing else.
        let expected = expected.map(|e| mend_halves(&e));
        if Some(&got) != expected.as_ref() {
            wrong.push(format!("{name} {input}\n  ts   {expected:?}\n  rust {got}"));
        }
        count += 1;
    }
    let shown = wrong.iter().take(8).cloned().collect::<Vec<_>>().join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {count} differ\n{shown}",
        wrong.len()
    );
    count
}

#[test]
fn text_functions_answer_as_the_typescript() {
    assert!(replay(include_str!("../tests/fixtures/honeycomb-text.jsonl")) > 700);
}

#[test]
fn staged_records_answer_as_the_typescript() {
    assert!(replay(include_str!("../tests/fixtures/honeycomb-stage.jsonl")) > 60);
}

#[test]
fn pages_answer_as_the_typescript() {
    assert!(replay(include_str!("../tests/fixtures/honeycomb-page.jsonl")) > 70);
}

/// The full recording (`oracle/full/`), unpacked; run by hand with `HC_FULL=<file>`.
#[test]
#[ignore = "needs the unpacked full recording"]
fn the_full_recording() {
    let path = std::env::var("HC_FULL").unwrap_or_default();
    let recording = std::fs::read_to_string(path).unwrap_or_default();
    let count = replay(&recording);
    println!("compared {count} inputs");
    assert!(count > 10_000);
}

#[test]
fn every_pattern_compiles_and_every_city_has_a_name() {
    for re in [
        &ENTITY,
        &LOC,
        &LASTMOD,
        &PROPERTY_SITEMAP,
        &TARGET,
        &IMAGE,
        &THUMB_SIZE,
        &DETAIL,
        &COUNT,
        &AREA,
        &THOUSANDS_EN,
        &THOUSANDS_VI,
        &BACKGROUND,
        &HEADER_STRIP,
        &DIGITS,
        &BODY_ID,
        &SHORTLINK_REL_FIRST,
        &SHORTLINK_HREF_FIRST,
        &CATEGORIES,
        &CATEGORY_LINK,
        &TITLE,
        &PRICE_LABEL,
        &POST_ID,
        &SLUG,
        &DISTRICT_NUMBER,
        &DISTRICT_PREFIX,
        &DISTRICT_SUFFIX,
        &DISTRICT_PART,
        &LEADING_THE,
    ] {
        assert!(re.is_some());
    }
    for k in [CityKey::Hcmc, CityKey::Hanoi, CityKey::Danang] {
        assert_ne!(city_name(k), "");
    }
}
