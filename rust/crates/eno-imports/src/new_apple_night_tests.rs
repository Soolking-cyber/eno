//! Against `oracle/night.ts`, which ran the TypeScript on the same rows. The shops, the restock screen and the page refresh are answered by
//! the test on both sides. `ENO_LIB32_FULL=<folder>` has the full recordings, unpacked.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use eno_bridge::{Bridge, BridgeError};
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::import_screen::SkipReason;
use eno_listings::restock_screen::RestockFlag;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::new_apple_read::tests::{cases, page_read};
use crate::new_goods::tests::{clock, load_functions};

/// The routes run both inside `Db::run_to_end`: this compiles only while they can.
#[allow(dead_code)]
fn both_can_be_spawned(cx: Cx) {
    fn task<T>(_: impl Future<Output = T> + Send + 'static) {}
    let (other, third) = (cx.clone(), cx.clone());
    task(async move { new_apple_night(&cx, DbTime::now()).await });
    task(async move { rehearse_new_apple(&other, DbTime::now()).await });
    task(async move { sell_stale_new_apple(&third, DbTime::now()).await });
}

#[test]
fn verdicts_as_typescript() {
    let committed = include_str!("../tests/fixtures/shared-lib-32-verdicts.jsonl");
    let cases = cases("verdicts", committed);
    for case in &cases {
        let price = case["price"].as_f64().unwrap();
        let status = case["status"].as_str().unwrap();
        let page = page_read(&case["page"]);
        let got = match verdict_for(price, status, case["model"].as_str(), &page) {
            RowVerdict::Price { to, restore } => {
                json!({ "act": "price", "to": to, "restore": restore })
            }
            RowVerdict::Restore => json!({ "act": "restore" }),
            RowVerdict::Retire => json!({ "act": "retire" }),
            RowVerdict::None => json!({ "act": "none" }),
            RowVerdict::Unknown { why } => json!({ "act": "unknown", "why": why }),
        };
        let mut out = case["out"].clone();
        if let Some(to) = out.get_mut("to") {
            *to = json!(to.as_f64());
        }
        assert_eq!(got, out, "{case}");
    }
    assert!(cases.len() > 280);
}

#[test]
fn caps_as_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib-32-caps.jsonl");
    let caps: Vec<usize> = serde_json::from_str(recorded).unwrap();
    assert_eq!((0..400).map(retire_cap).collect::<Vec<_>>(), caps);
}

/// Both tests with a database empty the same one.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Recorded<'a> {
    case: &'a Value,
    goods: &'a Goods,
    /// Next refuses every refresh.
    refused: bool,
    passed: Mutex<i64>,
    asked: Mutex<Vec<Value>>,
    pages: Mutex<Vec<Purge>>,
    warned: Mutex<Vec<String>>,
}

impl World for Recorded<'_> {
    fn now_ms(&self) -> i64 {
        *self.passed.lock().unwrap()
    }
    fn pause(&self) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }
    fn read<'a>(
        &'a self,
        shop: &'a NewAppleShop,
        url: &'a str,
        sku: &'a str,
        model: &'a str,
    ) -> BoxFuture<'a, PageRead> {
        let question = json!([shop.campaign, url, sku, model]);
        self.asked.lock().unwrap().push(question);
        let page = &self.case["pages"][format!("{} {sku}", shop.campaign)];
        *self.passed.lock().unwrap() += page["takes"].as_i64().unwrap();
        Box::pin(async { page_read(&page["read"]) })
    }
    fn sell_unconfirmed(
        &self,
        before: DbTime,
    ) -> BoxFuture<'_, Result<(Vec<String>, u64), DbError>> {
        Box::pin(self.goods.sell_unconfirmed(before))
    }
    fn write_prices<'a>(
        &'a self,
        changes: &'a [PriceChange],
    ) -> BoxFuture<'a, Result<u64, DbError>> {
        for change in changes {
            assert!(change.external_id.starts_with("new:") && change.affiliate_url.is_none());
        }
        Box::pin(self.goods.prices(changes))
    }
    fn move_stock<'a>(
        &'a self,
        retire: &'a [String],
        restore: &'a [String],
    ) -> BoxFuture<'a, Result<Stock, DbError>> {
        Box::pin(self.goods.stock(retire, restore))
    }
    fn confirm<'a>(
        &'a self,
        shop: &'a NewAppleShop,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<u64, DbError>> {
        Box::pin(self.goods.confirm(shop.seller_id, ids))
    }
    fn screen<'a>(
        &'a self,
        ids: &'a [String],
        shop: &'a str,
    ) -> BoxFuture<'a, Result<(RestockDecision, u64), DbError>> {
        let mut ids = ids.to_vec();
        ids.sort();
        self.asked.lock().unwrap().push(json!([ids, shop]));
        let mut decision = RestockDecision::default();
        for (at, id) in ids.into_iter().enumerate() {
            let flag = |reason| RestockFlag {
                id: id.clone(),
                reason,
                rule: "r".to_owned(),
                matched: "m".to_owned(),
            };
            let some = self.case["screen"] == true;
            if some && at % 3 == 0 {
                decision.hide.push(flag(SkipReason::BannedWord));
                continue;
            }
            if some && at % 3 == 1 {
                decision.review.push(flag(SkipReason::AdReview));
            }
            decision.restock.push(id);
        }
        let hidden = u64::try_from(decision.hide.len()).unwrap();
        Box::pin(async move { Ok((decision, hidden)) })
    }
    fn refresh(&self, pages: Purge) -> BoxFuture<'_, Result<(), Error>> {
        self.pages.lock().unwrap().push(pages);
        let refused = self.refused;
        Box::pin(async move {
            if refused {
                return Err(BridgeError::Refused(503).into());
            }
            Ok(())
        })
    }
    fn warn(&self, text: String) {
        self.warned.lock().unwrap().push(text);
    }
}

async fn insert(db: &Db, table: &str, rows: Vec<Value>) {
    let Some(first) = rows.first() else { return };
    let names: Vec<String> = first.as_object().unwrap().keys().cloned().collect();
    let names = format!("\"{}\"", names.join("\", \""));
    let sql = format!(
        r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_recordset(NULL::"{table}", $1::jsonb)"#
    );
    let query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(json!(rows).to_string());
    query.execute(db.one_write()).await.unwrap();
}

async fn seed(db: &Db, case: &Value, now: DbTime) {
    for table in [
        "PartnerPurchaseLink",
        "Conversation",
        "Listing",
        "Seller",
        "Category",
        "Profile",
    ] {
        let sql = sqlx::AssertSqlSafe(format!(r#"DELETE FROM "{table}""#));
        sqlx::query(sql).execute(db.one_write()).await.unwrap();
    }
    let ago = |hours: i64| {
        let at = DbTime::from_millis(now.millis() - hours * 3_600_000).unwrap();
        at.to_string().trim_end_matches('Z').to_owned()
    };
    let sellers = case["sellers"].as_array().unwrap();
    let rows = case["rows"].as_array().unwrap();
    let owners = sellers.iter().filter(|s| !s[1].is_null()).enumerate();
    let owners = owners.map(
        |(at, s)| json!({ "id": s[1], "unsubscribeToken": format!("u{at}"), "updatedAt": ago(1) }),
    );
    insert(db, "Profile", owners.collect()).await;
    let category =
        json!({ "id": "c1", "name": "x", "nameVi": "x", "slug": "x", "icon": "i", "color": "c" });
    insert(db, "Category", vec![category]).await;
    let other = json!(["other", null, false]);
    let shops = sellers.iter().chain([&other]);
    let shops = shops
        .map(|s| json!({ "id": s[0], "name": s[0], "ownerId": s[1], "officialPartner": s[2] }));
    insert(db, "Seller", shops.collect()).await;
    let listings = rows.iter().map(|r| {
        json!({
            "id": r[0], "sellerId": r[1], "externalId": r[2], "price": r[3], "status": r[4], "model": r[5], "soldChannel": r[8],
            "title": r[0], "description": "d", "location": "l", "city": "c", "images": "[]", "categoryId": "c1",
            "updatedAt": ago(500),
        })
    });
    insert(db, "Listing", listings.collect()).await;
    let links = rows.iter().filter(|r| !r[6].is_null()).map(
        |r| json!({ "listingId": r[0], "url": r[6], "updatedAt": ago(r[7].as_i64().unwrap()) }),
    );
    insert(db, "PartnerPurchaseLink", links.collect()).await;
}

/// The rows as the night leaves them: id, status, price, whether the listing was written, whether its link was stamped.
type Left = (String, String, f64, bool, Option<bool>);

async fn left(db: &Db, start: DbTime) -> Vec<Left> {
    let rows = sqlx::query_as(
        r#"SELECT l.id, l.status, l.price, l."updatedAt" >= $1, p."updatedAt" >= $1
             FROM "Listing" l LEFT JOIN "PartnerPurchaseLink" p ON p."listingId" = l.id ORDER BY l.id"#,
    );
    rows.bind(start).fetch_all(db).await.unwrap()
}

fn answers<'a>(case: &'a Value, goods: &'a Goods, refused: bool) -> Recorded<'a> {
    Recorded {
        case,
        goods,
        refused,
        passed: Mutex::new(0),
        asked: Mutex::default(),
        pages: Mutex::default(),
        warned: Mutex::default(),
    }
}

/// `ENO_LIB32_DB="$(fleetdb shared-lib-32)"`, which is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn nights_as_typescript() {
    let _turn = TURN.lock().await;
    let url = std::env::var("ENO_LIB32_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    load_functions(&url).await;
    let committed = include_str!("../tests/fixtures/shared-lib-32-nights.jsonl");
    let cases = cases("nights", committed);
    let mut moved = 0;
    // Each night once more with Next down: every shop is still done, and then the job has failed.
    for (case, refused) in cases.iter().flat_map(|case| [(case, false), (case, true)]) {
        let now = DbTime::now();
        seed(&db, case, now).await;
        // First as a rehearsal: it leaves every row as it was, and knows the rows as the night will leave them.
        let untouched = left(&db, now).await;
        let rehearsed = Goods::rehearsed(&db);
        let world = answers(case, &rehearsed, false);
        let backstop = case["backstop"] == true;
        if backstop {
            sell_stale(&world, now).await.unwrap();
        } else {
            night(&db, &world, now).await.unwrap();
        }
        let rehearsed = rehearsed.rehearse().await.unwrap();
        assert_eq!(left(&db, now).await, untouched, "{case}");

        let goods = Goods::of(&db);
        let world = answers(case, &goods, refused);
        let start = clock(&db).await;
        let answer = if backstop {
            sell_stale(&world, now).await
        } else {
            night(&db, &world, now).await
        };
        if refused && !case["refreshed"].as_array().unwrap().is_empty() {
            let error = answer.unwrap_err();
            assert!(
                matches!(error, Error::Bridge(BridgeError::Refused(503))),
                "{error}"
            );
        } else {
            let body = answer.unwrap();
            let status = if backstop || body["ok"] == true {
                200
            } else {
                502
            };
            // As text: the order of the keys counts.
            let body = js_compat::json::stringify(&body).unwrap();
            assert_eq!(json!([status, body]), case["out"], "{case}");
        }
        assert_eq!(json!(*world.asked.lock().unwrap()), case["asked"], "{case}");
        assert_eq!(
            json!(*world.warned.lock().unwrap()),
            case["warned"],
            "{case}"
        );

        let mut expected = Purge::default();
        for page in case["refreshed"].as_array().unwrap() {
            expected.path(page.as_str().unwrap());
        }
        let paths = |pages: &Purge| -> Vec<String> {
            let text = format!("{pages:?}");
            let paths = text.split("paths: [").nth(1).unwrap();
            let paths = paths.split(']').next().unwrap().split(", ");
            paths.map(str::to_owned).collect()
        };
        let mut got: Vec<String> = world.pages.lock().unwrap().iter().flat_map(paths).collect();
        got.sort();
        got.dedup();
        let mut expected = paths(&expected);
        expected.sort();
        got.retain(|path| !path.is_empty());
        expected.retain(|path| !path.is_empty());
        assert_eq!(got, expected, "{case}");

        let recorded: Vec<Left> = case["left"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| serde_json::from_value(row.clone()).unwrap())
            .collect();
        assert_eq!(left(&db, start).await, recorded, "{case}");
        let digest: String = sqlx::query_scalar("SELECT new_goods_digest()")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(rehearsed.after, digest, "{case}");
        moved += usize::from(rehearsed.before != rehearsed.after);
    }
    assert!(cases.len() > 10);
    assert!(moved > 10, "{moved}");
}

/// Twenty active rows, whose pages take 100 seconds each and then cannot be read: after four of them the time is up. TypeScript says
/// `ok` here, as four of twenty are few.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_shop_that_hangs_is_no_good_night() {
    let _turn = TURN.lock().await;
    let url = std::env::var("ENO_LIB32_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    load_functions(&url).await;
    let shop = &NEW_APPLE_SHOPS[1];
    let mut pages = serde_json::Map::new();
    let mut rows = Vec::new();
    for n in 0..20 {
        let link = "https://go.isclix.com/deep_link/1/2?url=https%3A%2F%2Fcellphones.com.vn%2Fp";
        let model = "iPhone 18 Pro Max";
        rows.push(json!([
            format!("h{n:02}"),
            shop.seller_id,
            format!("new:{n}"),
            40_990_000,
            "active",
            model,
            link,
            1,
            null
        ]));
        let page = json!({ "takes": 100_000, "read": { "kind": "unknown", "why": "timeout" } });
        pages.insert(format!("{} {n}", shop.campaign), page);
    }
    let owned = eno_base::eno_run_partners::ENO_RUN_PARTNERS
        .iter()
        .filter(|pair| {
            NEW_APPLE_SHOPS
                .iter()
                .any(|shop| shop.seller_id == pair.seller_id)
        });
    let sellers: Vec<Value> = owned
        .map(|pair| json!([pair.seller_id, pair.owner_profile_id, true]))
        .collect();
    let case = json!({ "sellers": sellers, "rows": rows, "pages": pages });
    let now = DbTime::now();
    seed(&db, &case, now).await;
    let goods = Goods::of(&db);
    let said = night(&db, &answers(&case, &goods, false), now)
        .await
        .unwrap();
    let hung = &said["results"][1];
    assert_eq!(
        (&hung["unknown"], &hung["budgetSkipped"]),
        (&json!(4), &json!(16)),
        "{said}"
    );
    assert_eq!(
        (&said["ok"], &hung["trusted"]),
        (&json!(false), &json!(false)),
        "{said}"
    );
}

/// `Bridge::refresh` would only log it: these rows do not change again, so no later night refreshes their pages (decision 47).
#[tokio::test]
async fn a_refresh_that_next_refuses_is_an_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = [0; 4096];
            let _ = stream.read(&mut got).await;
            let answer = "HTTP/1.1 400 X\r\ncontent-length: 0\r\n\r\n";
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    let nowhere = DbConfig::new("postgres://nobody@127.0.0.1:1/none").unwrap();
    let cx = Cx {
        db: Db::open(&nowhere).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(&base, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Config::default().into(),
    };
    let goods = &Goods::of(&cx.db);
    let done = Live { cx: &cx, goods }
        .refresh(pages_of(&["a".to_owned()]))
        .await;
    assert!(matches!(
        done,
        Err(Error::Bridge(BridgeError::Refused(400)))
    ));
}
