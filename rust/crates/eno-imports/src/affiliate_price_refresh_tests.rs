//! Every expected value here was written by the TypeScript.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    Db, DbConfig, DbError, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::{Fetch, HangUp};
use eno_trust::licence_stamp::licence_cleared_sql;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// A context whose calls reach this computer only. The database is asked nothing.
pub(crate) fn cx(db: Db, api: &str, config: &[(&str, &str)]) -> Cx {
    let config = config
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    Cx {
        db,
        fetch: Fetch::inside(HangUp::Fails, &[api]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

fn no_database() -> Db {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    Db::open(&config.role_check(RoleCheck::Off)).unwrap()
}

const CHUNK: usize = 500;

/// Gone from the shop: sold. Back in it: on sale again, unless it was marked sold by hand or waits for the licence check.
pub(crate) async fn apply_stock_reconcile(
    db: &Db,
    retire: &[String],
    restore: &[String],
) -> Result<Stock, DbError> {
    let mut stock = Stock::default();
    for ids in retire.chunks(CHUNK) {
        let done = sqlx::query(
            r#"UPDATE "Listing" SET status = 'sold', "updatedAt" = $2 WHERE id = ANY($1) AND status = 'active'"#,
        )
        .bind(ids)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        stock.retired += done.rows_affected();
    }
    if restore.is_empty() {
        return Ok(stock);
    }
    let cleared = licence_cleared_sql("")
        .map_err(|error| DbError::from(sqlx::Error::Protocol(error.to_string())))?;
    let back = format!(
        r#"UPDATE "Listing" SET status = 'active', "updatedAt" = $2
            WHERE id = ANY($1) AND status = 'sold' AND "soldChannel" IS NULL AND "soldAt" IS NULL AND {cleared}"#
    );
    for ids in restore.chunks(CHUNK) {
        // Fixed text: nothing from outside stands in it.
        let done = sqlx::query(AssertSqlSafe(back.as_str()))
            .bind(ids)
            .bind(DbTime::now())
            .execute(db.one_write())
            .await?;
        stock.restored += done.rows_affected();
    }
    Ok(stock)
}

/// How many rows were written.
pub(crate) async fn apply_price_changes(db: &Db, changes: &[PriceChange]) -> Result<u64, DbError> {
    let mut written = 0;
    for chunk in changes.chunks(CHUNK) {
        let ids: Vec<&str> = chunk.iter().map(|change| change.id.as_str()).collect();
        let prices: Vec<f64> = chunk.iter().map(|change| change.to).collect();
        let links: Vec<Option<&str>> = chunk
            .iter()
            .map(|change| change.affiliate_url.as_deref())
            .collect();
        let done = sqlx::query(
            r#"UPDATE "Listing" AS l SET price = v.price, "affiliateUrl" = COALESCE(v.aff, l."affiliateUrl"), "updatedAt" = $4
                 FROM unnest($1::text[], $2::double precision[], $3::text[]) AS v(id, price, aff)
                WHERE l.id = v.id AND l.status IN ('active', 'sold')"#,
        )
        .bind(ids)
        .bind(prices)
        .bind(links)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        written += done.rows_affected();
    }
    Ok(written)
}

type Script = Arc<Mutex<Vec<Value>>>;

/// Answers with the script's pages, one a call. Keeps what was asked.
async fn shop() -> (String, Script, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (script, asked) = (Script::default(), Arc::new(Mutex::new(Vec::new())));
    let (pages, kept) = (script.clone(), asked.clone());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = vec![0; 65536];
            let size = stream.read(&mut got).await.unwrap();
            let got = String::from_utf8_lossy(&got[..size]).into_owned();
            let path = got.split(' ').nth(1).unwrap().to_owned();
            let key = got.lines().find_map(|l| l.strip_prefix("authorization: "));
            kept.lock()
                .unwrap()
                .push(format!("{path} {}", key.unwrap()));
            let page = {
                let mut pages = pages.lock().unwrap();
                if pages.is_empty() {
                    json!([200, {}])
                } else {
                    pages.remove(0)
                }
            };
            let body = match &page[1] {
                Value::String(text) => text.clone(),
                body => body.to_string(),
            };
            let answer = format!(
                "HTTP/1.1 {} x\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                page[0],
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (base, script, asked)
}

fn feed(rows: &Value) -> IndexMap<String, FeedItem> {
    let rows = rows.as_array().unwrap().iter();
    rows.map(|row| {
        let item = FeedItem {
            price: row[1]["price"].as_f64().unwrap(),
            affiliate_url: row[1]["affiliateUrl"].as_str().map(str::to_owned),
            name: String::new(),
            url: String::new(),
        };
        (row[0].as_str().unwrap().to_owned(), item)
    })
    .collect()
}

fn diff(a: &Value) -> Value {
    let owned = |v: &Value| v.as_str().map(str::to_owned);
    let existing: Vec<ExistingListing> = a["existing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| ExistingListing {
            id: owned(&l["id"]).unwrap(),
            external_id: owned(&l["externalId"]),
            price: l["price"].as_f64().unwrap(),
            affiliate_url: owned(&l["affiliateUrl"]),
        })
        .collect();
    let seen = a["seen"]
        .as_array()
        .map(|ids| ids.iter().filter_map(owned).collect::<IndexSet<_>>());
    let d = diff_prices(&existing, &feed(&a["feed"]), seen.as_ref());
    let changes = d.changes.iter().map(|c| json!({ "id": c.id, "externalId": c.external_id, "from": c.from, "to": c.to, "affiliateUrl": c.affiliate_url }));
    json!({ "changes": changes.collect::<Vec<_>>(), "unchanged": d.unchanged, "missingFromFeed": d.missing_from_feed, "missingIds": d.missing_ids, "presentIds": d.present_ids })
}

fn read(feed: &FeedPrices) -> Value {
    let prices = feed.prices.iter().map(|(id, p)| json!([id, { "price": p.price, "affiliateUrl": p.affiliate_url, "name": p.name, "url": p.url }]));
    let unpriced = feed
        .unpriced
        .iter()
        .map(|(id, p)| json!([id, { "name": p.name, "url": p.url }]));
    json!({
        "prices": prices.collect::<Vec<_>>(), "unpriced": unpriced.collect::<Vec<_>>(), "seenIds": feed.seen_ids,
        "seen": feed.seen, "complete": feed.complete, "total": feed.total, "dropped": feed.dropped,
    })
}

/// `1` and `1.0` are one number in JavaScript.
fn plain(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(plain).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), plain(v))).collect(),
        other => other.clone(),
    }
}

#[tokio::test]
async fn as_typescript() {
    let full = std::env::var("SHARED_LIB_3_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/prices.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-3-prices.jsonl");
    let (api, script, asked) = shop().await;
    let cx = cx(no_database(), &api, &[]);
    let shop = |second_ms| AccessTrade {
        cx: &cx,
        key: "k",
        deadline: None,
        api: api.clone(),
        second_ms,
    };
    let failed = |error: Error| json!({ "error": error.to_string() });
    let mut kinds = std::collections::BTreeMap::new();
    for line in full.as_deref().unwrap_or(kept).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (a, out, kind) = (&case["a"], &case["out"], case["f"].as_str().unwrap());
        *kinds.entry(kind.to_owned()).or_insert(0) += 1;
        let got = match kind {
            "merchant" => json!(merchant_name_for(a.as_str().unwrap())),
            "campaigns" => json!(campaigns_from_env(a.as_str())),
            "repair" => json!(repair_aff_link(a.as_str(), "4751584435713464237")),
            "price" => json!(feed_price(a)),
            "diff" => diff(a),
            "feed" => {
                asked.lock().unwrap().clear();
                *script.lock().unwrap() = a.as_array().unwrap().clone();
                let start = std::time::Instant::now();
                let got = shop(10.0).fetch_feed_prices("điện thoại&x", "777").await;
                let waited = start.elapsed().as_secs_f64() * 100_000.0;
                let waits = out["waits"].as_array().unwrap();
                assert!(
                    waited >= waits.iter().filter_map(Value::as_f64).sum(),
                    "{case}"
                );
                json!({ "out": got.map_or_else(failed, |feed| read(&feed)), "asked": *asked.lock().unwrap(), "waits": waits })
            }
            // A number stays one in TypeScript, which only writes it into an address.
            "campaign" => {
                *script.lock().unwrap() = vec![a[0].clone()];
                let got = shop(1.0).campaign_id_for(a[1].as_str().unwrap()).await;
                got.map_or_else(failed, |id| json!(id))
            }
            _ => panic!("{kind}"),
        };
        let out = if kind == "campaign" && out.is_number() {
            json!(out.to_string())
        } else {
            out.clone()
        };
        assert_eq!(plain(&got), plain(&out), "{case}");
    }
    assert_eq!(kinds.len(), 7, "{kinds:?}");
}

#[tokio::test]
async fn no_call_begins_after_the_deadline() {
    let (api, script, asked) = shop().await;
    let cx = cx(no_database(), &api, &[]);
    let shop = |deadline| AccessTrade {
        cx: &cx,
        key: "k",
        deadline: Some(deadline),
        api: api.clone(),
        second_ms: 1000.0,
    };
    let error = shop(1).fetch_feed_prices("a", "1").await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "AccessTrade: out of time before /v1/datafeeds"
    );
    assert!(asked.lock().unwrap().is_empty());
    // Not enough time left for the wait: the refusal is the answer, at once.
    *script.lock().unwrap() = vec![json!([429, { "retry_after": 30 }])];
    let soon = DbTime::now().millis() + 5_000;
    let error = shop(soon).fetch_feed_prices("a", "1").await.unwrap_err();
    assert_eq!(error.to_string(), "datafeeds page 1: HTTP 429");
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// A listing of a checked aisle comes back only with its stamp. To retire one needs none.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_restore_keeps_to_the_licence_check() {
    let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let aisle = eno_base::taxonomy::LICENCE_CHECK_SUBCATEGORIES[0];
    let stamp = format!("{}x", eno_trust::licence_stamp::LICENCE_STAMP_PREFIX);
    let rows: [(&str, &str, Option<&str>, Option<&str>); 5] = [
        ("free", "sold", None, None),
        ("other", "sold", Some("phones"), None),
        ("held", "sold", Some(aisle), None),
        ("stamped", "sold", Some(aisle), Some(&stamp)),
        ("on", "active", Some(aisle), None),
    ];
    for sql in [
        r#"TRUNCATE "Listing", "Seller", "Category" CASCADE"#,
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('c1', 'x', 'x', 'x', 'i', 'c')"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('s', 's')"#,
    ] {
        sqlx::query(sql).execute(&mut admin).await.unwrap();
    }
    for (id, status, sub, method) in rows {
        sqlx::query(
            r#"INSERT INTO "Listing" (id, "sellerId", price, status, condition, "updatedAt", title, description, location, city, images,
                                      "categoryId", "subcategorySlug", "verificationMethod")
               VALUES ($1, 's', 1, $2, 'new', now(), 't', 'd', 'l', 'c', '[]', 'c1', $3, $4)"#,
        )
        .bind(id)
        .bind(status)
        .bind(sub)
        .bind(method)
        .execute(&mut admin)
        .await
        .unwrap();
    }
    let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
    let back = ids(&["free", "other", "held", "stamped"]);
    let done = apply_stock_reconcile(&db, &ids(&["on"]), &back).await;
    let want = Stock {
        retired: 1,
        restored: 3,
    };
    assert_eq!(done.unwrap(), want);
    let sold: Vec<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Listing" WHERE status = 'sold' ORDER BY id"#)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(sold, ["held", "on"]);
}
