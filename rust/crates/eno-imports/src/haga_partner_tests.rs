#![allow(clippy::unwrap_used, clippy::panic)]

use std::fmt::Write as _;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

fn cases() -> impl Iterator<Item = Value> {
    [
        include_str!("../tests/fixtures/haga_partner-text-1.jsonl"),
        include_str!("../tests/fixtures/haga_partner-maps-1.jsonl"),
        include_str!("../tests/fixtures/haga_partner-maps-2.jsonl"),
        include_str!("../tests/fixtures/haga_partner-maps-3.jsonl"),
        include_str!("../tests/fixtures/haga_partner-groups-1.jsonl"),
        include_str!("../tests/fixtures/haga_partner-groups-2.jsonl"),
    ]
    .into_iter()
    .flat_map(str::lines)
    .map(|line| serde_json::from_str(line).unwrap())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn s(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn lang(v: &Value) -> Lang {
    if v == "vi" { Lang::Vi } else { Lang::En }
}

fn read_of(v: &Value) -> HagaRead {
    HagaRead {
        en: s(&v["en"]),
        vi: s(&v["vi"]),
    }
}

fn page_of(v: &Value) -> Option<HagaPage> {
    v.is_object().then(|| HagaPage {
        title: text(&v["title"]),
        sku: text(&v["sku"]),
        price: v["price"].as_f64(),
        stock: v["stock"].as_f64(),
        intro: text(&v["intro"]),
        image: text(&v["image"]),
        gallery: Vec::new(),
        crumbs: v["crumbs"].as_array().unwrap().iter().map(s).collect(),
        description: text(&v["description"]),
    })
}

fn record_of(v: &Value) -> HagaRecord {
    HagaRecord {
        slug: s(&v["slug"]),
        url: s(&v["url"]),
        kind: if v["kind"] == "used" {
            "used"
        } else {
            "service"
        },
        list_name: s(&v["listName"]),
        list_prices: Vec::new(),
        vi: page_of(&v["vi"]),
        en: page_of(&v["en"]),
    }
}

fn hash(p: &HagaPlan) -> String {
    let r = &p.row;
    let price = number::to_string(r.price);
    let negotiable = r.negotiable.to_string();
    let mut all = vec![
        r.external_id.as_str(),
        &r.title,
        &r.title_vi,
        &r.description,
        &r.description_vi,
        &price,
        &r.price_unit,
        &r.currency,
        &negotiable,
        &r.listing_type,
        r.condition.as_deref().unwrap_or("null"),
        &r.category_slug,
        &r.subcategory_slug,
        &r.city,
        &r.district,
        &r.location,
        &r.search_text,
        &p.source_url,
    ];
    all.extend(p.images.iter().map(String::as_str));
    Sha256::digest(all.join("\u{1}").as_bytes())
        .iter()
        .fold(String::new(), |mut out, b| {
            write!(out, "{b:02x}").unwrap();
            out
        })
}

fn answer(r: Result<HagaPlan, Refusal>) -> Value {
    match r {
        Ok(plan) => json!({ "ok": true, "hash": hash(&plan) }),
        Err(x) => json!({ "ok": false, "reason": x.reason, "detail": x.detail }),
    }
}

/// The oracle's `itemsOf`.
fn items_of(spec: &Value) -> Vec<ServiceItem> {
    let n = spec["n"].as_u64().unwrap() as usize;
    let pad = spec["pad"].as_u64().unwrap() as usize;
    let images = spec["images"].as_u64().unwrap() as usize;
    let bad = spec["bad"].as_u64().map(|b| b as usize);
    let prices = [
        800_000.0,
        1_500_000.0,
        2_350_000.0,
        11_000_000.0,
        11_700_000.0,
    ];
    (0..n)
        .map(|i| {
            let model = match spec["model"].as_u64().unwrap() {
                0 => format!("iPhone {} Pro Max", 10 + i % 6),
                1 => "iPhone 11".to_owned(),
                2 => String::new(),
                _ => format!("Dell Latitude {} {i}", "9".repeat(100)),
            };
            let tail = if spec["titles"] == 1 {
                format!(" {}", "x".repeat(pad))
            } else {
                String::new()
            };
            let title_en = trim(&format!("{model} OEM screen replacement {i}{tail}")).to_owned();
            let image = if bad == Some(i) {
                Some("/NoImage".to_owned())
            } else {
                (images > 0).then(|| format!("/Images/{}.jpg", i % images))
            };
            let record = HagaRecord {
                slug: format!("p{i}"),
                url: String::new(),
                kind: "service",
                list_name: String::new(),
                list_prices: Vec::new(),
                vi: Some(HagaPage {
                    title: Some("t".to_owned()),
                    sku: None,
                    price: Some(1.0),
                    stock: None,
                    intro: None,
                    image,
                    gallery: Vec::new(),
                    crumbs: Vec::new(),
                    description: None,
                }),
                en: None,
            };
            ServiceItem {
                record,
                title_en: if bad == Some(i + 1000) {
                    "call 0925435688".to_owned()
                } else {
                    title_en
                },
                title_vi: format!("Thay màn {model} {i}"),
                price: prices[i % 5],
                terms_en: (i % 3 != 0).then(|| "warranty 3 months".to_owned()),
                terms_vi: Some(
                    if i % 4 != 0 {
                        "bảo hành 3 tháng"
                    } else {
                        ""
                    }
                    .to_owned(),
                ),
            }
        })
        .collect()
}

fn group_of(spec: &Value) -> &'static HagaServiceGroup {
    &service_groups()[spec["groupAt"].as_u64().unwrap() as usize]
}

fn run(f: &str, a: &[Value]) -> Value {
    match f {
        "readOn" => {
            let read = haga_read_on(a[0].as_f64().unwrap());
            json!({ "en": read.en, "vi": read.vi })
        }
        "priceBlock" => json!(haga_used_price_block(
            a[0].as_f64().unwrap(),
            &read_of(&a[1]),
            lang(&a[2])
        )),
        "readLine" => json!(service_read_line(&read_of(&a[0]), lang(&a[1]))),
        "text" => json!(haga_text(a[0].as_str(), a[1].as_str())),
        "terms" => json!(item_terms(a[0].as_str(), lang(&a[1]))),
        "rank" => json!(iphone_rank(a[0].as_str().unwrap())),
        "kind" => json!(service_kind(a[0].as_str().unwrap()).as_str()),
        "model" => json!(service_model(a[0].as_str().unwrap())),
        "device" => {
            let mut record = record_of(&json!({
                "slug": "", "url": "", "kind": "service", "listName": "", "vi": null, "en": null
            }));
            record.vi = a[0]
                .as_array()
                .and_then(|c| page_of(&json!({ "crumbs": c })));
            json!(service_device(&record))
        }
        "seller" => {
            let seller: Option<HagaSeller> = serde_json::from_value(a[0].clone()).unwrap();
            json!(haga_seller_refusal(seller.as_ref()))
        }
        "used" => answer(map_haga_used(&record_of(&a[0]), &read_of(&a[1]))),
        "group" => {
            let records: Vec<HagaRecord> = a[0].as_array().unwrap().iter().map(record_of).collect();
            let (groups, refused) = group_haga_services(&records);
            let read = default_read();
            let groups: Vec<Value> = groups
                .iter()
                .map(|(g, items)| {
                    let lines: Vec<Value> = items
                        .iter()
                        .map(|i| {
                            json!([
                                i.record.slug,
                                i.title_en,
                                i.title_vi,
                                num(i.price),
                                i.terms_en,
                                i.terms_vi
                            ])
                        })
                        .collect();
                    json!({ "key": g.key, "items": lines, "map": answer(map_haga_service_group(g, items, &read)) })
                })
                .collect();
            let refused: Vec<Value> = refused
                .iter()
                .map(|(slug, reason)| json!({ "slug": slug, "reason": reason }))
                .collect();
            json!({ "refused": refused, "groups": groups })
        }
        "map" => answer(map_haga_service_group(
            group_of(&a[0]),
            &items_of(&a[0]),
            &read_of(&a[1]),
        )),
        "parts" => {
            let min = a[0]["minParts"].as_f64().unwrap();
            let items = items_of(&a[0]);
            match map_haga_service_parts(group_of(&a[0]), &items, &read_of(&a[1]), min) {
                Ok(parts) => {
                    let parts: Vec<Value> = parts
                        .iter()
                        .map(|p| {
                            let slugs: Vec<&str> =
                                p.items.iter().map(|i| i.record.slug.as_str()).collect();
                            json!({ "part": num(p.part), "of": num(p.of), "key": p.key,
                                    "title": p.title, "items": slugs, "hash": hash(&p.plan) })
                        })
                        .collect();
                    json!({ "ok": true, "parts": parts })
                }
                Err(x) => answer(Err(x)),
            }
        }
        _ => panic!("unknown {f}"),
    }
}

/// A number as JSON writes it.
fn num(n: f64) -> Value {
    if n.fract() == 0.0 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

#[test]
fn as_the_typescript_writes() {
    let mut n = 0;
    let mut wrong = Vec::new();
    for case in cases() {
        let f = s(&case["f"]);
        let got = run(&f, case["a"].as_array().unwrap());
        let same = if f == "rank" || f == "seller" {
            got.as_f64() == case["r"].as_f64() && got.as_str() == case["r"].as_str()
        } else {
            got == case["r"]
        };
        if !same {
            let mut args = case["a"].to_string();
            args.truncate(args.floor_char_boundary(600));
            wrong.push(format!("{f} {args}\n  want {}\n  got  {got}", case["r"]));
        }
        n += 1;
    }
    assert!(
        wrong.is_empty(),
        "{} of {n}:\n{}",
        wrong.len(),
        wrong.iter().take(4).cloned().collect::<Vec<_>>().join("\n")
    );
    assert!(n > 550, "{n}");
}

#[test]
fn every_pattern_and_group_is_there() {
    let patterns = [
        &CONTACT_LINE,
        &MARKETING_HEAD,
        &POLICY_POINTER,
        &HEADING_MARKS,
        &NO_IMAGE,
        &ACTIVE_ONLINE_WORDS,
        &WARRANTY_FIRST,
        &NO_WARRANTY_EN,
        &NO_WARRANTY_VI,
        &WARRANTY_EN,
        &WARRANTY_VI,
        &TIME_EN,
        &TIME_VI,
        &MONTHS,
        &NONE_WORD,
        &IPHONE,
        &OPENS_WITH_REPAIR,
        &MODEL_END,
    ];
    assert!(patterns.iter().all(|p| p.is_some()));
    assert!(KINDS.iter().all(|(p, _)| p.is_some()));
    assert_eq!(service_groups().len(), 18);
    assert_eq!(service_groups()[0].key, "iphone-screen");
}

#[test]
fn the_names_are_those_of_the_contract() {
    let contract: Value =
        serde_json::from_str(include_str!("../../../contract/haga-partner.json")).unwrap();
    let read = default_read();
    let here = json!({
        "handle": HAGA_HANDLE, "name": HAGA_NAME, "site": HAGA_SITE, "district": DISTRICT, "location": LOCATION,
        "read": { "en": read.en, "vi": read.vi },
    });
    assert_eq!(contract["haga"], here);
    assert_eq!(contract["externalPrefix"], HAGA_EXTERNAL_PREFIX);
}
