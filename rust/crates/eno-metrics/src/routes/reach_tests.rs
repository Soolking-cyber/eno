//! The three routes against the answers TypeScript gave on the same rows (`fleet` oracle `db.ts`, which called the routes' `GET`).
//! The modules that are not ported yet are answered from what TypeScript computed for them.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use axum::body::to_bytes;
use axum::http::HeaderValue;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::*;
use crate::listing_channels::{ChannelRow, Facts, ListingChannels, channels_from};
use crate::outcome_export::{Document, Range};
use crate::routes::{reach_listing_channels as channels, reach_rental_journey as journey};

const HEAD: &str = include_str!("../../tests/fixtures/area-reach-1-head-0.jsonl");
const SEED: [&str; 3] = [
    include_str!("../../tests/fixtures/area-reach-1-seed-0.jsonl"),
    include_str!("../../tests/fixtures/area-reach-1-seed-1.jsonl"),
    include_str!("../../tests/fixtures/area-reach-1-seed-2.jsonl"),
];
const DOCS: [&str; 2] = [
    include_str!("../../tests/fixtures/area-reach-1-docs-0.jsonl"),
    include_str!("../../tests/fixtures/area-reach-1-docs-1.jsonl"),
];
const ANSWERS: [&str; 3] = [
    include_str!("../../tests/fixtures/area-reach-1-answers-0.jsonl"),
    include_str!("../../tests/fixtures/area-reach-1-answers-1.jsonl"),
    // With a seller allow-list, and with teachers among the categories (oracle `allow.ts`).
    include_str!("../../tests/fixtures/area-reach-1-answers-allow.jsonl"),
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Head {
    now: i64,
    facts: HashMap<String, Facts>,
    submitted: HashSet<String>,
    ranges: HashMap<String, Value>,
    min_cells: HashMap<String, u64>,
    decoded: HashMap<String, Option<Value>>,
    encoded: HashMap<String, String>,
    districts: HashMap<String, Option<String>>,
}

static RECORDED: LazyLock<Head> = LazyLock::new(|| serde_json::from_str(HEAD.trim()).unwrap());

#[derive(Deserialize)]
struct Answer {
    kind: String,
    path: String,
    env: HashMap<String, String>,
    headers: HashMap<String, String>,
    status: u16,
    h: HashMap<String, String>,
    body: Option<String>,
    sha: Option<String>,
}

fn monday(at: i64) -> String {
    const DAY: i64 = 86_400_000;
    const OFFSET: i64 = 7 * 3_600_000;
    let day = (at + OFFSET).div_euclid(DAY);
    let start = (day - (day + 3).rem_euclid(7)) * DAY;
    let mut iso = js_compat::date::to_iso_string(start as f64).unwrap();
    iso.truncate(10);
    iso
}

/// The cohorts as TypeScript computed them.
#[derive(Clone, Copy)]
struct Recorded;

impl Cohorts for Recorded {
    fn resolve_range(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        _: i64,
    ) -> Result<Range, &'static str> {
        let key = format!("{}|{}", from.unwrap_or(""), to.unwrap_or(""));
        let range = &RECORDED.ranges[&key];
        if range["ok"] != true {
            return Err(["bad_week", "bad_range", "future_week", "range_too_long"]
                .into_iter()
                .find(|code| range["error"] == *code)
                .unwrap());
        }
        Ok(Range {
            from: range["from"].as_i64().unwrap(),
            to_exclusive: range["toExclusive"].as_i64().unwrap(),
            week_keys: serde_json::from_value(range["weekKeys"].clone()).unwrap(),
        })
    }

    fn min_cell(&self, raw: Option<&str>) -> u64 {
        RECORDED.min_cells[raw.unwrap_or("")]
    }

    fn week_key(&self, at: i64) -> String {
        monday(at)
    }

    fn district(&self, raw: Option<&str>) -> Option<String> {
        raw.and_then(|raw| RECORDED.districts[raw].clone())
    }

    fn decode_cursor(&self, raw: &str) -> Option<(f64, String)> {
        let found = RECORDED.decoded[raw].as_ref()?;
        Some((
            found["offset"].as_f64().unwrap(),
            found["snapshot"].as_str().unwrap().to_owned(),
        ))
    }

    fn encode_cursor(&self, offset: usize, _: &str) -> String {
        RECORDED.encoded[&offset.to_string()].clone()
    }

    async fn document(
        &self,
        _: &Db,
        range: &Range,
        min_cell: u64,
        _: i64,
    ) -> Result<Document, String> {
        let iso = |ms: i64| js_compat::date::to_iso_string(ms as f64).unwrap();
        DOCS.iter()
            .flat_map(|part| part.lines())
            .map(|line| serde_json::from_str::<(String, Value)>(line).unwrap().1)
            .find(|doc| {
                doc["window"]["from"] == iso(range.from)
                    && doc["window"]["toExclusive"] == iso(range.to_exclusive)
                    && doc["definitions"]["minCellSessions"] == min_cell
            })
            .map(|doc| Document {
                snapshot: doc["snapshot"].as_str().unwrap().to_owned(),
                contract_version: doc["contractVersion"].as_str().unwrap().to_owned(),
                body: doc.as_object().unwrap().clone(),
            })
            .ok_or_else(|| "not recorded".to_owned())
    }
}

/// The answers of oracle `allow.ts` without the one about teachers.
const ALLOW: usize = 14;

/// The feed's categories and one that must never come out of this route.
const CATEGORIES: [&str; 12] = [
    "electronics",
    "fashion-beauty",
    "vehicles",
    "furniture-appliances",
    "baby-kids",
    "books-stationery",
    "sports",
    "hobbies-sports",
    "pets",
    "food-drink",
    "moving-sale",
    "teachers",
];

#[derive(Clone, Copy)]
struct Sitemap {
    teachers: bool,
}

const SITEMAP: Sitemap = Sitemap { teachers: false };

impl channels::Sources for Sitemap {
    fn categories(&self) -> &'static [&'static str] {
        let end = CATEGORIES.len() - usize::from(!self.teachers);
        &CATEGORIES[..end]
    }

    async fn submitted(
        &self,
        _: &eno_core::edition_scope::EditionScope,
        _: &Db,
        ids: &[String],
    ) -> Result<HashSet<String>, String> {
        Ok(ids
            .iter()
            .filter(|id| RECORDED.submitted.contains(*id))
            .cloned()
            .collect())
    }

    fn channels(&self, row: &ChannelRow, origin: &str, _: i64) -> ListingChannels {
        channels_from(row, origin, RECORDED.facts[&row.id])
    }
}

fn cx(database: &str, env: &HashMap<String, String>) -> Cx {
    let mut values = env.clone();
    values.insert("NEXT_PUBLIC_ENO_EDITION".into(), "marketplace".into());
    values.insert("HIDDEN_DESK_OWNER_EMAILS".into(), "desk@x.test".into());
    Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(eno_core::cx::Config::new(values)),
    }
}

fn answers() -> impl Iterator<Item = Answer> {
    ANSWERS
        .iter()
        .flat_map(|part| part.lines())
        .map(|line| serde_json::from_str(line).unwrap())
}

fn run<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(work)
}

/// What differs from the recorded answer.
async fn ask<C: Cohorts, S: channels::Sources>(
    cx: &Cx,
    cohorts: &C,
    sources: &S,
    case: &Answer,
) -> Option<String> {
    let (path, query) = match case.path.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (case.path.as_str(), None),
    };
    let mut headers = HeaderMap::new();
    for (name, value) in &case.headers {
        // A character for each byte.
        let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
        headers.insert(
            HeaderName::from_bytes(name.as_bytes()).unwrap(),
            HeaderValue::from_bytes(&bytes).unwrap(),
        );
    }
    let now = RECORDED.now;
    let answer = match path {
        "/api/reach/outcomes" => super::answer(cohorts, cx, &headers, query, now).await,
        "/api/reach/rental-journey" => journey::answer(cohorts, cx, &headers, query, now).await,
        _ => {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
            let desks = channels::Desks::new(edition);
            channels::answer(sources, &desks, cx, &headers, query, now).await
        }
    };
    let status = answer.status().as_u16();
    let got: HashMap<String, String> = [
        "cache-control",
        "content-type",
        "etag",
        "x-reach-outcomes-schema",
        "x-reach-outcomes-contract",
        "x-reach-listing-channels-schema",
    ]
    .into_iter()
    .filter_map(|name| {
        let value = answer.headers().get(name)?.to_str().unwrap().to_owned();
        Some((name.to_owned(), value))
    })
    .collect();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let same = match (&case.body, &case.sha) {
        (Some(expected), _) => *expected == body,
        (None, Some(sha)) => *sha == sha256_hex(body.as_bytes()),
        (None, None) => false,
    };
    (status != case.status || got != case.h || !same).then(|| {
        format!(
            "{} {} {:?}: {status} {got:?} {body}\n expected {} {:?} {:?}",
            case.kind, case.path, case.headers, case.status, case.h, case.body
        )
    })
}

/// Off, without the token, and every other way past or not past the gate: none of these reaches the database.
#[test]
fn gate_as_in_typescript() {
    run(async {
        let mut cases = 0;
        for case in answers().filter(|case| case.kind == "gate") {
            let cx = cx("postgresql://postgres@127.0.0.1:5571/none", &case.env);
            let wrong = ask(&cx, &Recorded, &SITEMAP, &case).await;
            assert_eq!(wrong, None);
            cases += 1;
        }
        assert_eq!(cases, 51);
    });
}

#[test]
fn routers_build() {
    let _ = (super::routes(), journey::routes(), channels::routes());
}

/// `HIDDEN_DESK_OWNER_EMAILS` set and empty: no desk, so no listing goes out. Not the desk lists in its place, as when it is unset.
/// The setting is the process's own, so the test starts itself again with it.
#[test]
fn an_empty_hide_list_refuses() {
    const NAME: &str = "routes::reach_outcomes::tests::an_empty_hide_list_refuses";
    if std::env::var_os("ENO_REACH_CHILD").is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env("ENO_REACH_CHILD", "1")
            .env("NEXT_PUBLIC_ENO_EDITION", "marketplace")
            .env("HIDDEN_DESK_OWNER_EMAILS", "")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(child.status.success(), "{said}");
        assert!(said.contains("1 passed"), "{said}");
        return;
    }
    run(async {
        let cx = cx("postgresql://postgres@127.0.0.1:9/none", &HashMap::new());
        let desks = channels::Desks::from_env();
        let q = crate::listing_channels_export::parse_query(None, None, None).unwrap();
        let refused = channels::fetch_rows(&SITEMAP, &desks, &cx, &q).await;
        let error = refused.err().unwrap();
        assert!(error.starts_with("[edition] refusing"), "{error}");
    });
}

/// `REACH_DB="$(fleetdb area-reach-1)"`. The database is emptied.
async fn replay<C: Cohorts, S: channels::Sources>(cohorts: C, sources: S) {
    let url = std::env::var("REACH_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    // Statements that are not prepared need a connection of their own.
    let connection = tokio::sync::Mutex::new(PgConnection::connect(&url).await.unwrap());
    let sql = async |text: &str| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(text.to_owned()))
            .execute(&mut *connection.lock().await)
            .await
            .unwrap();
    };
    for line in SEED.iter().flat_map(|part| part.lines()) {
        sql(&serde_json::from_str::<String>(line).unwrap()).await;
    }
    let snapshot: String = sqlx::query_scalar("SELECT kv_get('indexnow:v1:eno.vn')::text")
        .fetch_one(&mut *connection.lock().await)
        .await
        .unwrap();
    let urls = serde_json::from_str::<Value>(&snapshot).unwrap();
    let list: Vec<&String> = urls["urls"].as_object().unwrap().keys().collect();
    let set = |value: Value| {
        format!(
            "SELECT kv_set('indexnow:v1:eno.vn', '{}'::jsonb, NULL, false)",
            value.to_string().replace('\'', "''")
        )
    };
    let mut wrong = Vec::new();
    let mut cases = 0;
    for case in answers().filter(|case| !matches!(case.kind.as_str(), "gate" | "teachers")) {
        let renamed = match case.kind.as_str() {
            "j-noaction" => Some("outcome_action"),
            "j-noevent" => Some("rental_journey_event"),
            _ => None,
        };
        if let Some(kind) = case.kind.strip_prefix("c-") {
            sql("DELETE FROM kv_store").await;
            let stored = match kind {
                "bad" => Some(serde_json::json!({"v": 2, "urls": {}})),
                "list" => Some(serde_json::json!({"v": 1, "urls": list})),
                "text" => Some(serde_json::json!("x")),
                "good" => Some(urls.clone()),
                "empty" => Some(serde_json::json!({"v": 1, "urls": {}})),
                _ => None,
            };
            if let Some(stored) = stored {
                sql(&set(stored)).await;
            }
        }
        if let Some(table) = renamed {
            sql(&format!("ALTER TABLE {table} RENAME TO {table}_away")).await;
        }
        let cx = cx(&url, &case.env);
        wrong.extend(ask(&cx, &cohorts, &sources, &case).await);
        cases += 1;
        if let Some(table) = renamed {
            sql(&format!("ALTER TABLE {table}_away RENAME TO {table}")).await;
        }
    }
    assert_eq!(cases, 128 + ALLOW);
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
#[ignore = "needs a throwaway database"]
fn answers_as_in_typescript() {
    run(async {
        replay(Recorded, SITEMAP).await;
        // On the rows of the replay: teachers stay out even when the category list names them.
        let cases: Vec<Answer> = answers().filter(|case| case.kind == "teachers").collect();
        assert_eq!(cases.len(), 1);
        let cx = cx(&std::env::var("REACH_DB").unwrap(), &cases[0].env);
        let sources = Sitemap { teachers: true };
        assert_eq!(ask(&cx, &Recorded, &sources, &cases[0]).await, None);
    });
}

/// The same with the modules themselves.
#[test]
#[ignore = "needs a throwaway database"]
fn answers_with_the_other_modules() {
    run(replay(Live, channels::Live));
}
