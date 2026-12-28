#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::VecDeque;
use std::sync::Mutex;

use eno_base::types::ListingCategory;
use serde::Deserialize;
use serde_json::{Value, json};

use super::*;
use crate::serialize::CardSellerRow;

/// What `oracle/related.ts` scripted for one call.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Script {
    picks: VecDeque<Option<Vec<String>>>,
    gone: Vec<String>,
    cards_fail: bool,
    scope_fails: bool,
}

struct Source {
    script: Mutex<Script>,
    calls: Mutex<Vec<Value>>,
}

/// Prisma's words for the filters of this file.
fn prisma(where_: &ListingWhere) -> Value {
    let one = |value: &Scalar| match value {
        Scalar::Flag(flag) => json!(flag),
        Scalar::Text(text) => json!(text),
        other => panic!("{other:?}"),
    };
    let list = |values: &[Scalar]| values.iter().map(one).collect::<Vec<_>>();
    match where_ {
        // The filter of the live rows is one object in TypeScript.
        ListingWhere::And(all) if matches!(all[..], [_, _, ListingWhere::CategorySlug(_)]) => {
            let mut live = json!({});
            for part in all {
                let part = prisma(part);
                live.as_object_mut()
                    .unwrap()
                    .extend(part.as_object().unwrap().clone());
            }
            live
        }
        ListingWhere::And(all) => json!({ "AND": all.iter().map(prisma).collect::<Vec<_>>() }),
        ListingWhere::CategorySlug(slugs) => {
            assert_eq!(slugs.len(), 1);
            json!({ "category": { "slug": slugs[0] } })
        }
        ListingWhere::Is(column, test) => {
            let column = match column {
                Column::Verified => "verified",
                Column::Status => "status",
                Column::SellerId => "sellerId",
                Column::SubcategorySlug => "subcategorySlug",
                Column::Id => "id",
                other => panic!("{other:?}"),
            };
            let test = match test {
                Test::Equals(value) => one(value),
                Test::In(values) => json!({ "in": list(values) }),
                Test::NotIn(values) => json!({ "notIn": list(values) }),
                other => panic!("{other:?}"),
            };
            json!({ column: test })
        }
        other => panic!("{other:?}"),
    }
}

fn card(id: &str) -> CardRow {
    let at = DbTime::from_millis(0).unwrap();
    CardRow {
        seller_id: "s".to_owned(),
        id: id.to_owned(),
        title: "t".to_owned(),
        title_vi: None,
        price: 1.0,
        price_unit: "VND".to_owned(),
        currency: "₫".to_owned(),
        negotiable: false,
        previous_price: None,
        price_drop_at: None,
        urgent_until: None,
        location: "x".to_owned(),
        district: None,
        city: "y".to_owned(),
        lat: None,
        lng: None,
        images: "[]".to_owned(),
        video: None,
        building_key: None,
        subcategory_slug: None,
        brand_slug: None,
        model: None,
        condition: None,
        market_position: None,
        verified: true,
        posted_at: at,
        saved_count: 0,
        contact_count: 0,
        created_at: at,
        affiliate_url: None,
        listing_type: "sell".to_owned(),
        attributes: None,
        identity_mark_notice: None,
        facet_tokens: None,
        area_m2: None,
        category: ListingCategory {
            id: "c".to_owned(),
            name: format!("N-{id}"),
            name_vi: format!("V-{id}"),
            slug: "s".to_owned(),
            icon: "i".to_owned(),
            color: "sky".to_owned(),
        },
        seller: CardSellerRow {
            trust_score: 0,
            official_partner: false,
            owner_id: None,
            owner_account_type: None,
        },
    }
}

#[derive(Debug, PartialEq)]
struct Down(&'static str);

impl From<BadImages> for Down {
    fn from(_: BadImages) -> Self {
        Self("images")
    }
}

impl Display for Down {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl RailSource for Source {
    type Error = Down;

    fn scope(&self, where_: ListingWhere) -> BoxFuture<'_, Result<ListingWhere, Down>> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(json!(["scope", prisma(&where_)]));
        let fails = self.script.lock().unwrap().scope_fails;
        let desk = is(
            Column::SellerId,
            Test::NotIn(vec![Scalar::Text("desk".to_owned())]),
        );
        let scoped = ListingWhere::And(vec![where_, desk]);
        Box::pin(async move {
            if fails {
                Err(Down("scope"))
            } else {
                Ok(scoped)
            }
        })
    }

    fn pick<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, Down>> {
        let options = json!({ "pool": pool, "take": take, "excludeIds": exclude });
        let mut calls = self.calls.lock().unwrap();
        calls.push(json!(["pick", prisma(&scoped), "trending", options]));
        let picked = self.script.lock().unwrap().picks.pop_front().unwrap();
        Box::pin(async move { picked.ok_or(Down("pick")) })
    }

    fn cards(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Vec<CardRow>, Down>> {
        let filter = prisma(&where_);
        let ids: Vec<String> =
            serde_json::from_value(filter["AND"][1]["id"]["in"].clone()).unwrap();
        self.calls
            .lock()
            .unwrap()
            .push(json!(["cards", filter, "card"]));
        let script = self.script.lock().unwrap();
        let found = ids.iter().rev().filter(|id| !script.gone.contains(id));
        let found = if script.cards_fail {
            Err(Down("cards"))
        } else {
            Ok(found.map(|id| card(id)).collect())
        };
        Box::pin(async move { found })
    }
}

type Row = (String, Option<String>, Option<String>);
type Case = (
    (Vec<Row>, Option<String>, Option<String>, Vec<String>),
    Script,
    Vec<Value>,
    Vec<String>,
    Value,
);

/// The rails of the TypeScript: every read with its filter, and the answer. `RELATED_FULL`: the path of the whole recording, unpacked.
#[tokio::test]
async fn the_rails_of_the_typescript() {
    let recorded = match std::env::var("RELATED_FULL") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("../tests/fixtures/shared-lib_core-5-related.jsonl").to_owned(),
    };
    let mut lines = recorded.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let ours = json!({ "max": RELATED_MAX_TOTAL, "min": RELATED_MIN, "ms": RELATED_DEADLINE.as_millis() as u64, "widen": WIDEN_TO_CATEGORY });
    assert_eq!(head["consts"], ours);
    let wants: Vec<(i64, Option<String>, i64, bool)> =
        serde_json::from_value(head["wants"].clone()).unwrap();
    assert!(wants.iter().filter(|case| case.3).count() > 3);
    for (offset, q, total, expected) in wants {
        let got = wants_related_rail(offset, q.as_deref(), total);
        assert_eq!(got, expected, "{offset} {q:?} {total}");
    }
    let now = DbTime::from_millis(0).unwrap();
    let (mut rails, mut fallbacks) = (0, 0);
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        let ((rows, category, subcategory, hidden), script, calls, logs, expected) = case;
        let rows: Vec<AnswerRow<'_>> = rows
            .iter()
            .map(|(id, category, subcategory)| AnswerRow {
                id,
                category_slug: category.as_deref(),
                subcategory_slug: subcategory.as_deref(),
            })
            .collect();
        let source = Source {
            script: Mutex::new(script),
            calls: Mutex::default(),
        };
        let (category, subcategory) = (category.as_deref(), subcategory.as_deref());
        let got = related_rail(&source, &rows, category, subcategory, &hidden, now).await;
        let got = match got {
            Ok(rail) => {
                let mut rail = serde_json::to_value(rail).unwrap();
                if let Some(cards) = rail.get_mut("listings").and_then(Value::as_array_mut) {
                    for card in cards {
                        *card = card["id"].clone();
                    }
                    rails += 1;
                }
                rail
            }
            Err(Down(error)) => json!({ "error": error }),
        };
        // As text: the order of the keys counts.
        assert_eq!(got.to_string(), expected.to_string(), "{line}");
        assert_eq!(source.calls.into_inner().unwrap(), calls, "{line}");
        fallbacks += logs.len();
    }
    assert!(rails > 10 && fallbacks > 5, "{rails} {fallbacks}");
}

#[tokio::test]
async fn the_answer_does_not_wait_past_the_deadline() {
    let (go, gate) = tokio::sync::oneshot::channel::<()>();
    let (done, seen) = tokio::sync::oneshot::channel();
    let slow = async {
        gate.await.unwrap();
        done.send("to its end").unwrap();
        Ok::<_, &str>("rail")
    };
    let answer = within_deadline(slow, Duration::from_millis(20), Ok("none")).await;
    assert_eq!(answer, Ok("none"));
    go.send(()).unwrap();
    assert_eq!(seen.await, Ok("to its end"));
    let quick = async { Err::<&str, _>("down") };
    let answer = within_deadline(quick, Duration::from_secs(20), Ok("none")).await;
    assert_eq!(answer, Err("down"));
}
