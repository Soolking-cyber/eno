//! Against `oracle/surfaces.ts` and `oracle/db.ts`. `ENO_LIB32_FULL=<folder>` has the full recordings, unpacked. The answers of `vnd.ts` and
//! `image-loader.ts`, which belong to other units, are recorded beside each case.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;

use eno_db::{DbConfig, RoleCheck};
use eno_trust::native_push::app_image_url;
use js_compat::json::parse;
use serde_json::Value;
use tokio::sync::oneshot;

use super::*;

fn cases(name: &str, committed: &str) -> Vec<Value> {
    let text = std::env::var("ENO_LIB32_FULL").map_or_else(
        |_| committed.to_owned(),
        |dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap(),
    );
    let lines = text.split('\n').filter(|line| !line.is_empty());
    lines.map(|line| parse(line).unwrap()).collect()
}

fn row(v: &Value) -> WidgetRow {
    let maybe = |name: &str| v[name].as_str().map(str::to_owned);
    let text = |name: &str| maybe(name).unwrap_or_default();
    WidgetRow {
        id: text("id"),
        title: text("title"),
        title_vi: maybe("titleVi"),
        images: text("images"),
        price: v["price"].as_f64().unwrap(),
        currency: text("currency"),
        price_unit: maybe("priceUnit"),
        listing_type: maybe("listingType"),
        seller_id: maybe("sellerId"),
    }
}

/// Answers as `vnd.ts` did, and only what it was asked.
struct Recorded<'a>(&'a Value);

impl Recorded<'_> {
    fn answer(&self, name: &str, asked: &[Value]) -> &Value {
        let call = self.0[name].as_array().unwrap();
        let (answer, args) = call.split_last().unwrap();
        for (got, recorded) in asked.iter().zip(args) {
            let same = match (got.as_f64(), recorded.as_f64()) {
                (Some(got), Some(recorded)) => got == recorded,
                _ => got == recorded,
            };
            assert!(same, "{name} {asked:?} {args:?}");
        }
        answer
    }
}

fn word(lang: MoneyLocale) -> Value {
    json!(if lang == MoneyLocale::Vi { "vi" } else { "en" })
}

impl Money for Recorded<'_> {
    fn full(&self, price: f64, currency: &str, lang: MoneyLocale) -> String {
        let answer = self.answer("full", &[json!(price), json!(currency), word(lang)]);
        answer.as_str().unwrap().to_owned()
    }
    fn compact(&self, price: f64, lang: MoneyLocale) -> String {
        let answer = self.answer("compact", &[json!(price), word(lang)]);
        answer.as_str().unwrap().to_owned()
    }
    fn step(&self, price: f64) -> f64 {
        self.answer("step", &[json!(price)]).as_f64().unwrap()
    }
    fn compact_above(&self, pair: &CompactPair<'_>) -> f64 {
        let asked = [
            json!(pair.price),
            json!(pair.prev_price),
            json!(pair.price_unit),
        ];
        // JSON has no Infinity: null.
        let answer = self.answer("above", &asked);
        answer.as_f64().unwrap_or(f64::INFINITY)
    }
}

fn locale(v: &Value) -> MoneyLocale {
    if v == "vi" {
        MoneyLocale::Vi
    } else {
        MoneyLocale::En
    }
}

fn price_cases() -> Vec<Value> {
    let committed = include_str!("../tests/fixtures/shared-lib-32-prices.jsonl");
    cases("prices", committed)
}

#[test]
fn prices_as_typescript() {
    let cases = price_cases();
    for case in &cases {
        let got = price_text(
            &row(&case["row"]),
            locale(&case["lang"]),
            &Recorded(&case["calls"]),
        );
        assert_eq!(got, case["out"].as_str().unwrap(), "{case}");
    }
    assert!(cases.len() > 200);
}

#[test]
fn prices_with_the_real_money_texts() {
    for case in price_cases() {
        let got = card_price_text(&row(&case["row"]), locale(&case["lang"]));
        assert_eq!(got, case["out"].as_str().unwrap(), "{case}");
    }
}

fn tile_cases() -> Vec<Value> {
    let committed = include_str!("../tests/fixtures/shared-lib-32-tiles.jsonl");
    cases("tiles", committed)
}

/// The prices are all 0 there, which needs no file of another unit.
#[test]
fn tiles_as_typescript() {
    let cases = tile_cases();
    for case in &cases {
        let rows: Vec<WidgetRow> = case["rows"].as_array().unwrap().iter().map(row).collect();
        let photo = |images: &str| {
            let first = match parse(images).ok()? {
                Value::Array(list) => list.into_iter().find(Value::is_string)?,
                _ => return None,
            };
            let loaded = case["loaded"][first.as_str()?].as_str().unwrap();
            let usable = first.as_str()?.starts_with("https://cdn") || first == "/up/a";
            usable.then(|| format!("{APP_ORIGIN}{loaded}"))
        };
        let feed = widget_items(&rows, photo);
        assert_eq!(json!(feed.en), case["en"], "{case}");
        assert_eq!(json!(feed.vi), case["vi"], "{case}");
    }
    assert!(cases.len() > 20);
}

#[test]
fn tiles_with_the_real_photo_addresses() {
    let origins = eno_base::image_loader::Origins {
        public: "https://sb.example".to_owned(),
        internal: "http://kong:8000".to_owned(),
    };
    for case in tile_cases() {
        let rows: Vec<WidgetRow> = case["rows"].as_array().unwrap().iter().map(row).collect();
        let feed = widget_items(&rows, |images| {
            first_photo(images, PhotoWidth::Tile, &origins)
        });
        assert_eq!(json!(feed.vi), case["vi"], "{case}");
    }
    assert_eq!(
        app_image_url("/icons/a.png", PhotoWidth::Tile, &origins),
        None
    );
}

fn named(name: &str) -> WidgetFeed {
    let item = WidgetItem {
        id: name.to_owned(),
        title: String::new(),
        price: String::new(),
        image: String::new(),
    };
    WidgetFeed {
        en: vec![item],
        vi: Vec::new(),
    }
}

async fn settle() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

/// Requests, waits and ends of reads, one after another, on a clock that stands still.
#[tokio::test(start_paused = true)]
async fn the_memory_as_typescript() {
    let committed = include_str!("../tests/fixtures/shared-lib-32-memory.jsonl");
    let cases = cases("memory", committed);
    for case in &cases {
        let memory: Arc<Memory> = Arc::default();
        type End = oneshot::Sender<Result<WidgetFeed, DbError>>;
        let builds: Arc<Mutex<Vec<Option<End>>>> = Arc::default();
        type Answers = Mutex<Vec<(usize, Option<String>)>>;
        let answers: Arc<Answers> = Arc::default();
        let mut asked = 0;
        for event in case.as_array().unwrap() {
            let event = event.as_array().unwrap();
            match event[0].as_str().unwrap() {
                "get" => {
                    let (memory, builds) = (memory.clone(), builds.clone());
                    let (answers, n) = (answers.clone(), asked);
                    asked += 1;
                    tokio::spawn(async move {
                        let (end, ended) = oneshot::channel();
                        let start = |work| {
                            builds.lock().unwrap().push(Some(end));
                            tokio::spawn(work);
                        };
                        let read = async move { ended.await.unwrap() };
                        let feed = memory.feed(read, start).await;
                        let name = feed.map(|feed| feed.en[0].id.clone());
                        answers.lock().unwrap().push((n, name));
                    });
                }
                "wait" => {
                    settle().await;
                    let wait = Duration::from_millis(event[1].as_u64().unwrap());
                    tokio::time::advance(wait).await;
                }
                _ => {
                    let at = usize::try_from(event[1].as_u64().unwrap()).unwrap();
                    let end = builds.lock().unwrap()[at].take().unwrap();
                    let feed = event[2].as_str().map(named);
                    // Nobody listens to a read that took too long.
                    let _ = end.send(feed.ok_or_else(|| sqlx::Error::PoolTimedOut.into()));
                }
            }
            settle().await;
            let [.., built, _, answered] = event.as_slice() else {
                panic!("{case}");
            };
            assert_eq!(json!(builds.lock().unwrap().len()), *built, "{case}");
            let mut got = std::mem::take(&mut *answers.lock().unwrap());
            got.sort();
            assert_eq!(json!(got), *answered, "{event:?} of {case}");
        }
    }
    assert!(cases.len() > 100);
}

/// `ENO_LIB32_DB="$(fleetdb shared-lib-32)"`, which is emptied. The public set of the feed is here and in the recording `verified` and
/// `active`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn newest_rows_as_typescript() {
    let url = std::env::var("ENO_LIB32_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    for table in ["Conversation", "Listing", "Seller", "Category", "Profile"] {
        let sql = sqlx::AssertSqlSafe(format!(r#"DELETE FROM "{table}""#));
        sqlx::query(sql).execute(db.one_write()).await.unwrap();
    }
    let case = parse(include_str!("../tests/fixtures/shared-lib-32-db.jsonl")).unwrap();
    for table in ["Profile", "Category", "Seller", "Listing"] {
        for row in case["tables"][table].as_array().unwrap() {
            let names: Vec<String> = row.as_object().unwrap().keys().cloned().collect();
            let names = format!("\"{}\"", names.join("\", \""));
            let sql = format!(
                r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
            );
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(row.to_string())
                .execute(db.one_write())
                .await
                .unwrap();
        }
    }
    let rows = newest(&db, |sql| {
        sql.push("l.verified AND l.status = 'active'");
    })
    .await
    .unwrap();
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(json!(ids), case["newest"]);
    let stored: HashMap<&str, &Value> = case["tables"]["Listing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l["id"].as_str().unwrap(), l))
        .collect();
    for got in &rows {
        assert_eq!(*got, row(stored[got.id.as_str()]));
    }
    let photo = |images: &str| (images != "[]").then(String::new);
    let tiles = items_with(&rows, photo, |_, _| String::new());
    let tiles: Vec<&str> = tiles.vi.iter().map(|tile| tile.id.as_str()).collect();
    assert_eq!(json!(tiles), case["tiles"]);
}
