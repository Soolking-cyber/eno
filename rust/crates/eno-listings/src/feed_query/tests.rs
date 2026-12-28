//! Against `tests/fixtures/feed-query-*`: `feed-query.ts` on a real database, recorded by `w/shared-app_api_listings-1/oracle/filters.ts`.
//! Every clause is compared by itself, in its place, and then the rows that the whole filter finds. `FEED_FULL` names a folder with the full
//! recording, unpacked, to read instead.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

#[path = "seed.rs"]
pub(crate) mod seed;

use std::fmt::Write;

use js_compat::json;
use serde_json::{Value, json};

use super::*;
use crate::feed_window::FeedSource;
use crate::rental_journey_stock::StockSource;
use crate::stale_noindex::Departures;
use seed::Run;

const COLUMNS: [Column; 40] = [
    Column::Id,
    Column::Verified,
    Column::Status,
    Column::SellerId,
    Column::ExternalId,
    Column::CategoryId,
    Column::SubcategorySlug,
    Column::ListingType,
    Column::Featured,
    Column::Price,
    Column::PriceUnit,
    Column::Condition,
    Column::Title,
    Column::TitleVi,
    Column::Location,
    Column::District,
    Column::City,
    Column::Lat,
    Column::Lng,
    Column::BuildingKey,
    Column::SearchText,
    Column::BrandSlug,
    Column::Model,
    Column::MarketPosition,
    Column::Attributes,
    Column::FacetTokens,
    Column::PostedAt,
    Column::CreatedAt,
    Column::UpdatedAt,
    Column::SoldAt,
    Column::TakenDownAt,
    Column::Video,
    Column::Images,
    Column::AffiliateUrl,
    Column::Year,
    Column::MileageKm,
    Column::EngineL,
    Column::EngineCc,
    Column::AreaM2,
    Column::SalaryM,
];

fn scalar(column: Column, v: &Value) -> Scalar {
    match v {
        Value::Bool(v) => Scalar::Flag(*v),
        Value::String(v) => match column {
            Column::PostedAt => {
                let ms = js_compat::date::parse(v).unwrap();
                Scalar::Time(DbTime::from_millis(ms as i64).unwrap())
            }
            _ => Scalar::Text(v.clone()),
        },
        // JSON has no infinity.
        Value::Null => Scalar::Number(f64::INFINITY.into()),
        v => {
            let n = v.as_f64().unwrap();
            match column {
                // Prisma cuts the fraction off on the way to these.
                Column::Year | Column::MileageKm | Column::EngineCc | Column::SalaryM => {
                    Scalar::Whole(n as i64)
                }
                _ => Scalar::Number(n.into()),
            }
        }
    }
}

/// A Prisma filter as the TypeScript printed it.
fn from_prisma(v: &Value) -> ListingWhere {
    let list = |v: &Value| match v {
        Value::Array(parts) => parts.iter().map(from_prisma).collect(),
        one => vec![from_prisma(one)],
    };
    let mut all = Vec::new();
    for (name, v) in v.as_object().unwrap() {
        match name.as_str() {
            "AND" => all.push(ListingWhere::And(list(v))),
            "OR" => all.push(ListingWhere::Or(list(v))),
            "NOT" => {
                assert!(v.is_object(), "{v}");
                all.push(ListingWhere::Not(Box::new(from_prisma(v))));
            }
            "category" => {
                let slug = v["slug"].as_str().unwrap().to_owned();
                all.push(ListingWhere::CategorySlug(vec![slug]));
            }
            name => {
                let column = COLUMNS.iter().find(|c| c.as_str() == name);
                let column = *column.unwrap_or_else(|| panic!("{name}"));
                all.extend(tests_of(column, v).into_iter().map(|test| is(column, test)));
            }
        }
    }
    ListingWhere::And(all)
}

fn tests_of(column: Column, v: &Value) -> Vec<Test> {
    let one = |v: &Value| scalar(column, v);
    let many = |v: &Value| v.as_array().unwrap().iter().map(one).collect();
    if v.is_null() {
        return vec![Test::Null];
    }
    let Some(tests) = v.as_object() else {
        return vec![Test::Equals(one(v))];
    };
    let any_case = tests.get("mode").is_some_and(|mode| mode == "insensitive");
    let tests = tests.iter().filter(|(how, _)| *how != "mode");
    let test = |(how, v): (&String, &Value)| {
        let text = || v.as_str().unwrap().to_owned();
        match how.as_str() {
            "contains" => Test::Contains {
                text: text(),
                any_case,
            },
            "startsWith" => Test::StartsWith {
                text: text(),
                any_case,
            },
            "endsWith" => Test::EndsWith {
                text: text(),
                any_case,
            },
            "in" => Test::In(many(v)),
            "notIn" => Test::NotIn(many(v)),
            "gte" => Test::AtLeast(one(v)),
            "lte" => Test::AtMost(one(v)),
            "not" if v.is_null() => Test::NotNull,
            "not" => Test::Differs(one(v)),
            other => panic!("{other}"),
        }
    };
    tests.map(test).collect()
}

/// One way to write a filter: no brackets that change nothing, and what has no order in a fixed one.
fn plain(filter: &ListingWhere) -> ListingWhere {
    let flat = |parts: &[ListingWhere], and: bool| {
        let mut all = Vec::new();
        for part in parts {
            match plain(part) {
                ListingWhere::And(inner) if and => all.extend(inner),
                ListingWhere::Or(inner) if !and => all.extend(inner),
                other => all.push(other),
            }
        }
        all.sort_by_cached_key(|part| format!("{part:?}"));
        all
    };
    let mut all = match filter {
        ListingWhere::And(parts) => flat(parts, true),
        ListingWhere::Or(parts) => flat(parts, false),
        ListingWhere::Not(inner) => return ListingWhere::Not(Box::new(plain(inner))),
        ListingWhere::Is(column, Test::In(values)) => {
            let mut values = values.clone();
            values.sort_by_cached_key(|value| format!("{value:?}"));
            return is(*column, Test::In(values));
        }
        other => return other.clone(),
    };
    if all.len() == 1 {
        return all.remove(0);
    }
    match filter {
        ListingWhere::And(_) => ListingWhere::And(all),
        _ => ListingWhere::Or(all),
    }
}

fn lines(names: &[&str], fixtures: &[&str]) -> Vec<Value> {
    let read = |text: &str| -> Vec<Value> {
        let lines = text.lines();
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    match std::env::var("FEED_FULL") {
        Ok(folder) => read(&std::fs::read_to_string(format!("{folder}/{}", names[0])).unwrap()),
        Err(_) => fixtures.iter().flat_map(|text| read(text)).collect(),
    }
}

/// A bit for each row found, as `oracle/filters.ts` writes them.
async fn found(listings: &ListingDb, filter: &ListingWhere) -> String {
    let rows = FeedSource::rows(listings, filter.clone(), [KEY].into(), 0, 1000).await;
    let mut bits = [0_u8; 23];
    for row in rows.unwrap() {
        let at: usize = row.id[1..].parse().unwrap();
        bits[at / 8] |= 1 << (at % 8);
    }
    let mut out = String::new();
    for byte in bits {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

/// The filter against its recording: `[clauses, where price, words and subcategory are, scalars, rows]`.
async fn compare(
    listings: &ListingDb,
    clauses: &[ListingWhere],
    got: Result<FeedFilters, FeedError>,
    want: &Value,
    case: &str,
) {
    if want[3] == "fails" {
        assert!(matches!(got, Err(FeedError::Refused(_))), "{case}");
        return;
    }
    let got = got.unwrap_or_else(|error| panic!("{error} {case}"));
    let index = |v: &Value| usize::try_from(v.as_u64().unwrap()).unwrap();
    let wanted: Vec<_> = want[0].as_array().unwrap().iter().map(index).collect();
    let kept: Vec<_> = got.clauses.iter().map(|c| plain(&c.filter)).collect();
    for (at, (mine, theirs)) in kept.iter().zip(&wanted).enumerate() {
        assert_eq!(*mine, clauses[*theirs], "clause {at} of {case}");
    }
    assert_eq!(kept.len(), wanted.len(), "{case}");
    let place = |tag| {
        let mut places = (0_i64..).zip(&got.clauses).filter(|(_, c)| c.tag == tag);
        let place = places.next().map_or(-1, |(at, _)| at);
        assert!(places.next().is_none(), "{case}");
        place
    };
    let places = [Tag::Price, Tag::Text, Tag::Subcategory].map(place);
    assert_eq!(json!(places), want[1], "{case}");
    let finite = |n: Option<f64>| n.filter(|n| n.is_finite());
    let mut scalars = json!([
        got.category,
        got.q,
        got.inferred_district,
        got.sort,
        got.featured_only,
        got.limit,
        got.offset,
        finite(got.price_min),
        finite(got.price_max),
        got.histogram,
        got.loose_match,
        got.priority_category,
        got.sale_scope_from_words,
        got.intent_scope_from_words.map(intent_word),
        got.teachers_in,
    ]);
    if case.contains("offset=999") {
        // Past 64 bits: TypeScript prints 1e20.
        assert_eq!(scalars[6], i64::MAX);
        scalars[6] = want[2][6].clone();
    }
    let text = |v: &Value| json::stringify(v).unwrap();
    assert_eq!(text(&scalars), text(&want[2]), "{case}");
    assert_eq!(found(listings, &got.all()).await, want[3], "{case}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_filters_and_the_same_rows() {
    let run = Run::start().await;
    let clauses = lines(
        &["feed-query-clauses-1.jsonl"],
        &[
            include_str!("../../tests/fixtures/feed-query-clauses-1.jsonl"),
            include_str!("../../tests/fixtures/feed-query-clauses-2.jsonl"),
        ],
    );
    let clauses: Vec<_> = clauses.iter().map(|v| plain(&from_prisma(v))).collect();
    let cases = lines(
        &["feed-query-cases-1.jsonl"],
        &[
            include_str!("../../tests/fixtures/feed-query-cases-1.jsonl"),
            include_str!("../../tests/fixtures/feed-query-cases-2.jsonl"),
            include_str!("../../tests/fixtures/feed-query-cases-3.jsonl"),
        ],
    );
    let feeds = Feeds::new(&run.cx, run.edition.clone());
    let mut plainer = 0;
    for case in &cases {
        let text = case[0].as_str().unwrap();
        let now = DbTime::from_millis(case[1].as_i64().unwrap()).unwrap();
        let on = |at: usize| case[2][at] == 1;
        let p = Query::parse(text);
        let memo = RequestMemo::new();
        let o = FeedOptions {
            infer_district: on(0),
            include_teachers: on(1),
            now,
            no_commission: on(2),
            intent_scope: on(3),
        };
        let built = feeds.build_feed_filters(Some(&memo), &p, &o).await;
        compare(feeds.listings(), &clauses, built, &case[3], text).await;
        let resolved = feeds.resolve_feed_filters(Some(&memo), &p, now, on(2));
        compare(feeds.listings(), &clauses, resolved.await, &case[4], text).await;
        plainer += usize::from(case[3][0] != case[4][0]);
        let word = case[5][0].as_str().unwrap();
        let n = feeds.count_for_query(Some(&memo), &p, word, now).await;
        assert_eq!(
            n.map_or(json!("fails"), |n| json!(n)),
            case[5][1],
            "{word:?} in {text}"
        );
    }
    assert!(
        cases.len() > 300 && plainer > 10,
        "{} {plainer}",
        cases.len()
    );
    let nul = Query::parse("q=a%00b");
    let nul = feeds.resolve_feed_filters(None, &nul, DbTime::now(), false);
    assert!(matches!(nul.await, Err(FeedError::Refused(_))));
    let below = Query::parse("limit=-5");
    let below = feeds.resolve_feed_filters(None, &below, DbTime::now(), false);
    assert_eq!(below.await.unwrap().limit, 24);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answer_about_ids() {
    let run = Run::start().await;
    let feeds = Feeds::new(&run.cx, run.edition.clone());
    let text = include_str!("../../tests/fixtures/feed-query-ids.jsonl");
    let mut count = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let mut p = Query::parse("");
        if let Some(ids) = case[1].as_str() {
            p.set("ids", ids);
            p.set("lang", "ko");
        }
        let got = feeds.ids_fast_path(None, &p, DbTime::now()).await.unwrap();
        let mut got: Value = serde_json::from_str(&json::stringify(&got).unwrap()).unwrap();
        if let Some(cards) = got.get_mut("listings").and_then(Value::as_array_mut) {
            for card in cards.iter_mut().skip(3) {
                *card = card["id"].take();
            }
        }
        assert_eq!(
            json::stringify(&got).unwrap(),
            json::stringify(&case[2]).unwrap(),
            "{}",
            case[0]
        );
        count += 1;
    }
    assert_eq!(count, 10);
}

/// The reads that no recording here goes through, on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_other_reads() {
    let run = Run::start().await;
    let feeds = Feeds::new(&run.cx, run.edition.clone());
    let db = feeds.listings();
    let live = equals(Column::Status, "active");
    let cards = FeedSource::rows(db, live.clone(), [KEY].into(), 0, 1000);
    let cards = cards.await.unwrap();
    let all = i64::try_from(cards.len()).unwrap();
    assert!(cards.is_sorted_by(|a, b| a.id > b.id) && all > 100);
    assert_eq!(StockSource::count(db, live.clone()).await.unwrap(), all);
    assert_eq!(Departures::count(db, live.clone(), 7).await.unwrap(), 7);
    let least = cards.iter().map(|c| c.price).min_by(f64::total_cmp);
    assert_eq!(
        StockSource::cheapest(db, live.clone()).await.unwrap(),
        least
    );
    let nobody = is(Column::Id, Test::In(Vec::new()));
    assert_eq!(
        StockSource::cheapest(db, nobody.clone()).await.unwrap(),
        None
    );
    assert_eq!(
        FeedSource::best_rank(db, nobody.clone()).await.unwrap(),
        None
    );
    assert!(!feeds.any_listing_cached(&nobody).await.unwrap());
    let ranks = FeedSource::seller_ranks(db, live.clone(), 4).await.unwrap();
    assert!(ranks.len() == 4 && ranks.is_sorted_by(|a, b| a.1 >= b.1));
    assert_eq!(FeedSource::best_rank(db, live).await.unwrap(), ranks[0].1);
    // A listing outside the scope of the edition is absent.
    let desk = equals(Column::SellerId, "desk");
    assert!(feeds.any_listing_cached(&desk).await.unwrap());
    let desk = FeedSource::scope(db, desk, true).await.unwrap();
    assert!(!feeds.any_listing_cached(&desk).await.unwrap());
}
