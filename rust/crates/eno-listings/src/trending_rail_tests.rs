//! `oracle/trending.ts` recorded the TypeScript on the same rows: `["set", name, base row, rows]`, `["trend", exclude, [[id, digest of the
//! card]…]]`, `["cards", cards]`, `["rail", filter, order, pool, take, exclude, ids of the cards, ids of the choice]`.

use js_compat::json;
use serde_json::Map;
use sha2::{Digest, Sha256};

use super::*;
use crate::seller::tests::{Run, lines};

const PARTS: [&str; 3] = [
    include_str!("../tests/fixtures/shared-lib_core-6-trending-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-6-trending-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_core-6-trending-3.jsonl"),
];

fn digest(card: &Value) -> String {
    let digest = Sha256::digest(json::stringify(card).unwrap());
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn ids(value: &Value) -> Option<Vec<String>> {
    serde_json::from_value(value.clone()).unwrap()
}

fn filter(sent: &Value) -> ListingWhere {
    let verified = is(Column::Verified, Test::Equals(Scalar::Flag(true)));
    if let Some(slugs) = sent.pointer("/category/slug/in") {
        return ListingWhere::CategorySlug(ids(slugs).unwrap());
    }
    if sent.get("status").is_some() {
        return ListingWhere::And(vec![
            verified,
            is(Column::Status, Test::Equals(text("active"))),
        ]);
    }
    verified
}

fn order(name: &str) -> Vec<ListingOrder> {
    let lowest = |column| ListingOrder {
        column,
        descending: false,
    };
    match name {
        "trend" => TRENDING_ORDER.to_vec(),
        "price" => vec![lowest(OrderColumn::Price), lowest(OrderColumn::Id)],
        _ => vec![highest(OrderColumn::Views), highest(OrderColumn::Id)],
    }
}

/// The rows of a set as they were in the table: the base, and the cover for its number.
async fn fill(run: &mut Run, set: &Value, covers: &Value) {
    let whole = |row: &Map<String, Value>| {
        let mut all = set[2].as_object().unwrap().clone();
        all.extend(row.clone());
        if let Some(at) = all["images"].as_u64() {
            let cover = &covers[usize::try_from(at).unwrap()];
            all["images"] = format!(r#"[{cover},"https://x.example/2.jpg"]"#).into();
        }
        Value::Object(all)
    };
    let rows: Vec<Value> = set[3]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| whole(row.as_object().unwrap()))
        .collect();
    let names: Vec<String> = rows[0]
        .as_object()
        .unwrap()
        .keys()
        .map(|name| format!("\"{name}\""))
        .collect();
    let names = names.join(", ");
    run.sql(r#"DELETE FROM "Listing""#).await;
    let rows = Value::Array(rows).to_string().replace('\'', "''");
    run.sql(&format!(
        r#"INSERT INTO "Listing" ({names}) SELECT {names} FROM jsonb_populate_recordset(NULL::"Listing", '{rows}'::jsonb)"#
    ))
    .await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_rails_as_in_typescript() {
    let mut run = Run::start().await;
    let cx = run.cx(&[]);
    let mut covers = Value::Null;
    let (mut rails, mut trends) = (0, 0);
    for case in PARTS.into_iter().flat_map(lines) {
        match case[0].as_str().unwrap() {
            "people" => {
                run.all(&case[1]).await;
                covers = case[2].clone();
            }
            "set" => fill(&mut run, &case, &covers).await,
            "trend" => {
                let exclude = ids(&case[1]);
                let got = trending_rail_listings(&cx, exclude.as_deref())
                    .await
                    .unwrap();
                let got = got.as_array().unwrap().iter();
                let got: Vec<(&Value, String)> =
                    got.map(|card| (&card["id"], digest(card))).collect();
                assert_eq!(serde_json::to_value(got).unwrap(), case[2]);
                trends += 1;
            }
            "cards" => {
                let got = trending_rail_listings(&cx, None).await.unwrap();
                for (got, want) in got
                    .as_array()
                    .unwrap()
                    .iter()
                    .zip(case[1].as_array().unwrap())
                {
                    assert_eq!(
                        json::stringify(got).unwrap(),
                        json::stringify(want).unwrap()
                    );
                }
            }
            _ => {
                let r#where = filter(&case[1]);
                let order = order(case[2].as_str().unwrap());
                let [pool, take] =
                    [&case[3], &case[4]].map(|n| usize::try_from(n.as_u64().unwrap()).unwrap());
                let exclude = ids(&case[5]);
                let exclude = exclude.as_deref();
                let picked = pick_rail_ids(&cx, &r#where, &order, pool, take, exclude).await;
                assert_eq!(
                    serde_json::to_value(picked.unwrap()).unwrap(),
                    case[7],
                    "{case}"
                );
                let got = diverse_rail_listings(&cx, &r#where, &order, pool, take, exclude).await;
                let got = got.unwrap();
                let got: Vec<&Value> = got.as_array().unwrap().iter().map(|c| &c["id"]).collect();
                assert_eq!(serde_json::to_value(got).unwrap(), case[6], "{case}");
                rails += 1;
            }
        }
    }
    assert!(rails > 100 && trends == 24, "{rails} {trends}");
}
