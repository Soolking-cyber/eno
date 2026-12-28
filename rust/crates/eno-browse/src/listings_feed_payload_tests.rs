//! Against `tests/fixtures/feed-payload-*`: `buildFeedPayload` on a real database, recorded by
//! `w/shared-app_api_listings-1/oracle/payload.ts`. Vertex and the ads were stand-ins there too.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

#[path = "../../eno-listings/src/feed_query/seed.rs"]
mod seed;

use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

use eno_base::listing_where::{Column, ListingOrder, OrderColumn, Scalar, Test};
use eno_core::vertex_search::SearchFilters;
use eno_listings::feed_diversity::{RailOptions, crowding_sellers, diversify_rail};
use js_compat::json;
use serde_json::json;

use super::*;
use seed::Run;

/// `NOW` of `oracle/common.ts`.
const NOW: i64 = 1_798_357_041_500;

/// ⚠️ Remove this module when `eno_ads::serve` (shared:lib/ads#4) has its bodies.
pub(super) mod stand_in {
    use super::super::{FeedCard, Query};

    pub(in super::super) fn ad_eligible_request(q: &Query, offset: i64, histogram: bool) -> bool {
        let has = |name| q.get(name).is_some_and(|v| !v.is_empty());
        offset == 0
            && !histogram
            && q.get("ads") != Some("0")
            && !has("seller")
            && !has("ids")
            && q.get("featured") != Some("true")
    }

    pub(in super::super) fn with_ad(rows: Vec<FeedCard>, ad: Option<FeedCard>) -> Vec<FeedCard> {
        let Some(ad) = ad else { return rows };
        let id = ad.id().to_owned();
        let others = rows.into_iter().filter(|row| row.id() != id);
        [ad].into_iter().chain(others).collect()
    }
}

/// `None`: Vertex is not configured.
#[derive(Clone, Default)]
struct Ranked(Arc<Mutex<Option<Vec<String>>>>);

impl Engine for Ranked {
    fn configured(&self) -> bool {
        self.0.lock().unwrap().is_some()
    }

    fn charge(&self) -> BoxFuture<'_, bool> {
        Box::pin(async { true })
    }

    fn search(&self, _: String, _: SearchFilters) -> BoxFuture<'static, Option<Vec<String>>> {
        let ids = self.0.lock().unwrap().clone();
        Box::pin(async { ids })
    }
}

/// `pickRailIds` and `pickAd` until their units have them.
struct Others {
    listings: ListingDb,
    sponsor: Mutex<Value>,
    asked: Mutex<Value>,
}

impl Neighbours for Others {
    fn rail_ids<'a>(
        &'a self,
        scoped: ListingWhere,
        pool: i64,
        take: usize,
        exclude: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async move {
            let pool = usize::try_from(pool).unwrap();
            let order =
                [OrderColumn::RankScore, OrderColumn::Views, OrderColumn::Id].map(|column| {
                    ListingOrder {
                        column,
                        descending: true,
                    }
                });
            let usable = |rows: &[CardRow]| -> Vec<SerializedListingCard> {
                let rows = rows.iter().filter(|row| !exclude.contains(&row.id));
                rows.map(|row| serialize_listing_card(row, DbTime::now()).unwrap())
                    .collect()
            };
            let narrow = self.listings.card_page(scoped.clone(), &order, 0, pool);
            let narrow = narrow.await?;
            let mut rows = usable(&narrow);
            let crowding = if narrow.len() == pool {
                crowding_sellers(&rows, take, 2)
            } else {
                Vec::new()
            };
            let fill_capped = !crowding.is_empty();
            if fill_capped {
                let others = crowding.into_iter().map(Scalar::Text).collect();
                let others = ListingWhere::Is(Column::SellerId, Test::NotIn(others));
                let more = ListingWhere::And(vec![scoped, others]);
                let mut more = self.listings.card_page(more, &order, 0, pool).await?;
                let have: HashSet<&str> = narrow.iter().map(|row| row.id.as_str()).collect();
                more.retain(|row| !have.contains(row.id.as_str()));
                rows.extend(usable(&more));
            }
            let options = RailOptions {
                fill_capped,
                ..RailOptions::new(take)
            };
            let rail = diversify_rail(rows, options).into_iter();
            Ok(rail.map(|card| card.id).collect())
        })
    }

    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        lang: Option<&'a str>,
        now: DbTime,
        creatives: bool,
        preview: bool,
    ) -> BoxFuture<'a, AdPick> {
        assert_eq!(now.millis(), NOW);
        *self.asked.lock().unwrap() = json!([lang, creatives, preview]);
        let sponsor = self.sponsor.lock().unwrap().clone();
        let card = json!({ "id": sponsor, "title": "Ad", "isSponsored": true, "adId": "a1" });
        Box::pin(async move {
            AdPick {
                listing: (!sponsor.is_null()).then_some(card),
                creative: creatives.then(|| json!({ "adId": "a2" })),
            }
        })
    }
}

/// As `oracle/payload.ts` shortens an answer.
fn short(body: &mut Value, whole_facets: bool) {
    let cards = body.get_mut("listings").and_then(Value::as_array_mut);
    for card in cards.into_iter().flatten().skip(2) {
        *card = json!([card["id"], card["matchClass"]]);
    }
    if let Some(related) = body.get_mut("related") {
        for card in related["listings"].as_array_mut().unwrap()[1..].iter_mut() {
            *card = card["id"].take();
        }
    }
    if !whole_facets && let Some(facets) = body.get_mut("facets") {
        let sorted: BTreeMap<String, Value> = serde_json::from_value(facets.take()).unwrap();
        *facets = json!(sorted.keys().collect::<Vec<_>>());
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers() {
    let run = Run::start().await;
    let feeds = Feeds::new(&run.cx, run.edition.clone());
    let engine = Ranked::default();
    let others = Arc::new(Others {
        listings: feeds.listings().clone(),
        sponsor: Mutex::default(),
        asked: Mutex::default(),
    });
    let payloads = FeedPayloads::with_engine(feeds, others.clone(), engine.clone());
    let recorded = [
        include_str!("../tests/fixtures/feed-payload-1.jsonl"),
        include_str!("../tests/fixtures/feed-payload-2.jsonl"),
        include_str!("../tests/fixtures/feed-payload-3.jsonl"),
        include_str!("../tests/fixtures/feed-payload-4.jsonl"),
    ];
    let now = DbTime::from_millis(NOW).unwrap();
    let (mut count, mut rails) = (0, 0);
    let mut wrong = Vec::new();
    for line in recorded.iter().flat_map(|text| text.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let text = case[0].as_str().unwrap();
        *engine.0.lock().unwrap() = serde_json::from_value(case[2].clone()).unwrap();
        *others.sponsor.lock().unwrap() = case[3].clone();
        *others.asked.lock().unwrap() = Value::Null;
        let o = PayloadOptions {
            no_ai: case[1][0] == true,
            ads: case[1][1] == true,
            no_commission: case[1][2] == true,
        };
        let memo = RequestMemo::new();
        let p = Query::parse(text);
        let got = payloads.payload_at(&memo, &p, o, now);
        let got = got.await.unwrap();
        // As JavaScript prints the numbers.
        let body = json::stringify(&got.body).unwrap();
        let mut body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["total"], got.body.total(), "{text}");
        short(&mut body, count % 4 == 0);
        let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
        if got.cache_control != case[5]
            || *others.asked.lock().unwrap() != case[4]
            || keys(&body) != keys(&case[6])
        {
            wrong.push(format!("{text}: {} {:?}", got.cache_control, keys(&body)));
        }
        for (key, want) in case[6].as_object().unwrap() {
            if body[key] != *want {
                wrong.push(format!("{text} {key}\n  {}\n  {want}", body[key]));
            }
        }
        rails += usize::from(body.get("related").is_some());
        count += 1;
    }
    let shown: String = wrong.join("\n").chars().take(9000).collect();
    assert!(wrong.is_empty(), "{} wrong\n{shown}", wrong.len());
    assert_eq!((count, rails), (81, 8));
}
