//! `oracle/night.ts` ran the TypeScript on the same rows. What belongs to other units is answered by the test on both sides.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_listings::import_screen::SkipReason;
use eno_listings::restock_screen::RestockFlag;

use super::*;
use crate::affiliate_price_refresh::tests::{apply_price_changes, apply_stock_reconcile, cx};
use crate::shop_goods::tests::{clock, load_functions};

struct Others<'a> {
    fx: &'a Value,
    db: &'a Db,
    goods: Goods,
    asked: Mutex<Vec<Value>>,
    pages: Mutex<Vec<String>>,
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().map(text).collect()
}

/// The word the recording has for "it fails".
fn said<'v>(value: &'v Value, why: &str) -> Result<&'v Value, Error> {
    if value == "throws" {
        Err(Error::Other(why.to_owned()))
    } else {
        Ok(value)
    }
}

fn broken() -> DbError {
    sqlx::Error::PoolTimedOut.into()
}

impl Others<'_> {
    /// For any other shop the statements of TypeScript stand in: the functions of the database do nothing for it.
    async fn eno_runs(&self, ids: &[String]) -> bool {
        sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE id = ANY($1) AND "sellerId" IN (SELECT shops_eno_runs()))"#,
        )
        .bind(ids)
        .fetch_one(self.db)
        .await
        .unwrap()
    }

    fn ask(&self, what: Value) {
        self.asked.lock().unwrap().push(what);
    }

    fn read(&self, campaign: &str) -> Result<NightFeed, Error> {
        let why = format!("the walk of {campaign} — {}", "é".repeat(230));
        let f = said(&self.fx["feeds"][campaign], &why)?;
        let number = |name: &str| usize::try_from(f[name].as_u64().unwrap()).unwrap();
        let rows = |name: &str| f[name].as_array().unwrap().iter();
        let price = |row: &Value| {
            let item = FeedItem {
                price: row[1].as_f64().unwrap(),
                affiliate_url: row[2].as_str().map(str::to_owned),
                name: text(&row[3]),
                url: String::new(),
            };
            (text(&row[0]), item)
        };
        let named = |row: &Value| {
            (
                text(&row[0]),
                NameUrl {
                    name: text(&row[1]),
                    url: String::new(),
                },
            )
        };
        let ids = |value: &Value| texts(value).into_iter().collect();
        Ok(NightFeed {
            prices: rows("prices").map(price).collect(),
            unpriced: rows("unpriced").map(named).collect(),
            seen_ids: ids(&f["seenIds"]),
            seen: number("seen"),
            complete: f["complete"] == true,
            dropped: number("dropped"),
            crawl: f.get("crawl").map(|c| CrawlExtra {
                new_skus: ids(&c["newSkus"]),
                sold_out_skus: ids(&c["soldOutSkus"]),
                sold_out_distrusted: usize::try_from(c["soldOutDistrusted"].as_u64().unwrap())
                    .unwrap(),
                read: c["read"].clone(),
            }),
        })
    }
}

fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids
}

impl Sources for Others<'_> {
    fn sell_stale(&self) -> BoxFuture<'_, Result<Value, Error>> {
        let stale = said(&self.fx["stale"], &"stale ".repeat(40));
        Box::pin(async move { Ok(json!({ "staleNewApple": stale? })) })
    }
    fn campaign_id<'a>(
        &'a self,
        campaign: &'a str,
        key: &'a str,
        _: i64,
    ) -> BoxFuture<'a, Result<Option<String>, Error>> {
        let id = said(
            &self.fx["ids"][campaign],
            &format!("campaigns: HTTP 500 {key}"),
        );
        Box::pin(async move { Ok(id?.as_str().map(str::to_owned)) })
    }
    fn feed<'a>(
        &'a self,
        campaign: &'a str,
        _: &'a str,
        _: &'a str,
        _: i64,
    ) -> BoxFuture<'a, Result<NightFeed, Error>> {
        Box::pin(async move { self.read(campaign) })
    }
    fn crawl<'a>(
        &'a self,
        campaign: &'a str,
        id: &'a str,
        _: i64,
        shown: &'a [String],
    ) -> BoxFuture<'a, Result<NightFeed, Error>> {
        self.ask(json!([campaign, id, sorted(shown.to_vec())]));
        Box::pin(async move { self.read(campaign) })
    }
    fn keep_used(&self, feed: &mut NightFeed) -> IndexSet<String> {
        let new = |name: &str| name.starts_with("new ");
        let priced = feed
            .prices
            .iter()
            .filter(|(_, p)| new(&p.name))
            .map(|(id, _)| id);
        let named = feed
            .unpriced
            .iter()
            .filter(|(_, p)| new(&p.name))
            .map(|(id, _)| id);
        let out: IndexSet<String> = priced.chain(named).cloned().collect();
        feed.prices.retain(|_, p| !new(&p.name));
        out
    }
    fn screen<'a>(
        &'a self,
        ids: &'a [String],
        merchant: &'a str,
    ) -> BoxFuture<'a, Result<(RestockDecision, u64), DbError>> {
        let ids = sorted(ids.to_vec());
        self.ask(json!([ids, merchant]));
        Box::pin(async move {
            if self.fx["screen"] == "throws" {
                return Err(broken());
            }
            let some = self.fx["screen"] == "some";
            let every = |rest: usize, reason: SkipReason| -> Vec<RestockFlag> {
                let hit = ids
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| some && at % 3 == rest);
                hit.map(|(_, id)| RestockFlag {
                    id: id.clone(),
                    reason,
                    rule: "r".to_owned(),
                    matched: "m".to_owned(),
                })
                .collect()
            };
            let (hide, review) = (
                every(0, SkipReason::BannedWord),
                every(1, SkipReason::AdReview),
            );
            let restock = ids
                .iter()
                .filter(|id| !hide.iter().any(|flag| flag.id == **id));
            let hidden = hide.len() as u64;
            Ok((
                RestockDecision {
                    restock: restock.cloned().collect(),
                    hide,
                    review,
                },
                hidden,
            ))
        })
    }
    fn links_to_staff<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Vec<String>, DbError>> {
        let moved = &self.fx["moved"];
        Box::pin(async move {
            if moved == "throws" {
                Err(broken())
            } else {
                Ok(texts(moved))
            }
        })
    }
    fn save_links<'a>(
        &'a self,
        links: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<u64, DbError>> {
        let mut said = links.to_vec();
        said.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
        self.ask(json!(said));
        Box::pin(async move {
            if self.fx["saved"] == "throws" && !links.is_empty() {
                Err(broken())
            } else {
                Ok(links.len() as u64)
            }
        })
    }
    fn stock<'a>(
        &'a self,
        retire: &'a [String],
        restore: &'a [String],
    ) -> BoxFuture<'a, Result<Stock, DbError>> {
        Box::pin(async move {
            if self.eno_runs(&[retire, restore].concat()).await {
                self.goods.stock(retire, restore).await
            } else if self.goods.is_rehearsal() {
                Ok(Stock::default())
            } else {
                apply_stock_reconcile(self.db, retire, restore).await
            }
        })
    }
    fn prices<'a>(&'a self, changes: &'a [PriceChange]) -> BoxFuture<'a, Result<u64, DbError>> {
        Box::pin(async move {
            let ids: Vec<String> = changes.iter().map(|change| change.id.clone()).collect();
            if self.eno_runs(&ids).await {
                self.goods.prices(changes).await
            } else if self.goods.is_rehearsal() {
                Ok(0)
            } else {
                apply_price_changes(self.db, changes).await
            }
        })
    }
    fn unowned_shops(&self) -> bool {
        true
    }
    fn refresh(&self, pages: Purge) -> BoxFuture<'_, ()> {
        let mut all = Purge::default();
        all.pattern(Pattern::Listings);
        let mut kept = self.pages.lock().unwrap();
        if pages == all {
            kept.push("/listings/[id] layout".to_owned());
        } else {
            // The list of paths is private: read out of its text form.
            let text = format!("{pages:?}");
            let paths = text.split("], patterns").next().unwrap().split('"');
            kept.extend(
                paths
                    .filter(|part| part.starts_with('/'))
                    .map(str::to_owned),
            );
        }
        Box::pin(async {})
    }
}

const SEED: [&str; 5] = [
    r#"TRUNCATE "Listing", "Seller", "Profile", "Category", "PartnerPurchaseLink" CASCADE"#,
    r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") SELECT DISTINCT (s ->> 2)::uuid, s ->> 2, now() - interval '99 hours'
         FROM jsonb_array_elements($1::jsonb -> 'sellers') s WHERE s ->> 2 IS NOT NULL"#,
    r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('c1', 'x', 'x', 'x', 'i', 'c')"#,
    r#"INSERT INTO "Seller" (id, name, "ownerId", "officialPartner") SELECT s ->> 0, s ->> 1, (s ->> 2)::uuid, (s ->> 3)::boolean
         FROM jsonb_array_elements($1::jsonb -> 'sellers') s"#,
    r#"INSERT INTO "Listing" (id, "sellerId", "externalId", price, status, condition, "affiliateUrl", "soldChannel", "updatedAt", title, description,
           location, city, images, "categoryId")
         SELECT r ->> 0, r ->> 1, r ->> 2, (r ->> 3)::float8, r ->> 4, r ->> 5, r ->> 6, r ->> 8,
                (now() AT TIME ZONE 'UTC') - (r ->> 9)::int * interval '1 hour', 't', 'd', 'l', 'c', '[]', 'c1'
         FROM jsonb_array_elements($1::jsonb -> 'rows') r"#,
];
const STAFF_LINKS: &str = r#"INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt")
    SELECT r ->> 0, r ->> 7, now() FROM jsonb_array_elements($1::jsonb -> 'rows') r WHERE r ->> 7 IS NOT NULL"#;

/// What the free text of a failed question to the database is differs; that it failed does not.
fn without_free_text(results: &mut Value) {
    for line in results.as_array_mut().into_iter().flatten() {
        let ours = ["links", "save", &broken().to_string()].map(str::to_owned);
        if line
            .get("error")
            .and_then(Value::as_str)
            .is_some_and(|error| ours.iter().any(|o| o == error))
        {
            line["error"] = json!("a failure");
        }
    }
}

fn numbers(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(numbers).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), numbers(v))).collect(),
        other => other.clone(),
    }
}

/// `ENO_SHARED_LIB_3_DB="$(fleetdb shared-lib-3)"`: a throwaway database with the site's tables, which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn nights_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("SHARED_LIB_3_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/night.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/shared-lib-3-night.jsonl");
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    load_functions(&url).await;
    let (mut lines, mut moved) = (0, 0);
    for line in full.as_deref().unwrap_or(kept).lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        for sql in SEED.into_iter().chain([STAFF_LINKS]) {
            let write = sqlx::query(sql);
            let write = if sql.contains("$1") {
                write.bind(line)
            } else {
                write
            };
            write.execute(&mut admin).await.unwrap();
        }
        let env: Vec<(String, String)> = case["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), text(v)))
            .collect();
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let cx = cx(db.clone(), "http://127.0.0.1:9", &env);
        let others = |goods| Others {
            fx: &case["fx"],
            db: &db,
            goods,
            asked: Mutex::default(),
            pages: Mutex::default(),
        };
        let source: NightSource = serde_json::from_value(case["source"].clone()).unwrap();
        // First as a rehearsal, which knows the goods as the night will leave them.
        let rehearsed = others(Goods::rehearsed(&db));
        let _ = night(&cx, &rehearsed, source).await;
        let rehearsed = rehearsed.goods.rehearse().await.unwrap();
        let others = others(Goods::of(&db));
        // Some of these writes have the clock of the database, the others this computer's.
        let start = clock(&db).await.min(DbTime::now());
        let got = night(&cx, &others, source).await;

        let pages = sorted(others.pages.into_inner().unwrap());
        let wanted = texts(&case["pages"]);
        let only = |a: &[String], b: &[String]| {
            a.iter()
                .filter(|page| !b.contains(page))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert!(
            pages == wanted,
            "only here {:?}, only there {:?}: {}",
            only(&pages, &wanted),
            only(&wanted, &pages),
            case["rows"]
        );
        let mut want: Value = serde_json::from_str(case["out"][1].as_str().unwrap()).unwrap();
        let mut body = got.body;
        without_free_text(&mut want["results"]);
        without_free_text(&mut body["results"]);
        // As text: the order of the names counts too.
        let what = &case["fx"];
        assert_eq!(
            numbers(&body).to_string(),
            numbers(&want).to_string(),
            "{} {what}",
            case["env"]
        );
        assert_eq!(json!(got.status.as_u16()), case["out"][0]);
        assert_eq!(
            json!(others.asked.into_inner().unwrap()),
            case["asked"],
            "{what}"
        );
        let left: Vec<(String, String, f64, Option<String>, bool)> =
            sqlx::query_as(r#"SELECT id, status, price, "affiliateUrl", "updatedAt" >= $1 FROM "Listing" ORDER BY id"#)
                .bind(start)
                .fetch_all(&mut admin)
                .await
                .unwrap();
        assert_eq!(numbers(&json!(left)), numbers(&case["left"]), "{what}");
        let digest: String = sqlx::query_scalar("SELECT shop_goods_digest()")
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(rehearsed.after, digest, "{what}");
        moved += usize::from(rehearsed.before != rehearsed.after);
        lines += 1;
    }
    assert!(lines > 5);
    assert!(moved > 3, "{moved}");
}
