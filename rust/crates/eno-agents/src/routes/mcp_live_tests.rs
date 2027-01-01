//! The five addresses with their real tools and the real cores behind them, against what the TypeScript routes answered on the same
//! rows, and the rows both left (`oracle/live.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::Request,
};
use eno_ads::{creative_review::AdReviewer, serve::AdPick, stats::AdStats};
use eno_ai::{
    import_photo_check::{Header, Raw},
    translate::Translator,
};
use eno_base::{edition::EditionConfig, listing_where::ListingWhere};
use eno_bridge::Bridge;
use eno_browse::listings_feed_payload::{FeedError, FeedPayloads, Neighbours};
use eno_core::{cx::Config, edition_scope::EditionScope};
use eno_db::{BoxFuture, Db, DbConfig, DbTime, RoleCheck, sqlx};
use eno_fetch::Fetch;
use eno_guard::{ClientIp, rate_key_for_ip};
use eno_listings::feed_query::Feeds;
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Region};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use time::OffsetDateTime;
use tower::ServiceExt;

use super::*;
use crate::routes::mcp::{At, PUBLIC_READS, SHOP_READS};

/// No photo of the recording is opened: the test has no way to the internet.
#[derive(Debug)]
struct NoPhoto;

fn no_photo<T>() -> Result<T, PhotoError> {
    Err(PhotoError::refused("no photo here"))
}

impl eno_base::image_hash::Grey for NoPhoto {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
}

impl import_photo_check::Pixels for NoPhoto {
    async fn header(&self, _: &[u8]) -> Result<Header, PhotoError> {
        no_photo()
    }
    async fn entropy(&self, _: &[u8]) -> Result<f64, PhotoError> {
        no_photo()
    }
    async fn thumbnail(&self, _: &[u8]) -> Result<Raw, PhotoError> {
        no_photo()
    }
    async fn on_white(&self, _: &[u8], _: u32, _: u32) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
}

impl ai_moderation::Pixels for NoPhoto {
    async fn thumbnail(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
}

impl media::Pixels for NoPhoto {
    async fn on_white(&self, _: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        no_photo()
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        no_photo()
    }
}

/// The search tools ask for neither rows beside the results nor an ad.
struct NoNeighbours;

impl Neighbours for NoNeighbours {
    fn rail_ids<'a>(
        &'a self,
        _: ListingWhere,
        _: i64,
        _: usize,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<Vec<String>, FeedError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn pick_ad<'a>(
        &'a self,
        _: &'a ListingWhere,
        _: Option<&'a str>,
        _: DbTime,
        _: bool,
        _: bool,
    ) -> BoxFuture<'a, AdPick> {
        panic!("an agent's search asked for an ad")
    }
}

/// `plain` of `oracle/live.ts`: made ids by their first appearance, times of this run, and days counted from today.
struct Plain {
    ids: Vec<String>,
    since: String,
    days: [(String, String); 4],
}

impl Plain {
    fn new() -> Self {
        let now = OffsetDateTime::now_utc();
        let since = now - time::Duration::minutes(1);
        let vietnam = now + time::Duration::hours(7);
        let day = |n: i64| {
            let date = (vietnam + time::Duration::days(n)).date();
            (date.to_string(), format!("@day{n}@"))
        };
        Self {
            ids: Vec::new(),
            since: format!(
                "{}T{:02}:{:02}:{:02}.000Z",
                since.date(),
                since.hour(),
                since.minute(),
                since.second()
            ),
            days: [day(1), day(30), day(45), day(180)],
        }
    }

    fn with_days(&self, text: &str) -> String {
        self.days
            .iter()
            .fold(text.to_owned(), |text, (date, name)| {
                text.replace(name.as_str(), date)
            })
    }

    fn id(&mut self, word: &str) -> String {
        let made = word.len() == 25
            && word.starts_with('c')
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !made {
            return word.to_owned();
        }
        let at = self.ids.iter().position(|id| id == word);
        let at = at.unwrap_or_else(|| {
            self.ids.push(word.to_owned());
            self.ids.len() - 1
        });
        format!("<id{at}>")
    }

    fn read(&mut self, text: &str) -> String {
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let (mut out, mut word) = (String::new(), String::new());
        for c in text.chars() {
            if is_word(c) {
                word.push(c);
                continue;
            }
            out.push_str(&self.id(&word));
            word.clear();
            out.push(c);
        }
        out.push_str(&self.id(&word));

        let shape = b"0000-00-00T00:00:00.000Z";
        let is_time = |part: &str| {
            part.bytes().zip(shape).all(|(b, want)| match want {
                b'0' => b.is_ascii_digit(),
                want => b == *want,
            })
        };
        let (mut rest, mut text) = (out.as_str(), String::new());
        while let Some(c) = rest.chars().next() {
            match rest.get(..shape.len()).filter(|part| is_time(part)) {
                Some(part) if part >= self.since.as_str() && part < "2098" => {
                    text.push_str("<now>");
                    rest = &rest[shape.len()..];
                }
                _ => {
                    text.push(c);
                    rest = &rest[c.len_utf8()..];
                }
            }
        }
        self.days
            .iter()
            .fold(text, |text, (date, name)| text.replace(date.as_str(), name))
    }
}

/// FNV-1a, 64 bits.
fn sum_of(text: &str) -> String {
    let sum = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{sum:x}")
}

async fn run_sql(sql: &mut PgConnection, statement: &str) {
    sqlx::raw_sql(AssertSqlSafe(statement.to_owned()))
        .execute(sql)
        .await
        .unwrap();
}

fn deps_of(cx: &Cx) -> Arc<McpDeps<NoPhoto>> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned)).unwrap();
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let feeds = FeedPayloads::new(cx, Feeds::new(cx, scope.clone()), Arc::new(NoNeighbours));
    let translator = Translator::new(cx.clone(), None, Arc::default());
    Arc::new(McpDeps {
        search: SearchDeps::new(cx, scope, feeds),
        ads: AdCtx {
            reviewer: Arc::new(AdReviewer::new(cx.clone(), None, NoPhoto, translator)),
            stats: Arc::new(AdStats::new(cx.db.clone())),
            urls: eno_ads::review_jev::OfferUrls::from_config(&cx.config).unwrap(),
            cx: cx.clone(),
        },
    })
}

fn cx_on(url: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn".to_owned()),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace".to_owned()),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.com".to_owned()),
        (
            "NEXT_PUBLIC_SUPABASE_URL",
            "https://img.eno.test".to_owned(),
        ),
        ("SUPABASE_SECRET_KEY", "throwaway-".repeat(4)),
    ];
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.map(|(k, v)| (k.to_owned(), v)))),
    }
}

/// While others have all four places, one more waits and is then refused; a tool that asks little of the database never waits.
#[tokio::test(start_paused = true)]
async fn a_search_waits_for_its_turn() {
    let cx = cx_on("postgresql://eno_rust@127.0.0.1:1/x");
    let deps = deps_of(&cx).search.clone();
    let two = async |visitor: &str| {
        let visitor = rate_key_for_ip(visitor);
        let held = [
            deps.turns.enter(&visitor).await,
            deps.turns.enter(&visitor).await,
        ];
        assert!(held.iter().all(Option::is_some));
        held
    };
    let held = [two("192.0.2.1").await, two("192.0.2.2").await];
    let ask = async |name: &str, visitor: &str| {
        let args = parse_public(name, &json!({})).unwrap();
        call_public(&deps, &cx, "https://eno.vn", visitor, args).await
    };
    let search = "search_listings";
    let refused = ask(search, "2001:db8::1").await;
    assert!(matches!(refused, Err(PublicFailure::Busy)));
    assert!(ask("list_categories", "2001:db8::1").await.is_ok());
    drop(held);
    // Its turn now, and nobody at the database.
    let failed = ask(search, "2001:db8::1").await;
    assert!(matches!(failed, Err(PublicFailure::Internal(_))));
    // Two at a time for one visitor, and one network of IPv6 is one.
    let mut held = two("2001:db8::2").await;
    let refused = ask(search, "2001:db8::1").await;
    assert!(matches!(refused, Err(PublicFailure::Busy)));
    held[0] = None;
    let second = ask(search, "2001:db8::1").await;
    assert!(matches!(second, Err(PublicFailure::Internal(_))));
    drop(held);
    // Each key is a visitor of its own.
    let key = two("key:c1").await;
    let other = ask(search, "key:c2").await;
    assert!(matches!(other, Err(PublicFailure::Internal(_))));
    let same = ask(search, "key:c1").await;
    assert!(matches!(same, Err(PublicFailure::Busy)));
    drop(key);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_real_tools_answer_as_typescript_on_the_same_rows() {
    let url = std::env::var("AREA_MCP_2_LIVE_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let tables = r#"TRUNCATE "ApiKey", "WebhookEndpoint", "ListingDailyStat", "Listing", "Seller", "Profile", "Category" CASCADE"#;
    run_sql(&mut sql, tables).await;
    let seed = include_str!("../../tests/fixtures/shared-lib_mcp-5-seed.sql");
    for statement in seed.split(";\n").filter(|s| !s.trim().is_empty()) {
        run_sql(&mut sql, statement).await;
    }
    let cx = cx_on(&url);
    let deps = deps_of(&cx);
    // The same as the service mounts it: no ads, no teachers, and only the tools that read.
    let reads = {
        let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
        let scope = EditionScope::new(cx.db.clone(), &edition.unwrap());
        let feeds = Feeds::without_teachers(&cx, scope.clone());
        let search = SearchDeps::new(&cx, scope, FeedPayloads::without_ads(&cx, feeds));
        At::ALL
            .into_iter()
            .map(|at| crate::routes::mcp::reads(at, search.clone()))
            .fold(
                crate::routes::mcp_search::reads(search.clone()),
                Router::merge,
            )
            .merge(crate::routes::mcp_docs::routes())
            .layer(Extension(ClientIp("1.2.3.4".into())))
            .with_state(cx.clone())
    };
    let mut by_reads = 0;
    let router = Router::new()
        .merge(crate::routes::mcp::routes(deps.clone()))
        .merge(crate::routes::mcp_ads::routes(deps.clone()))
        .merge(crate::routes::mcp_chatgpt::routes(deps.clone()))
        .merge(crate::routes::mcp_search::routes(deps))
        .layer(Extension(ClientIp("1.2.3.4".into())))
        .with_state(cx.clone());

    let recorded = [
        include_str!("../../tests/fixtures/mcp_live-0.jsonl"),
        include_str!("../../tests/fixtures/mcp_live-1.jsonl"),
        include_str!("../../tests/fixtures/mcp_live-2.jsonl"),
        include_str!("../../tests/fixtures/mcp_live-3.jsonl"),
        include_str!("../../tests/fixtures/mcp_live-4.jsonl"),
        include_str!("../../tests/fixtures/mcp_live-5.jsonl"),
        include_str!("../../tests/fixtures/mcp_live-6.jsonl"),
    ];
    let (mut seen, mut closed, mut plain) = (0, false, Plain::new());
    let mut headers = Value::Null;
    let mut wrong = Vec::new();
    for line in recorded.iter().flat_map(|part| part.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let text = |key: &str| case[key].as_str().unwrap();
        if case.get("sql").is_some() {
            run_sql(&mut sql, text("sql")).await;
            continue;
        }
        if case.get("select").is_some() {
            // What goes on after an answer is over before the rows are read.
            if !closed {
                assert!(cx.db.shutdown(Duration::from_secs(20)).await);
                closed = true;
            }
            let select = format!("SELECT to_jsonb(x)::text FROM ({}) x", text("select"));
            let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(select))
                .fetch_all(&mut sql)
                .await
                .unwrap();
            let rows: Vec<Value> = rows.iter().map(|row| plain.read(row).into()).collect();
            for (ours, want) in rows.iter().zip(case["rows"].as_array().unwrap()) {
                if ours != want {
                    wrong.push(format!("row\n  ours {ours}\n  want {want}"));
                }
            }
            let count = case["count"].as_u64().unwrap();
            if rows.len() as u64 != count {
                wrong.push(format!("{} rows for {count}: {rows:?}", rows.len()));
            }
            continue;
        }
        run_sql(&mut sql, "DELETE FROM rl_window").await;
        let mut request = Request::post(text("path")).header("content-type", "application/json");
        let key = text("key");
        if !key.is_empty() {
            request = request.header("authorization", format!("Bearer eno_live_{key:Z<32}"));
        }
        for (name, value) in case
            .get("sent")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            request = request.header(name, value.as_str().unwrap());
        }
        let body = Body::from(plain.with_days(text("text")));
        let asked: Value = serde_json::from_str(text("text")).unwrap_or_default();
        let at = At::ALL.into_iter().find(|at| at.path() == text("path"));
        let ours = |call: &Value| {
            let tool = call["params"]["name"].as_str();
            let known = tool.is_some_and(|name| {
                PUBLIC_READS.contains(&name)
                    || SHOP_READS.contains(&name)
                    || at.is_some_and(|at| at.hides(name))
            });
            // Without a key every other tool is only a name, but for those of the documents.
            let docs = tool.is_some_and(|name| DocsTool::by_name(name).is_some());
            call["method"] != "tools/call" || known || key.is_empty() && at.is_some() && !docs
        };
        let all_ours = match &asked {
            Value::Array(calls) => calls.iter().all(ours),
            one => ours(one),
        };
        let here = all_ours || text("path").ends_with("/docs");
        by_reads += usize::from(here);
        let answer = if here { &reads } else { &router }
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        if let Some(changed) = case.get("headers") {
            headers = changed.clone();
        }
        let want: Vec<(String, String)> = serde_json::from_value(headers.clone()).unwrap();
        let want = BTreeMap::from_iter(want);
        let ours: BTreeMap<String, String> = answer
            .headers()
            .iter()
            .filter(|(name, _)| *name != "content-length")
            .map(|(name, value)| (name.to_string(), value.to_str().unwrap().to_owned()))
            .collect();
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        let body = plain.read(std::str::from_utf8(&body).unwrap());
        let same = match case.get("body").and_then(Value::as_str) {
            Some(whole) => body == whole,
            None => {
                body.starts_with(text("begins"))
                    && body.len() as u64 == case["bytes"].as_u64().unwrap()
                    && sum_of(&body) == text("fnv")
            }
        };
        if !same || ours != want || u64::from(status) != case["status"].as_u64().unwrap() {
            wrong.push(format!("{line}\n  ours {status} {ours:?}\n  {body}"));
        }
        seen += 1;
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    assert!(seen > 400 && closed && by_reads > 250, "{seen} {by_reads}");
}
