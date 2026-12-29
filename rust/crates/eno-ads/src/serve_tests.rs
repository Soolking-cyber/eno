//! `serve.rs` and the whole offer on the rows of `oracle/db.ts`, against what the TypeScript served from the same ones.
//! `FEED_DB="$(fleetdb shared-lib_ads-4)"`: its tables are emptied. `ENO_ADS_SERVE_FULL`: the longer recording instead of the kept one.
#![allow(clippy::unwrap_used, clippy::panic)]

#[path = "../../eno-listings/src/feed_query/seed.rs"]
mod seed;

use aws_lc_rs::digest::{SHA256, digest};
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_listings::feed_query::{FeedOptions, Feeds};
use js_compat::json;

use super::*;
use crate::{offer::ad_offer, x402_config::x402_config};

fn sha(text: &str) -> String {
    let hash = digest(&SHA256, text.as_bytes());
    let hex: String = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    hex[..16].to_owned()
}

/// `Shop`s with equally many listings come in any order from TypeScript's query.
fn sorted(mut offer: Value) -> Value {
    let rows = offer["audience"][1].as_array_mut().unwrap();
    rows.sort_by_key(|row| (-row[1].as_i64().unwrap(), row[0].to_string()));
    offer
}

fn settings(of: &Value) -> Config {
    let own = of.as_object().unwrap().iter();
    let own = own.map(|(name, value)| (name.clone(), value.as_str().unwrap().to_owned()));
    let site = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
    ];
    let site = site.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Config::new(site.into_iter().chain(own))
}

async fn offer(cx: &Cx, now: DbTime) -> [Value; 2] {
    let cfg = x402_config(&|name: &str| cx.config.get(name).map(str::to_owned)).unwrap();
    let offer = ad_offer(cx, cfg.as_ref(), now).await.unwrap();
    let audience = &offer.audience;
    let by: Vec<Value> = audience
        .by_category
        .iter()
        .map(|c| json!([c.category, c.listings]))
        .collect();
    let short = json!({
        "available": offer.available, "price": offer.price, "prices": offer.prices, "status": offer.creative_ads["status"],
        "note": offer.creative_ads["note"], "bank": offer.bank_transfer["available"],
        "audience": [audience.public_listings, by, audience.running_ads],
    });
    let mut whole = json!(offer);
    whole["audience"] = Value::Null;
    [sorted(short), sha(&json::stringify(&whole).unwrap()).into()]
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_in_typescript() {
    let run = seed::Run::start().await;
    let mut admin = PgConnection::connect(&std::env::var("FEED_DB").unwrap())
        .await
        .unwrap();
    let kept = include_str!("../tests/fixtures/shared-lib_ads-4-db.jsonl");
    let full = std::env::var("ENO_ADS_SERVE_FULL").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let mut lines = full.as_deref().unwrap_or(kept).lines();
    let head = json::parse(lines.next().unwrap()).unwrap();
    let clear = r#"TRUNCATE "ListingAd", "AdCreative" CASCADE"#.to_owned();
    let rows = head["sql"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sql| sql.as_str().unwrap().to_owned());
    for sql in std::iter::once(clear).chain(rows) {
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let start = head["now"].as_i64().unwrap();
    let time = |v: &Value| DbTime::from_millis(start + v.as_i64().unwrap()).unwrap();
    let feeds = Feeds::new(&run.cx, run.edition.clone());
    let mut feed_of: HashMap<String, ListingWhere> = HashMap::new();
    let mut cx = run.cx.clone();
    let mut ads = AdServe::new(&cx);
    let (mut seen, mut wrong) = (0, Vec::new());
    for line in lines {
        let mut case = json::parse(line).unwrap();
        // What the TypeScript logged is the last of a line; its answer comes before it.
        let steps = case.as_array_mut().unwrap();
        steps.pop_if(|last| last[0].as_str().is_some_and(|op| op.starts_with("ads.")));
        let given = |i: usize| case[i].as_str().unwrap();
        let (got, want) = match given(0) {
            "env" => {
                cx.config = Arc::new(settings(&case[1]));
                ads = AdServe::new(&cx);
                continue;
            }
            "sql" => {
                let sql = AssertSqlSafe(given(1).to_owned());
                sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
                continue;
            }
            "forget" => {
                ads.invalidate();
                continue;
            }
            "state" => {
                let state = match ads.ad_event_state(given(1), time(&case[2])).await {
                    AdEventState::Running => "running",
                    AdEventState::Known => "known",
                    AdEventState::Unknown => "unknown",
                };
                (json!(state), case[3].clone())
            }
            "offer" => {
                let [short, whole] = offer(&cx, time(&case[1])).await;
                let want = json!([sorted(case[2].clone()), case[3]]);
                (json!([short, whole]), want)
            }
            "pick" => {
                let words = given(1).to_owned();
                if !feed_of.contains_key(&words) {
                    let query = Query::parse(&words);
                    let options = FeedOptions::at(DbTime::from_millis(start).unwrap());
                    let filters = feeds.build_feed_filters(None, &query, &options);
                    feed_of.insert(words.clone(), filters.await.unwrap().all());
                }
                let o = PickOpts {
                    creatives: case[4][0] == true,
                    preview: case[4][1] == true,
                };
                let chance = case[5].as_f64().unwrap();
                let (feed, now) = (&feed_of[&words], time(&case[3]));
                let picked = ads
                    .pick(feed, case[2].as_str(), now, o, || Ok(chance))
                    .await;
                let picked = picked.unwrap_or_default();
                let got = match (&picked.listing, &picked.creative) {
                    (Some(card), None) => {
                        let hash = sha(&json::stringify(card).unwrap());
                        json!({ "id": card["id"], "adId": card["adId"], "sha": hash })
                    }
                    (None, Some(_)) => json!(picked),
                    _ => Value::Null,
                };
                (got, case[6].clone())
            }
            other => panic!("{other}"),
        };
        seen += 1;
        if json::stringify(&got).unwrap() != json::stringify(&want).unwrap() {
            wrong.push(format!("{line}\n  {got}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {seen} wrong\n{}",
        wrong.len(),
        wrong[..wrong.len().min(6)].join("\n")
    );
    assert!(seen > 150, "{seen}");
}

/// A set that was read before an ad was removed is not kept after it, and chance stays inside the list.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_removal_wins_over_a_read_that_runs() {
    let run = seed::Run::start().await;
    let ads = AdServe::new(&run.cx);
    let now = DbTime::now();
    let mut admin = PgConnection::connect(&std::env::var("FEED_DB").unwrap())
        .await
        .unwrap();
    sqlx::query(r#"TRUNCATE "ListingAd" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    let mut held = admin.begin().await.unwrap();
    let lock = r#"LOCK TABLE "ListingAd" IN ACCESS EXCLUSIVE MODE"#;
    sqlx::query(lock).execute(&mut *held).await.unwrap();
    let removed = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        ads.invalidate();
        held.rollback().await.unwrap();
    };
    tokio::join!(ads.set(now), removed);
    assert!(ads.kept().set.is_none());
    ads.set(now).await;
    assert!(ads.kept().set.is_some());
    let all = ListingWhere::And(Vec::new());
    let picked = ads.pick_ad(&all, None, now, PickOpts::default());
    assert!(picked.await.listing.is_none());
}

#[test]
fn chance_is_below_one() {
    let mut most = 0.0_f64;
    for _ in 0..10_000 {
        let n = random().unwrap();
        assert!((0.0..1.0).contains(&n));
        most = most.max(n);
    }
    assert!(most > 0.99);
}
