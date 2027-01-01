#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::{body::Body, extract::Request};
use eno_ai::i18n_gemini_translate::GeminiBench;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::super::ai_rephrase::tests::{
    DATABASE, Prompts, SIGNED_OUT, Visitor, database, model, norm, read,
};
use super::*;

/// The rest of the service as the recording had it: it writes down what it is asked.
struct Fake {
    case: Value,
    ai: Option<Ai>,
    calls: Mutex<Vec<Value>>,
    asked: Arc<Mutex<Vec<Value>>>,
    rungs: Mutex<i64>,
}

#[derive(Clone)]
struct FakeRow(String, f64);

fn rows(list: &Value) -> Vec<FakeRow> {
    let list = list.as_array().map_or(&[][..], Vec::as_slice);
    let row = |r: &Value| {
        FakeRow(
            r["id"].as_str().unwrap().to_owned(),
            r["price"].as_f64().unwrap(),
        )
    };
    list.iter().map(row).collect()
}

/// The rung as the condition Prisma would get; `{w}` is one word.
fn condition(rung: &Rung, f: &Filters) -> Value {
    let word = |w: &String| json!({ "w": w });
    let mut out = json!({ "verified": true, "status": "active" });
    let mut price = Map::new();
    if let Some(min) = f.min_price.filter(|p| *p != 0.0) {
        price.insert("gte".into(), json!(min));
    }
    if let Some(max) = f.max_price.filter(|p| *p != 0.0) {
        price.insert("lte".into(), json!(max));
    }
    if !price.is_empty() {
        out["price"] = price.into();
    }
    if let Some(brand) = &f.brand {
        out["brandSlug"] = json!(brand);
    }
    if rung.subcategory {
        out["subcategorySlug"] = json!(f.subcategory);
    }
    if rung.category {
        out["category"] = json!({ "slug": f.category });
    }
    if !rung.all.is_empty() {
        let clause = |c: &Clause| match c {
            Clause::Word(w) => word(w),
            Clause::Spec(k, v) => {
                json!({ "attributes": { "contains": format!("\"{k}\":\"{v}\"") } })
            }
            Clause::AnyWord(words) => json!({ "OR": words.iter().map(word).collect::<Vec<_>>() }),
        };
        out["AND"] = rung.all.iter().map(clause).collect();
    }
    if !rung.any.is_empty() {
        out["OR"] = rung.any.iter().map(word).collect();
    }
    out
}

impl Fake {
    fn note(&self, call: Value) {
        self.calls.lock().unwrap().push(call);
    }
}

impl World for Fake {
    type Row = FakeRow;

    fn ai(&self) -> Option<&Ai> {
        self.ai.as_ref()
    }
    fn vertex_configured(&self) -> bool {
        self.case["vertexOn"] != json!(false)
    }
    async fn budget(&self, name: &'static str, limit: i32) -> bool {
        self.note(json!(["budget", name, limit]));
        let key = if name.contains("gemini") {
            "geminiBudget"
        } else {
            "vertexBudget"
        };
        self.case[key] != json!(false)
    }
    async fn categories(&self) -> Result<Vec<String>, Thrown> {
        let slugs = "electronics vehicles rentals teachers fashion-beauty furniture-appliances moving-sale services jobs sports";
        Ok(slugs.split(' ').map(str::to_owned).collect())
    }
    async fn brand(&self, raw: &str) -> Result<Option<String>, Thrown> {
        self.note(json!(["brand", raw]));
        Ok(self.case["brands"][to_lower_case(raw)]
            .as_str()
            .map(str::to_owned))
    }
    async fn vertex(
        &self,
        query: &str,
        f: &SearchFilters,
    ) -> Result<Option<(String, Vec<String>)>, Thrown> {
        let lang = if matches!(f.lang, Lang::Vi) {
            "vi"
        } else {
            "en"
        };
        self.note(json!(["vertex", query, {
            "take": f.take, "lang": lang, "categorySlug": f.category_slug,
            "minPriceVnd": f.min_price_vnd, "maxPriceVnd": f.max_price_vnd,
        }]));
        let said = &self.case["vertex"];
        if said == "throw" {
            return Err(Thrown("unreadable".to_owned()));
        }
        Ok(said["listingIds"].as_array().map(|ids| {
            let ids = ids.iter().map(|i| i.as_str().unwrap().to_owned()).collect();
            (said["answer"].as_str().unwrap().to_owned(), ids)
        }))
    }
    async fn found(&self, ids: &[String]) -> Result<Vec<FakeRow>, Thrown> {
        self.note(json!(["found", ids]));
        Ok(rows(&self.case["found"]))
    }
    async fn rung(&self, rung: &Rung, f: &Filters, take: u32) -> Result<Vec<FakeRow>, Thrown> {
        let price = |way: &str| json!([{ "price": way }, { "id": "desc" }]);
        let order = match f.sort {
            Some(Sort::PriceDesc) => price("desc"),
            Some(Sort::PriceAsc) => price("asc"),
            None => json!([{ "rankScore": "desc" }, { "id": "desc" }]),
        };
        self.note(json!(["rung", condition(rung, f), order, take]));
        let mut n = self.rungs.lock().unwrap();
        let at = self.case["rowsAt"].as_i64().unwrap_or(0);
        let answer = if *n == at {
            rows(&self.case["rows"])
        } else {
            Vec::new()
        };
        *n += 1;
        Ok(answer)
    }
    fn id(row: &FakeRow) -> &str {
        &row.0
    }
    fn price(row: &FakeRow) -> f64 {
        row.1
    }
    fn show(&self, row: &FakeRow) -> Result<Value, Thrown> {
        Ok(json!({ "id": row.0, "price": row.1 }))
    }
    async fn translate(&self, text: String, target: &str, skip_write: bool) -> String {
        self.note(json!(["translate", text, target, skip_write]));
        match self.case["translate"].as_str() {
            Some("lost") => "bonjour".to_owned(),
            Some("renamed") => format!("{target}:{}", text.replace("{q}", "{вопрос}")),
            Some("empty") => String::new(),
            Some("throw") => text,
            _ => format!("{target}:{text}"),
        }
    }
}

const CASES: [&str; 11] = [
    include_str!("../../tests/fixtures/area-ai-1-concierge-1.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-2.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-3.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-4.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-5.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-6.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-7.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-8.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-9.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-10.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-concierge-11.jsonl"),
];

/// The page sends the whole talk with every turn; only the last twelve count.
#[tokio::test]
async fn a_long_talk_is_read() {
    let mut turns = vec![json!({ "role": "user", "content": "x".repeat(10_000) }); 30];
    turns.push(json!({ "role": "user", "content": "hello" }));
    let body = json!({ "lang": "en", "messages": turns });
    let asked = json_body(Request::new(Body::from(body.to_string())), asked).await;
    let asked = asked.unwrap().ok().unwrap();
    let last = asked.messages.last().unwrap();
    assert_eq!((asked.messages.len(), last.content.as_str()), (12, "hello"));
    assert_eq!(asked.messages[0].content.len(), TURN_MAX);
}

#[tokio::test]
async fn answers_and_asks_as_the_typescript() {
    let mut prompts = Prompts::default();
    let mut n = 0;
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let recorded = js_compat::json::parse(line).unwrap();
        let case = recorded["case"].clone();
        let (ai, asked) = model(case["model"].as_str());
        let fake = Fake {
            ai: (case["ai"] != json!(false)).then_some(ai),
            calls: Mutex::default(),
            asked,
            rungs: Mutex::new(0),
            case,
        };
        let body = fake.case["body"].as_str().unwrap().to_owned();
        let request = Request::new(Body::from(body));
        let (status, out) = read(answer(&fake, async { Ok(()) }, request).await).await;
        assert_eq!(json!(status), recorded["status"], "{line}");
        // Where JavaScript cuts a character in half it writes the half; Rust writes U+FFFD.
        let theirs = recorded["out"]
            .as_str()
            .unwrap()
            .replace("\\ud835", "\u{fffd}");
        assert_eq!(out, theirs, "{line}");
        let mut expected = Vec::new();
        let mut models = Vec::new();
        for call in recorded["calls"].as_array().unwrap() {
            if call[0] == "model" {
                let mut call = call[1].clone();
                call["contents"] = prompts.open(&call["contents"]).into();
                models.push(norm(&call));
            } else {
                expected.push(norm(call));
            }
        }
        let got: Vec<Value> = fake.calls.lock().unwrap().iter().map(norm).collect();
        assert_eq!(got, expected, "{line}");
        let got: Vec<Value> = fake.asked.lock().unwrap().iter().map(norm).collect();
        assert_eq!(got, models, "{line}");
        n += 1;
    }
    assert!(n >= 500, "{n}");
}

#[test]
fn the_patterns_compile() {
    assert!(PATTERNS.is_some());
}

const ROWS: [&str; 6] = [
    include_str!("../../tests/fixtures/area-ai-1-db-1.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-db-2.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-db-3.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-db-4.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-db-5.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-db-6.jsonl"),
];

async fn seed(url: &str) {
    let mut admin = PgConnection::connect(url).await.unwrap();
    for statement in include_str!("../../tests/fixtures/area-ai-1-db-seed.sql").lines() {
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}

/// The scope of a server that started with these hidden desks. `Some("")` is a variable that is set and empty.
fn edition(db: &Db, hidden: Option<&str>) -> EditionScope {
    let config = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => hidden.map(str::to_owned),
        _ => None,
    });
    EditionScope::new(db.clone(), &config.unwrap())
}

/// `ENO_AI_DB="$(fleetdb area-ai-1)"`. The database is emptied. The real route on real rows against the real TypeScript route on the
/// same rows: the ladder, its SQL, the scope, the Vertex check and the listing as it is shown.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rows_of_typescript() {
    let _turn = DATABASE.lock().await;
    let url = database();
    seed(&url).await;
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let mut n = 0;
    for line in ROWS.iter().flat_map(|file| file.lines()) {
        let recorded: Value = serde_json::from_str(line).unwrap();
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"x".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(Config::default()),
        };
        let site = Real {
            site: Site {
                kept: Arc::new(Kept {
                    door: Door::new(Arc::default()),
                    edition: edition(&db, Some("desk@example.com")),
                    translator: Translator::new(cx.clone(), None, Arc::default()),
                }),
                cx,
                scope: OnceCell::new(),
            },
            ai: model(Some(recorded["model"].as_str().unwrap_or("x"))).0,
            vertex: recorded["vertex"].clone(),
        };
        let request = Request::new(Body::from(recorded["body"].to_string()));
        let (status, out) = read(answer(&site, async { Ok(()) }, request).await).await;
        assert_eq!(json!(status), recorded["status"], "{line}");
        assert_eq!(out, recorded["out"].as_str().unwrap(), "{line}");
        n += 1;
    }
    assert!(n >= 80, "{n}");
}

/// The real [`Site`], with the model and Vertex of the recording.
struct Real {
    site: Site,
    ai: Ai,
    vertex: Value,
}

impl World for Real {
    type Row = ListingRow;

    fn ai(&self) -> Option<&Ai> {
        Some(&self.ai)
    }
    fn vertex_configured(&self) -> bool {
        !self.vertex.is_null()
    }
    async fn budget(&self, name: &'static str, limit: i32) -> bool {
        self.site.budget(name, limit).await
    }
    async fn categories(&self) -> Result<Vec<String>, Thrown> {
        self.site.categories().await
    }
    async fn brand(&self, raw: &str) -> Result<Option<String>, Thrown> {
        self.site.brand(raw).await
    }
    async fn vertex(
        &self,
        _query: &str,
        _filters: &SearchFilters,
    ) -> Result<Option<(String, Vec<String>)>, Thrown> {
        let ids = self.vertex["listingIds"].as_array().unwrap();
        let ids = ids.iter().map(|i| i.as_str().unwrap().to_owned()).collect();
        Ok(Some((
            self.vertex["answer"].as_str().unwrap().to_owned(),
            ids,
        )))
    }
    async fn found(&self, ids: &[String]) -> Result<Vec<ListingRow>, Thrown> {
        self.site.found(ids).await
    }
    async fn rung(&self, rung: &Rung, f: &Filters, take: u32) -> Result<Vec<ListingRow>, Thrown> {
        self.site.rung(rung, f, take).await
    }
    fn id(row: &ListingRow) -> &str {
        &row.id
    }
    fn price(row: &ListingRow) -> f64 {
        row.price
    }
    fn show(&self, row: &ListingRow) -> Result<Value, Thrown> {
        self.site.show(row)
    }
    async fn translate(&self, text: String, _target: &str, _skip_write: bool) -> String {
        // The recording had no other language than these two.
        text
    }
}

/// One question, without the model.
fn question(lang: &str, text: &str) -> String {
    let messages = json!([{ "role": "user", "content": text }]);
    json!({ "lang": lang, "ai": false, "messages": messages }).to_string()
}

/// `oracle/db-empty.ts`: with an empty list the TypeScript route throws `DeskResolutionError` for a search and still answers small talk;
/// without the variable it falls back to the support account, which is there.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_empty_list_of_hidden_desks_refuses_and_an_unset_one_does_not() {
    let _turn = DATABASE.lock().await;
    let url = database();
    seed(&url).await;
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql(
        r#"UPDATE "Profile" SET email = 'support@eno.forum' WHERE email = 'desk@example.com'"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    for (hidden, status) in [(Some(""), 500), (None, 200)] {
        // The settings hold what the variable never may be read from: `Config` has dropped an empty value.
        let more = [("NEXT_PUBLIC_ENO_EDITION", "marketplace")];
        let visitor = Visitor::new(&url, &more).await;
        let translator = Translator::new(visitor.cx.clone(), None, Arc::default());
        let edition = edition(&visitor.cx.db, hidden);
        let routes = routes(edition, visitor.clients(), translator);
        let cookies = vec![visitor.fresh.clone()];
        let got = visitor
            .post(&routes, PATH, true, question("en", "road bike"))
            .await;
        assert_eq!((got.0, &got.1), (status, &cookies), "{hidden:?}");
        assert_eq!(got.2.is_empty(), status == 500, "{hidden:?}");
        assert!(!got.2.contains("road bike desk only"), "{hidden:?}");
        let got = visitor
            .post(&routes, PATH, true, question("en", "hello"))
            .await;
        assert_eq!((got.0, &got.1), (200, &cookies), "{hidden:?}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_an_account_and_ten_times_an_hour() {
    let _turn = DATABASE.lock().await;
    let visitor = Visitor::new(&database(), &[]).await;
    let translator = Translator::new(visitor.cx.clone(), None, Arc::default());
    let edition = edition(&visitor.cx.db, None);
    let routes = routes(edition, visitor.clients(), translator);
    let hello = question("en", "hello");
    let got = visitor.post(&routes, PATH, false, hello.clone()).await;
    assert_eq!(got, (401, Vec::new(), SIGNED_OUT.to_owned()));
    let cookies = vec![visitor.fresh.clone()];
    for n in 0..10 {
        let got = visitor.post(&routes, PATH, true, hello.clone()).await;
        assert_eq!((got.0, &got.1), (200, &cookies), "{n}");
    }
    let got = visitor.post(&routes, PATH, true, hello).await;
    let limited = r#"{"error":"rate_limited"}"#.to_owned();
    assert_eq!(got, (429, cookies, limited));
}

/// `geminiFails` and `geminiBenchedUntil` are one for the process: failures here and elsewhere add up, and nobody waits for a benched
/// Gemini.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_bench_of_gemini_is_shared_with_the_other_routes() {
    let _turn = DATABASE.lock().await;
    let url = database();
    seed(&url).await;
    let visitor = Visitor::new(&url, &[]).await;
    let (ai, asked) = model(None);
    let elsewhere = Translator::new(
        visitor.cx.clone(),
        Some(ai),
        Arc::new(GeminiBench::default()),
    );
    let edition = edition(&visitor.cx.db, Some("desk@example.com"));
    let routes = routes(edition, visitor.clients(), elsewhere.clone());
    let here = async || {
        let got = visitor
            .post(&routes, PATH, true, question("fr", "unicorn"))
            .await;
        assert_eq!(got.0, 200);
        let out: Value = serde_json::from_str(&got.2).unwrap();
        assert_eq!(out["reply"], json!(NONE_EN.replace("{q}", "unicorn")));
        asked.lock().unwrap().len()
    };
    let there = async || {
        let texts = ["Two rooms near the river".to_owned()];
        let opts = BatchOpts {
            source: Some("concierge"),
            ..BatchOpts::default()
        };
        let done = elsewhere.translate_batch(&texts, "fr", opts, None).await;
        assert!(done.is_ok());
        asked.lock().unwrap().len()
    };
    assert_eq!(here().await, 1);
    assert_eq!(there().await, 2);
    assert_eq!(here().await, 3);
    // Three in a row.
    assert_eq!(there().await, 3);
    assert_eq!(here().await, 3);
}
