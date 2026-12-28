//! Expected answers are the TypeScript's (`oracle/cases.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

const ROWS: &str = include_str!("../tests/fixtures/feed_diversity.jsonl");
const MORE_ROWS: &str = include_str!("../tests/fixtures/feed_diversity_2.jsonl");
const SELLERS: &str = include_str!("../tests/fixtures/feed_diversity_sellers.json");
const MISC: &str = include_str!("../tests/fixtures/feed_diversity_misc.jsonl");

#[derive(Clone, Debug, Default)]
struct Row {
    id: String,
    seller: Option<String>,
    sub: Option<String>,
    kind: Option<String>,
    condition: Option<String>,
    category: Option<String>,
    cover: Option<String>,
    brand: Option<String>,
    model: Option<String>,
}

impl Row {
    /// A packed row: the seller by its place in the list, the cover without its host.
    fn read(at: usize, v: &Value, sellers: &[Option<String>]) -> Self {
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let seller = v[0].as_u64().map_or_else(
            || text(&v[0]),
            |n| sellers[usize::try_from(n).unwrap()].clone(),
        );
        Self {
            id: format!("r{at}"),
            seller,
            sub: text(&v[1]),
            kind: text(&v[2]),
            condition: text(&v[3]),
            category: text(&v[4]),
            cover: v[5].as_str().map(|c| {
                if c.is_empty() {
                    String::new()
                } else {
                    format!("https://x/{c}")
                }
            }),
            brand: text(&v[6]),
            model: text(&v[7]),
        }
    }
}

/// The short forms the recording uses for a seat's name.
fn short(key: &str) -> String {
    let key = match key.split_once("-import-seller-") {
        Some((board, n))
            if !board.is_empty() && board.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') =>
        {
            format!("~{n}")
        }
        _ => key.to_owned(),
    };
    key.replacen("__no-seller__", "?", 1)
        .replacen("__catalogue__", "*", 1)
}

struct Case {
    line: String,
    want: Value,
    rows: Vec<Row>,
    covers: Vec<(String, Option<String>)>,
}

/// `ENO_FEED_FULL=<folder>` reads the whole recording (oracle/full, unpacked) in place of the part kept here.
fn recorded(name: &str, kept: &str) -> String {
    std::env::var("ENO_FEED_FULL").map_or_else(
        |_| kept.to_owned(),
        |dir| std::fs::read_to_string(format!("{dir}/{name}")).unwrap(),
    )
}

fn cases() -> Vec<Case> {
    let sellers: Vec<Option<String>> = serde_json::from_str(SELLERS).unwrap();
    let text = recorded("feed_diversity.jsonl", &format!("{ROWS}{MORE_ROWS}"));
    text.lines()
        .map(|line| {
            let case: Value = serde_json::from_str(line).unwrap();
            let want = case[1].clone();
            let packed = want["packed"].as_array().unwrap().iter().enumerate();
            let rows: Vec<Row> = packed.map(|(at, v)| Row::read(at, v, &sellers)).collect();
            let covers = rows
                .iter()
                .zip(want["covers"].as_array().unwrap())
                .map(|(r, v)| {
                    let images = v.as_str().map(|s| s.replace('~', "https://x/"));
                    (r.id.clone(), images)
                })
                .collect();
            Case {
                line: line.to_owned(),
                want,
                rows,
                covers,
            }
        })
        .collect()
}

fn named(rows: &[(String, Option<String>)]) -> Value {
    rows.iter().map(|r| r.0.as_str()).collect()
}

impl Diversifiable for Row {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        self.seller.as_deref()
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.sub.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        self.kind.as_deref()
    }
    fn condition(&self) -> Option<&str> {
        self.condition.as_deref()
    }
    fn category_slug(&self) -> Option<&str> {
        self.category.as_deref()
    }
}

impl RailRow for Row {
    fn cover(&self) -> Option<&str> {
        self.cover.as_deref()
    }
    fn brand_slug(&self) -> Option<&str> {
        self.brand.as_deref()
    }
    fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }
}

/// Stands in for `image_hash_url::hash_from_url` (another unit): the first `-h` and 16 hex digits before a dot.
fn hash(url: &str) -> Option<String> {
    url.split("-h").skip(1).find_map(|rest| {
        let (hex, _) = rest.split_once('.')?;
        (hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hex.to_ascii_lowercase())
    })
}

/// Stands in for `image_hash_url::hamming_hex`.
fn distance(a: &str, b: &str) -> u32 {
    let read = |hex| u64::from_str_radix(hex, 16).unwrap();
    (read(a) ^ read(b)).count_ones()
}

fn ids(rows: &[Row]) -> Value {
    rows.iter().map(|r| r.id.as_str()).collect()
}

fn options(o: &Value) -> RailOptions {
    let number = |v: &Value| v.as_u64().map(|n| usize::try_from(n).unwrap());
    let flag = |k: &str| o[k].as_bool().unwrap();
    RailOptions {
        take: number(&o["take"]).unwrap(),
        min: number(&o["min"]).unwrap(),
        per_seat: number(&o["perSeat"]),
        model_scope: if o["modelScope"] == "global" {
            ModelScope::Global
        } else {
            ModelScope::Seller
        },
        shared_seats: flag("sharedSeats"),
        interleave: flag("interleave"),
        fill_capped: flag("fillCapped"),
    }
}

#[test]
fn rows_are_dealt_as_the_typescript_deals_them() {
    let cases = cases();
    assert!(cases.len() > 80, "{}", cases.len());
    for Case {
        line,
        want: c,
        rows,
        covers,
    } in cases
    {
        let opts = SeatOptions {
            shared_seats: c["opts"]["sharedSeats"].as_bool().unwrap(),
            goods_seats: c["opts"]["goodsSeats"].as_bool().unwrap(),
        };
        let keys: Vec<String> = rows.iter().map(|r| short(&seat_key(r, opts))).collect();
        assert_eq!(json!(keys), c["keys"], "{line}");
        let used: Vec<bool> = rows.iter().map(is_second_hand_goods).collect();
        assert_eq!(json!(used), c["used"], "{line}");
        let dealt = diversify_by_seller(rows.clone(), opts);
        assert_eq!(ids(&dealt), c["dealt"], "{line}");
        assert_eq!(
            ids(&reserve_goods_seats(rows.clone())),
            c["goods"],
            "{line}"
        );

        let (distinct, repeats) = split_covers_with(covers, |r| r.1.as_deref(), hash);
        assert_eq!(named(&distinct), c["distinct"], "{line}");
        assert_eq!(named(&repeats), c["repeats"], "{line}");

        let rail = rail_with(rows.clone(), options(&c["rail"]), hash, distance);
        assert_eq!(ids(&rail), c["railOut"], "{line}");
        let number = |v: &Value| usize::try_from(v.as_u64().unwrap()).unwrap();
        let crowd = crowding_sellers(&rows, number(&c["take"]), number(&c["per"]));
        assert_eq!(json!(crowd), c["crowd"], "{line}");
    }
}

#[test]
fn the_rest_answers_as_the_typescript_does() {
    for line in recorded("feed_diversity_misc.jsonl", MISC).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let input = &case[1];
        let got = match case[0].as_str().unwrap() {
            "params" => json!(goods_seats_for(&js_compat::url::parse_query(
                input.as_str().unwrap()
            ))),
            "shared" => json!(shared_seats_for(input[0].as_str(), input[1].as_str())),
            "applies" => json!(diversity_applies_to(input.as_str().unwrap())),
            _ => {
                let groups: Vec<Vec<u64>> = serde_json::from_value(input.clone()).unwrap();
                json!(merge_round_robin(groups))
            }
        };
        assert_eq!(got, case[2], "{line}");
    }
}

#[test]
fn the_constants_are_those_of_the_typescript() {
    let tables = read_tables().unwrap();
    assert_eq!(tables.window, FEED_DIVERSITY_WINDOW);
    assert_eq!(tables.default_sort, DEFAULT_FEED_SORT);
    assert_eq!(tables.goods_seats, GOODS_SEATS);
    assert_eq!(
        GOODS_SEATS.iter().map(|s| s.min).max(),
        Some(GOODS_SEAT_ROWS)
    );
    assert_eq!(SHARED_SEAT_SUBCATEGORIES.len(), 1);
    assert_eq!(SHARED_SEAT_SELLERS.len(), 5);
    assert_eq!(SHARED_SEAT_SELLERS["job-boards"].len(), 25);
    assert_eq!(GOODS_CATEGORY_SLUGS.len(), 9);
    let both = SeatOptions {
        shared_seats: true,
        goods_seats: true,
    };
    assert_eq!(HOME_FEED_SEATS, both);
}

#[test]
fn the_real_picture_hashes() {
    for case in cases() {
        let rail = diversify_rail(case.rows, options(&case.want["rail"]));
        assert_eq!(ids(&rail), case.want["railOut"], "{}", case.line);
        let (distinct, _) = split_repeated_covers(case.covers, |r| r.1.as_deref());
        assert_eq!(named(&distinct), case.want["distinct"], "{}", case.line);
    }
}
