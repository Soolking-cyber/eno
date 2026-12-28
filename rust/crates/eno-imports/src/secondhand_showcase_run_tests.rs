//! Expected values come from running the TypeScript: `fleet` oracle `run.ts` (the run, on a real Postgres) and `helpers.ts`.
//! The classifiers of other units answer as they answered there.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering::SeqCst};

struct Table {
    answers: serde_json::Map<String, Value>,
    licence: String,
}

fn verdict_from(v: &Value) -> Verdict {
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    let reason = text("reason").unwrap_or_default();
    match v["state"].as_str() {
        Some("available") => Verdict::Available {
            reason,
            price: v.get("price").and_then(Value::as_f64),
            name: text("name"),
            moved_to: text("movedTo"),
        },
        Some("unavailable") => Verdict::Unavailable {
            reason,
            name: text("name"),
        },
        _ => Verdict::Unknown {
            reason,
            blocked: v["blocked"] == Value::Bool(true),
            follow_up: text("followUp"),
        },
    }
}

impl Table {
    fn get(&self, key: &[&str]) -> &Value {
        let key = key.join("\u{1}");
        self.answers
            .get(&key)
            .unwrap_or_else(|| panic!("TypeScript never asked: {key:?}"))
    }
}

fn js(n: f64) -> String {
    number::to_string(n)
}

impl Rules for Table {
    fn shelf_key(&self, category: Option<&str>, sub: Option<&str>) -> String {
        format!("{}/{}", category.unwrap_or("-"), sub.unwrap_or("-"))
    }
    fn shelf_target(&self, key: &str) -> usize {
        if key.ends_with("/-") {
            0
        } else if key == "electronics/phones-tablets" {
            2
        } else {
            1
        }
    }
    fn classify_product_page(&self, r: &PageRead, domain: &str) -> Verdict {
        verdict_from(self.get(&[
            "page",
            &r.url,
            domain,
            &r.status.to_string(),
            &r.final_url,
            &r.html,
            r.error.as_deref().unwrap_or(""),
        ]))
    }
    fn classify_follow_up(&self, domain: &str, page: &PageRead, data: &PageRead) -> Verdict {
        verdict_from(self.get(&["follow", domain, &page.url, &data.url, &data.html]))
    }
    fn classify_feed_row(&self, feed: &FeedFacts, id: &str) -> Option<Verdict> {
        let p = feed.by_id.get(id).map(|p| {
            format!(
                "{}|{}|{}|{}",
                p["inStock"],
                p.get("price")
                    .and_then(Value::as_f64)
                    .map_or_else(String::new, js),
                p["name"].as_str().unwrap_or(""),
                p.get("backorder") == Some(&Value::Bool(true)),
            )
        });
        let has = |set: &Option<HashSet<String>>| set.as_ref().is_some_and(|s| s.contains(id));
        let v = self.get(&[
            "feed",
            id,
            &has(&feed.sold_ids).to_string(),
            &has(&feed.sold_unknown).to_string(),
            p.as_deref().unwrap_or(""),
            &feed.seen.contains(id).to_string(),
            &feed.complete.to_string(),
        ]);
        (v.as_str() != Some("absent")).then(|| verdict_from(v))
    }
    fn classify_api_row(&self, r: &ApiRead, s: Option<&ShowcaseSignals>) -> Verdict {
        let body = r
            .json
            .as_ref()
            .map_or_else(String::new, |j| json::stringify(j).unwrap());
        verdict_from(self.get(&[
            "api",
            &js(r.status),
            &body,
            r.error.as_deref().unwrap_or(""),
            &s.is_some_and(|s| s.empty_categories_means_sold).to_string(),
        ]))
    }
    fn same_item_score(&self, stored: &str, fresh: &str) -> f64 {
        self.get(&["score", stored, fresh]).as_f64().unwrap()
    }
    fn same_item(&self, stored: &str, fresh: Option<&str>) -> bool {
        self.get(&["same", stored, fresh.unwrap_or("")])
            .as_bool()
            .unwrap()
    }
    fn price_decision(&self, stored: f64, fresh: Option<f64>) -> PriceDecision {
        let v = self.get(&["price", &js(stored), &fresh.map_or_else(String::new, js)]);
        PriceDecision {
            next: v.get("next").and_then(Value::as_f64),
            refused: v.get("refused").and_then(Value::as_str).map(str::to_owned),
        }
    }
    fn clean(&self, html: &str) -> String {
        self.get(&["clean", html]).as_str().unwrap().to_owned()
    }
    fn screened_clean(&self, rows: &[RestockRow]) -> HashSet<String> {
        let ids: Vec<String> = rows
            .iter()
            .map(|r| format!("{}:{}", r.id, r.title))
            .collect();
        let mut key = vec!["screen"];
        key.extend(ids.iter().map(String::as_str));
        serde_json::from_value(self.get(&key).clone()).unwrap()
    }
    fn licence_sql(&self) -> Result<String, String> {
        Ok(self.licence.clone())
    }
}

struct Played {
    db: Db,
    url: String,
    rules: Table,
    deps: Value,
    now: AtomicI64,
    calls: AtomicUsize,
    journals: AtomicUsize,
    touches: AtomicUsize,
    hits: Mutex<HashMap<String, usize>>,
    feed_calls: Mutex<HashMap<String, usize>>,
    journal_calls: Mutex<Vec<Value>>,
    touched: Mutex<Vec<Vec<String>>>,
    sleeps: Mutex<Vec<u128>>,
    fetched: Mutex<Vec<String>>,
}

impl Played {
    /// A fetch of the run; the rows other people change while it reads are changed at their turn.
    async fn tick(&self, what: String) {
        locked(&self.fetched).push(what);
        let n = self.calls.fetch_add(1, SeqCst);
        for m in self.deps["mutations"].as_array().unwrap() {
            if m["at"].as_u64() == Some(n as u64) {
                let mut conn = PgConnection::connect(&self.url).await.unwrap();
                // As in the oracle, a change that cannot be made is left out.
                let _ = sqlx::raw_sql(AssertSqlSafe(m["sql"].as_str().unwrap().to_owned()))
                    .execute(&mut conn)
                    .await;
                conn.close().await.unwrap();
            }
        }
    }
}

fn page_from(v: &Value) -> PageRead {
    PageRead {
        url: v["url"].as_str().unwrap().to_owned(),
        status: u16::try_from(v["status"].as_u64().unwrap()).unwrap(),
        final_url: v["finalUrl"].as_str().unwrap().to_owned(),
        html: v["html"].as_str().unwrap().to_owned(),
        error: v.get("error").and_then(Value::as_str).map(str::to_owned),
    }
}

impl ShowcaseDeps for Played {
    fn db(&self) -> &Db {
        &self.db
    }
    fn fetch_page<'a>(&'a self, url: &'a str, shop: &'a str) -> BoxFuture<'a, PageRead> {
        Box::pin(async move {
            self.tick(format!("page {url} {shop}")).await;
            let n = {
                let mut hits = locked(&self.hits);
                let n = hits.entry(url.to_owned()).or_insert(0);
                *n += 1;
                *n - 1
            };
            match self.deps["pages"].get(url).and_then(Value::as_array) {
                Some(list) => page_from(&list[n.min(list.len() - 1)]),
                None => page(url, 404, url, String::new(), None),
            }
        })
    }
    fn fetch_feed<'a>(
        &'a self,
        cfg: &'a StoreConfig,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<FeedFacts, String>> {
        Box::pin(async move {
            self.tick(format!("feed {} {}", cfg.domain, ids.join(",")))
                .await;
            let n = {
                let mut calls = locked(&self.feed_calls);
                let n = calls.entry(cfg.domain.clone()).or_insert(0);
                *n += 1;
                *n - 1
            };
            let f = &self.deps["feeds"][&cfg.domain];
            let on = |k: &str| f[k] == Value::Bool(true);
            if f.is_null() || on("fail") || (n > 0 && on("failLater")) {
                return Err("feed down".to_owned());
            }
            let mut facts = empty_facts();
            facts.complete = on("complete");
            let (mut sold, mut unread) = (HashSet::new(), HashSet::new());
            for id in ids.iter().filter(|_| !on("empty")) {
                let Some(item) = f["items"].get(id) else {
                    continue;
                };
                if !item["p"].is_null() {
                    facts.by_id.insert(id.clone(), item["p"].clone());
                }
                facts.seen.insert(id.clone());
                if item["sold"] == Value::Bool(true) {
                    sold.insert(id.clone());
                }
                if item["unread"] == Value::Bool(true) {
                    unread.insert(id.clone());
                }
            }
            facts.sold_ids = (!sold.is_empty()).then_some(sold);
            facts.sold_unknown = (!unread.is_empty()).then_some(unread);
            Ok(facts)
        })
    }
    fn fetch_api<'a>(&'a self, _cfg: &'a StoreConfig, row: &'a Row) -> BoxFuture<'a, ApiRead> {
        Box::pin(async move {
            self.tick(format!("api {}", row.id)).await;
            serde_json::from_value(self.deps["api"][&row.id].clone()).unwrap()
        })
    }
    fn now_ms(&self) -> i64 {
        self.now
            .fetch_add(self.deps["step"].as_i64().unwrap(), SeqCst)
    }
    fn sleep(&self, time: Duration) -> BoxFuture<'_, ()> {
        locked(&self.sleeps).push(time.as_millis());
        Box::pin(async {})
    }
    fn on_journal(&self, entry: &JournalEntry) -> Result<(), String> {
        let n = self.journals.fetch_add(1, SeqCst);
        if self.deps["journalFail"].as_u64() == Some(n as u64) {
            return Err("ENOSPC: no space left on device".to_owned());
        }
        locked(&self.journal_calls)
            .push(serde_json::from_str(&json::stringify(entry).unwrap()).unwrap());
        Ok(())
    }
    fn on_touched<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<(), String>> {
        let n = self.touches.fetch_add(1, SeqCst);
        let fails = self.deps["touchFail"].as_u64() == Some(n as u64);
        if !fails {
            locked(&self.touched).push(ids.to_vec());
        }
        Box::pin(async move {
            if fails {
                Err("purge failed".to_owned())
            } else {
                Ok(())
            }
        })
    }
    fn rules(&self) -> &dyn Rules {
        &self.rules
    }
}

/// A case that drops the pool table only puts it aside here, so that a login's rights on it outlive the case.
const DROP_POOL: &str = "DROP TABLE _hide_secondhand_20261016";
const PUT_POOL_ASIDE: &str = "ALTER TABLE _hide_secondhand_20261016 RENAME TO _hide_aside";

/// What the oracle runs before every case, after the pool is back in its place.
const RESET: [&str; 5] = [
    "ALTER TABLE IF EXISTS _hide_aside RENAME TO _hide_secondhand_20261016",
    r"CREATE TABLE IF NOT EXISTS public._hide_secondhand_20261016 (id text PRIMARY KEY, hidden_at timestamptz DEFAULT now())",
    r#"ALTER TABLE "Seller" DROP CONSTRAINT IF EXISTS "Seller_ownerId_fkey""#,
    r#"DROP TRIGGER IF EXISTS oracle_fail ON "Listing""#,
    r#"TRUNCATE "Listing", "Seller", "Category", "Report", compliance_audit, _hide_secondhand_20261016 CASCADE"#,
];
const LISTING: &str = r#"INSERT INTO "Listing"(id,title,"titleVi",description,"descriptionVi",price,location,city,images,"categoryId","subcategorySlug","listingType","sellerId","complianceStatus",verified,"identityHold","verificationNotes",status,condition,"externalId","affiliateUrl","createdAt","updatedAt")"#;

/// The driver's words for a failure differ; where ours are, only the place is compared.
fn blunt(mut v: Value) -> Value {
    fn walk(v: &mut Value) {
        match v {
            Value::String(s) => {
                if s.starts_with("write failed: ") {
                    "write failed".clone_into(s);
                } else if s.starts_with("pool unreadable (") {
                    "pool unreadable".clone_into(s);
                } else if (s.starts_with("caps: ")
                    || s.starts_with("electronics/")
                    || s.starts_with("furniture-appliances/"))
                    && let Some((head, _)) = s.split_once(": ")
                {
                    *s = head.to_owned();
                }
            }
            Value::Array(a) => a.iter_mut().for_each(walk),
            Value::Object(o) => o.values_mut().for_each(walk),
            // 1000000 and 1000000.0 are one number.
            Value::Number(n) => {
                if let Some(f) = n.as_f64() {
                    *v = object!(f);
                }
            }
            _ => {}
        }
    }
    walk(&mut v);
    v
}

/// The database as the run sees it: `ENO_TEST_LOGIN`, a login on it with the rights of `oracle/grants.patch` and no more, if given.
fn run_database(url: &str) -> Db {
    let Ok(login) = std::env::var("ENO_TEST_LOGIN") else {
        return Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    };
    assert!(
        login.starts_with("postgresql://eno_rust") && login.contains("@127.0.0.1:5571/"),
        "only the throwaway database"
    );
    // With the role check on: a login that may do more is refused.
    Db::open(&DbConfig::new(&login).unwrap()).unwrap()
}

fn database() -> String {
    let url = std::env::var("ENO_TEST_DB").expect("ENO_TEST_DB: the unit's throwaway database");
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/"),
        "only the throwaway database"
    );
    url
}

async fn play(db: &Db, url: &str, licence: &str, case: &Value) {
    let n = &case["n"];
    let mut conn = PgConnection::connect(url).await.unwrap();
    let categories = ["electronics", "furniture-appliances", "services", "vehicles"].map(|c| {
        format!(r#"INSERT INTO "Category"(id,name,"nameVi",slug,icon,color) VALUES('cat-{c}','{c}','{c}','{c}','x','x')"#)
    });
    let statements = case["sql"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| match s.as_str().unwrap() {
            DROP_POOL => PUT_POOL_ASIDE.to_owned(),
            sql => sql.replacen("@L", LISTING, 1),
        });
    for sql in RESET
        .map(str::to_owned)
        .into_iter()
        .chain(categories)
        .chain(statements)
    {
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let deps = case["deps"].clone();
    let played = Arc::new(Played {
        db: db.clone(),
        url: url.to_owned(),
        rules: Table {
            answers: case["rules"].as_object().unwrap().clone(),
            licence: licence.to_owned(),
        },
        now: AtomicI64::new(deps["now"].as_i64().unwrap()),
        deps,
        calls: AtomicUsize::new(0),
        journals: AtomicUsize::new(0),
        touches: AtomicUsize::new(0),
        hits: Mutex::default(),
        feed_calls: Mutex::default(),
        journal_calls: Mutex::default(),
        touched: Mutex::default(),
        sleeps: Mutex::default(),
        fetched: Mutex::default(),
    });
    // The export writes `endpoint` and the like as the TypeScript table has them.
    let shops: Vec<StoreConfig> = serde_json::from_value(case["cfgs"].clone()).unwrap();
    let o = &case["opts"];
    let strings = |v: &Value| -> Option<Vec<String>> { serde_json::from_value(v.clone()).ok() };
    let mut opts = RunOptions {
        apply: o["apply"] == Value::Bool(true),
        allow_mass: o["allowMass"] == Value::Bool(true),
        skip_shelf_caps: o["skipShelfCaps"] == Value::Bool(true),
        stores: strings(&o["stores"]),
        keep: strings(&o["keep"]).unwrap_or_default(),
        concurrency: usize::try_from(played.deps["concurrency"].as_u64().unwrap()).unwrap(),
        ..RunOptions::default()
    };
    if let Some(list) = o["retire"].as_array() {
        opts.retire = list
            .iter()
            .map(|r| {
                (
                    r["id"].as_str().unwrap().to_owned(),
                    r["reason"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
    }
    if let Some(ms) = o["budgetMs"].as_u64() {
        opts.budget = Duration::from_millis(ms);
    }
    let result = run_showcase(played.clone(), Box::leak(shops.into_boxed_slice()), opts)
        .await
        .unwrap();
    let want = &case["expect"];
    let expected: Value = serde_json::from_str(want["result"].as_str().unwrap()).unwrap();
    let written = json::stringify(&result).unwrap();
    let got: Value = serde_json::from_str(&written).unwrap();
    for key in expected.as_object().unwrap().keys() {
        assert_eq!(
            blunt(got[key].clone()),
            blunt(expected[key].clone()),
            "case {n}: {key}"
        );
    }
    assert_eq!(
        got.as_object().unwrap().len(),
        expected.as_object().unwrap().len(),
        "case {n}"
    );
    // The order of insertion of the skip counts is part of the answer.
    for (i, shelf) in result.shelves.iter().enumerate() {
        let keys: Vec<&String> = shelf.candidate_skips.keys().collect();
        let theirs: Vec<&String> = expected["shelves"][i]["candidateSkips"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(keys, theirs, "case {n}: skip order");
    }
    let journal_calls = Value::Array(locked(&played.journal_calls).clone());
    assert_eq!(
        blunt(journal_calls),
        blunt(want["journalCalls"].clone()),
        "case {n}: journal calls"
    );
    assert_eq!(
        object!(*locked(&played.touched)),
        want["touched"],
        "case {n}: touched"
    );
    let sleeps: Vec<u64> = locked(&played.sleeps)
        .iter()
        .map(|&ms| u64::try_from(ms).unwrap())
        .collect();
    assert_eq!(object!(sleeps), want["sleeps"], "case {n}: sleeps");
    if !want["fetched"].is_null() {
        assert_eq!(
            object!(*locked(&played.fetched)),
            want["fetched"],
            "case {n}: fetched"
        );
    }
    let after: Vec<(String, String, f64, String)> = sqlx::query_as(
        r#"SELECT id, status, price, "updatedAt"::text FROM "Listing" ORDER BY id COLLATE "default""#,
    )
    .fetch_all(&mut conn)
    .await
    .unwrap();
    assert_eq!(
        blunt(object!(after)),
        blunt(want["after"].clone()),
        "case {n}: rows"
    );
    let hidden: Result<Vec<(String, String)>, _> = sqlx::query_as(
        r"SELECT id, (hidden_at AT TIME ZONE 'UTC')::text FROM _hide_secondhand_20261016 ORDER BY id",
    )
    .fetch_all(&mut conn)
    .await;
    assert_eq!(
        hidden.map_or(Value::Null, |h| object!(h)),
        want["hidden"],
        "case {n}: pool"
    );
    conn.close().await.unwrap();
}

/// `ENO_SHOWCASE_CASES`: the full recording instead of the committed cases.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_run_answers_and_writes_as_the_typescript_does() {
    let url = database();
    let db = run_database(&url);
    let licence = include_str!("../tests/fixtures/secondhand_showcase_licence.sql");
    let committed = [
        include_str!("../tests/fixtures/secondhand_showcase_run_1.jsonl"),
        include_str!("../tests/fixtures/secondhand_showcase_run_2.jsonl"),
        include_str!("../tests/fixtures/secondhand_showcase_run_3.jsonl"),
    ]
    .concat();
    let full = std::env::var("ENO_SHOWCASE_CASES")
        .ok()
        .map(|p| std::fs::read_to_string(p).unwrap());
    let mut played = 0;
    for line in full.as_deref().unwrap_or(&committed).lines() {
        play(&db, &url, licence, &serde_json::from_str(line).unwrap()).await;
        played += 1;
    }
    println!("{played} cases");
}

// ── The network side and the small rules: `helpers.ts` ─────────────────────────────────────────────────────────────

fn helpers() -> Vec<Value> {
    [
        include_str!("../tests/fixtures/secondhand_showcase_helpers_1.jsonl"),
        include_str!("../tests/fixtures/secondhand_showcase_helpers_2.jsonl"),
    ]
    .concat()
    .lines()
    .map(|l| serde_json::from_str(l).unwrap())
    .collect()
}

/// The scripted server: each address answers its list in turn, the last one again and again.
struct Script {
    answers: Value,
    hits: Mutex<HashMap<String, usize>>,
    asked: Mutex<Vec<String>>,
    naps: Mutex<Vec<u64>>,
}

impl Script {
    fn new(answers: Value) -> Self {
        Self {
            answers,
            hits: Mutex::default(),
            asked: Mutex::default(),
            naps: Mutex::default(),
        }
    }
}

impl Web for Script {
    fn get<'a>(
        &'a self,
        url: &'a str,
        accept: &'a str,
        time: Duration,
    ) -> BoxFuture<'a, Result<Hop, String>> {
        locked(&self.asked).push(format!("{url} {accept} {}", time.as_millis()));
        let n = {
            let mut hits = locked(&self.hits);
            let n = hits.entry(url.to_owned()).or_insert(0);
            *n += 1;
            *n - 1
        };
        let list = self
            .answers
            .get(url)
            .or_else(|| self.answers.get("*"))
            .and_then(Value::as_array);
        let answer = list.map_or(Value::Null, |l| l[n.min(l.len() - 1)].clone());
        Box::pin(async move {
            if let Some(error) = answer.get("throw").and_then(Value::as_str) {
                return Err(error.to_owned());
            }
            let status = u16::try_from(answer["status"].as_u64().unwrap_or(404)).unwrap();
            let location = answer["location"]
                .as_str()
                .filter(|to| !to.is_empty() && (300..400).contains(&status))
                .map(str::to_owned);
            let body = answer["body"].as_str().unwrap_or("").as_bytes().to_vec();
            Ok(Hop {
                status,
                location,
                body,
            })
        })
    }
}

/// The waits of politeness depend on the clock; only the retry waits are compared, as in the oracle.
impl Nap for Script {
    fn nap(&self, time: Duration) -> BoxFuture<'_, ()> {
        let ms = u64::try_from(time.as_millis()).unwrap();
        if ms == 5000 || ms == 10000 {
            locked(&self.naps).push(ms);
        }
        Box::pin(async {})
    }
}

struct Stores(Value, Mutex<usize>);

impl StoreFeed for Stores {
    fn read<'a>(&'a self, _cfg: &'a StoreConfig) -> BoxFuture<'a, Result<StoreRead, String>> {
        let list = self.0.as_array().unwrap();
        let mut n = locked(&self.1);
        let answer = list[(*n).min(list.len() - 1)].clone();
        *n += 1;
        Box::pin(async move {
            if let Some(error) = answer.get("throw").and_then(Value::as_str) {
                return Err(error.to_owned());
            }
            Ok(StoreRead {
                products: serde_json::from_value(answer["products"].clone()).unwrap(),
                complete: answer["complete"] == Value::Bool(true),
                seen: serde_json::from_value(answer["seen"].clone()).unwrap(),
            })
        })
    }
}

/// `clean` is another unit's: the answers it gave in TypeScript.
struct Cleaned(Value);

impl Rules for Cleaned {
    fn clean(&self, html: &str) -> String {
        self.0[html]
            .as_str()
            .unwrap_or_else(|| panic!("clean {html:?}"))
            .to_owned()
    }
}

fn error_of(error: Option<&str>) -> Value {
    // The words of a thrown error differ; our own two are the same.
    match error {
        None => Value::Null,
        Some(e @ ("off-site address" | "too many redirects")) => object!(e),
        Some(_) => object!("thrown"),
    }
}

fn facts_value(f: &FeedFacts) -> Value {
    let sorted = |s: &HashSet<String>| {
        let mut v: Vec<&String> = s.iter().collect();
        v.sort_unstable();
        object!(v)
    };
    let by_id: Vec<Value> = f
        .by_id
        .iter()
        .map(|(id, p)| {
            object!([
                id,
                p["inStock"],
                p.get("price").and_then(Value::as_f64),
                p["name"],
                p.get("backorder")
            ])
        })
        .collect();
    object!({
        "complete": f.complete,
        "byId": by_id,
        "seen": sorted(&f.seen),
        "soldIds": f.sold_ids.as_ref().map(sorted),
        "soldUnknown": f.sold_unknown.as_ref().map(sorted),
    })
}

#[tokio::test]
async fn the_small_rules_and_the_reads_are_those_of_typescript() {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let cfg_of = |v: &Value| -> StoreConfig { serde_json::from_value(v.clone()).unwrap() };
    for c in helpers() {
        let kind = c["kind"].as_str().unwrap().to_owned();
        *counts.entry(kind.clone()).or_default() += 1;
        let text = |k: &str| c[k].as_str().unwrap();
        match kind.as_str() {
            "address" => assert_eq!(
                shop_address(text("url"), text("shop")),
                c["out"].as_bool().unwrap(),
                "{c}"
            ),
            "transient" => assert_eq!(
                transient(text("reason")),
                c["out"].as_bool().unwrap(),
                "{c}"
            ),
            "computer" => assert_eq!(
                misfiled_computer(text("key"), text("title")),
                c["out"].as_bool().unwrap(),
                "{c}"
            ),
            "model" => assert_eq!(
                model_key(&Cleaned(c["clean"].clone()), text("title")),
                text("out"),
                "{c}"
            ),
            "stamp" => assert_eq!(stamp_of(c["ms"].as_i64().unwrap()), text("out"), "{c}"),
            "rotate" => {
                let shops: Vec<StoreConfig> = serde_json::from_value(c["shops"].clone()).unwrap();
                let only: Option<Vec<String>> = serde_json::from_value(c["only"].clone()).unwrap();
                let got: Vec<&str> = live_shops(&shops, c["ms"].as_i64().unwrap(), only.as_deref())
                    .iter()
                    .map(|s| s.domain.as_str())
                    .collect();
                assert_eq!(object!(got), c["out"], "{c}");
            }
            "page" | "api" | "feed" => {
                let web = Script::new(c["answers"].clone());
                let got = if kind == "page" {
                    let r = fetch_page_honest(&web, text("url"), text("shop"), &web).await;
                    object!({ "url": r.url, "status": r.status, "finalUrl": r.final_url, "html": r.html, "error": error_of(r.error.as_deref()) })
                } else if kind == "api" {
                    let row: Row = serde_json::from_value(c["row"].clone()).unwrap();
                    let r = fetch_api_honest(&web, &cfg_of(&c["cfg"]), &row, &web).await;
                    let body = r.json.as_ref().map(|j| {
                        // Which keys it has, not how another value than an object looks.
                        serde_json::to_value(j).unwrap()
                    });
                    object!({ "status": r.status as u64, "json": body, "error": error_of(r.error.as_deref()) })
                } else {
                    let ids: Vec<String> = serde_json::from_value(c["ids"].clone()).unwrap();
                    let stores = Stores(c["stores"].clone(), Mutex::new(0));
                    match fetch_feed_facts(
                        &web,
                        &stores,
                        &Cleaned(c["clean"].clone()),
                        &cfg_of(&c["cfg"]),
                        &ids,
                        &web,
                    )
                    .await
                    {
                        Ok(f) => facts_value(&f),
                        Err(_) => object!("thrown"),
                    }
                };
                assert_eq!(blunt(got), blunt(c["out"].clone()), "{c}");
                assert_eq!(object!(*locked(&web.asked)), c["asked"], "{c}");
                assert_eq!(object!(*locked(&web.naps)), c["naps"], "{c}");
            }
            other => panic!("{other}"),
        }
    }
    println!("{counts:?}");
}

#[tokio::test]
async fn the_live_client_hands_a_redirect_back_and_cuts_a_long_body() {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for reply in [
            b"HTTP/1.1 301 Moved\r\nlocation: /next\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_vec(),
            "HTTP/1.1 302 Found\r\nlocation: /sản-phẩm-Ệ?q=đ\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into(),
            [
                format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", BODY_LIMIT + 10).into_bytes(),
                vec![b'a'; BODY_LIMIT + 10],
            ]
            .concat(),
        ] {
            let (mut socket, _) = listener.accept().unwrap();
            let mut head = [0; 4096];
            let n = socket.read(&mut head).unwrap();
            let asked = String::from_utf8_lossy(&head[..n]).to_lowercase();
            assert!(asked.contains("accept: text/html"), "{asked}");
            assert!(asked.contains("eno-partner-fetch/1.0"), "{asked}");
            // The client hangs up once it has its fill.
            let _ = socket.write_all(&reply);
        }
    });
    let web = Fetch::inside(eno_fetch::HangUp::Fails, &[&base]).unwrap();
    let time = Duration::from_secs(10);
    let first = Web::get(&web, &format!("{base}/a"), "text/html", time)
        .await
        .unwrap();
    assert_eq!(
        (first.status, first.location.as_deref()),
        (301, Some("/next"))
    );
    // The address the TypeScript asks for next (`oracle/location.ts`): not what the shop meant, but the same.
    let raw = Web::get(&web, &format!("{base}/a"), "text/html", time)
        .await
        .unwrap();
    let next = url::Url::parse("https://shop.example/a")
        .unwrap()
        .join(raw.location.as_deref().unwrap())
        .unwrap();
    assert_eq!(
        next.as_str(),
        "https://shop.example/s%C3%A1%C2%BA%C2%A3n-ph%C3%A1%C2%BA%C2%A9m-%C3%A1%C2%BB%C2%86?q=%C3%84%C2%91"
    );
    let second = Web::get(&web, &format!("{base}/b"), "text/html", time)
        .await
        .unwrap();
    assert_eq!((second.status, second.body.len()), (200, BODY_LIMIT));
    server.join().unwrap();
}
