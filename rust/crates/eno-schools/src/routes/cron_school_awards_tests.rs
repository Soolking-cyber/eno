//! Expected values from `oracle/route.ts`: the TypeScript route under a set clock, its database part on a throwaway database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::{AtomicI64, AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-school-awards-1-gate.jsonl");
const WORLDS: [&str; 4] = [
    include_str!("../../tests/fixtures/area-cron-school-awards-1-db-0.jsonl"),
    include_str!("../../tests/fixtures/area-cron-school-awards-1-db-1.jsonl"),
    include_str!("../../tests/fixtures/area-cron-school-awards-1-db-2.jsonl"),
    include_str!("../../tests/fixtures/area-cron-school-awards-1-db-3.jsonl"),
];
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

static NOW: AtomicI64 = AtomicI64::new(0);

fn set_clock(at: &str) {
    #[allow(clippy::cast_possible_truncation)]
    NOW.store(js_compat::date::parse(at).unwrap() as i64, Ordering::SeqCst);
}

fn clock() -> DbTime {
    DbTime::from_millis(NOW.load(Ordering::SeqCst)).unwrap()
}

fn cx(database: &str, next: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(next, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

fn without_database(secret: Option<&str>) -> Cx {
    cx("postgresql://postgres@127.0.0.1:9/none", NOWHERE, secret)
}

async fn ask(cx: &Cx, method: Method, authorization: Option<&str>) -> (u16, String) {
    ask_with(cx, method, "", authorization).await
}

async fn ask_with(
    cx: &Cx,
    method: Method,
    query: &str,
    authorization: Option<&str>,
) -> (u16, String) {
    let uri = format!("{PATH}{query}");
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = authorization {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes_at(clock).with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Next's purge route: keeps the bodies it got and answers with `status`.
#[derive(Clone)]
struct Next {
    url: String,
    bodies: Arc<Mutex<Vec<Value>>>,
    status: Arc<AtomicU16>,
}

impl Next {
    async fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let next = Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            bodies: Arc::default(),
            status: Arc::new(AtomicU16::new(200)),
        };
        let (bodies, status) = (next.bodies.clone(), next.status.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = String::new();
                while !got.ends_with("]}") {
                    let mut piece = [0; 4096];
                    let Ok(size @ 1..) = stream.read(&mut piece).await else {
                        break;
                    };
                    got.push_str(std::str::from_utf8(&piece[..size]).unwrap());
                }
                let (head, body) = got.split_once("\r\n\r\n").unwrap();
                assert!(head.starts_with("POST /api/internal/purge "), "{head}");
                bodies
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(body).unwrap());
                let status = status.load(Ordering::SeqCst);
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });
        next
    }

    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut self.bodies.lock().unwrap())
    }
}

#[tokio::test]
async fn only_the_timer_starts_a_run() {
    set_clock("2026-12-25T12:00:00.000Z");
    let (mut cases, mut allowed) = (0, 0);
    for case in GATE.lines() {
        let case: Value = serde_json::from_str(case).unwrap();
        let cx = without_database(case["secret"].as_str());
        let query = case["query"].as_str().unwrap_or_default();
        let got = ask_with(&cx, Method::GET, query, case["header"].as_str()).await;
        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        assert_eq!(
            got,
            (status, case["body"].as_str().unwrap().to_owned()),
            "{case}"
        );
        cases += 1;
        allowed += usize::from(status == 200);
    }
    assert_eq!((cases, allowed), (161, 27));
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = without_database(Some("word"));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), Some("Bearer word")).await;
        assert_eq!(got, (status, String::new()), "{method}");
    }
}

/// The codes `finalise_awards` cannot answer here, and the pages of a close.
#[test]
fn the_pages_of_a_close() {
    let want = pages(&["a-1".to_owned(), "b".to_owned()]);
    let mut got = Purge::default();
    got.path("/schools");
    got.pattern(Pattern::SchoolAwards);
    got.path("/schools/a-1");
    got.path("/schools/b");
    assert_eq!(got, want);
}

fn database_url() -> String {
    let url = std::env::var("ENO_SCHOOL_AWARDS_CRON_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn run_sql(admin: &mut PgConnection, sql: &str) {
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap();
}

async fn rows(admin: &mut PgConnection, sql: &'static str) -> Value {
    let text: String = sqlx::query_scalar(sql).fetch_one(admin).await.unwrap();
    serde_json::from_str(&text).unwrap()
}

const AWARDS: &str = r#"select coalesce(json_agg(t),'[]')::text from (select year, category, rank, "schoolId", encode(float8send(score), 'hex') as score, up, down, reviews from "SchoolAward" order by year, category, rank) t"#;
const YEARS: &str = r#"select coalesce(json_agg(t),'[]')::text from (select year, "finalisedBy", voters, reviews from "SchoolAwardYear" order by year) t"#;

/// `checkedAt` is the clock of the run on both sides, so the bodies compare byte for byte.
async fn worlds(admin: &mut PgConnection, url: &str) {
    let next = Next::open().await;
    let cx = cx(url, &next.url, Some("word"));
    let (mut runs, mut closed) = (0, 0);
    for world in WORLDS.iter().flat_map(|part| part.lines()) {
        let world: Value = serde_json::from_str(world).unwrap();
        for sql in world["sql"].as_array().unwrap() {
            run_sql(admin, sql.as_str().unwrap()).await;
        }
        for step in world["steps"].as_array().unwrap() {
            if let Some(sql) = step["sql"].as_str() {
                run_sql(admin, sql).await;
                continue;
            }
            let name = format!("{} at {}", world["name"], step["now"]);
            set_clock(step["now"].as_str().unwrap());
            let (status, body) = ask(&cx, Method::GET, Some("Bearer word")).await;
            assert_eq!(u64::from(status), step["status"], "{name} {body}");
            assert_eq!(body, step["body"].as_str().unwrap(), "{name}");
            let purged = &step["purged"];
            let want = if purged["paths"] == json!([]) {
                Vec::new()
            } else {
                closed += 1;
                vec![
                    json!({ "paths": purged["paths"], "patterns": purged["patterns"], "tags": [] }),
                ]
            };
            assert_eq!(next.take(), want, "{name}");
            for (field, sql) in [("awards", AWARDS), ("years", YEARS)] {
                let want: Value = serde_json::from_str(step[field].as_str().unwrap()).unwrap();
                assert_eq!(rows(admin, sql).await, want, "{name} {field}");
            }
            runs += 1;
        }
    }
    assert_eq!((runs, closed), (29, 12));
    println!("compared {runs} runs, {closed} closed a year");
}

/// A world with one school that qualifies.
fn one_school() -> Vec<String> {
    let world: Value = WORLDS
        .iter()
        .flat_map(|part| part.lines())
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|world| world["name"] == "pending outside the window")
        .unwrap();
    let sql = world["sql"].as_array().unwrap().iter();
    sql.map(|sql| sql.as_str().unwrap().to_owned()).collect()
}

async fn seed(admin: &mut PgConnection) {
    for sql in one_school() {
        run_sql(admin, &sql).await;
    }
    set_clock("2027-01-05T00:00:00.000Z");
}

/// The caller leaves while the run waits for the year's lock: the year still closes and the pages are still refreshed.
/// Another run holds that lock the same way, so this is also the second of two at once.
async fn a_caller_that_hangs_up(admin: &mut PgConnection, url: &str) {
    seed(admin).await;
    let next = Next::open().await;
    let cx = cx(url, &next.url, Some("word"));
    run_sql(
        admin,
        "select pg_advisory_lock(hashtext('school-awards:2026'))",
    )
    .await;
    let asked = tokio::time::timeout(
        Duration::from_millis(1500),
        ask(&cx, Method::GET, Some("Bearer word")),
    );
    assert!(asked.await.is_err(), "it did not wait for the lock");
    assert!(next.take().is_empty());
    run_sql(
        admin,
        "select pg_advisory_unlock(hashtext('school-awards:2026'))",
    )
    .await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(next.take().len(), 1);
    assert_eq!(rows(admin, YEARS).await.as_array().unwrap().len(), 1);
}

/// ⛔ A close cannot be taken back, so whoever asks for a dry run gets a refusal and no closed year.
async fn a_dry_run_closes_nothing(admin: &mut PgConnection, url: &str) {
    seed(admin).await;
    let next = Next::open().await;
    let cx = cx(url, &next.url, Some("word"));
    for query in ["?dryRun=1", "?dry", "?hydry=1", "??dry=0"] {
        let got = ask_with(&cx, Method::GET, query, Some("Bearer word")).await;
        assert_eq!(
            got,
            (400, r#"{"error":"bad_request"}"#.to_owned()),
            "{query}"
        );
        assert_eq!(rows(admin, YEARS).await, json!([]), "{query}");
        assert_eq!(rows(admin, AWARDS).await, json!([]), "{query}");
    }
    assert!(next.take().is_empty());
    let (status, body) = ask_with(&cx, Method::GET, "?dry=0", Some("Bearer word")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(rows(admin, YEARS).await.as_array().unwrap().len(), 1);
}

async fn a_refused_refresh_is_still_a_200(admin: &mut PgConnection, url: &str) {
    seed(admin).await;
    let next = Next::open().await;
    next.status.store(400, Ordering::SeqCst);
    let cx = cx(url, &next.url, Some("word"));
    let (status, body) = ask(&cx, Method::GET, Some("Bearer word")).await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains(r#""already":false,"places":1"#), "{body}");
    assert_eq!(next.take().len(), 1);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn runs_as_typescript() {
    let url = database_url();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    worlds(&mut admin, &url).await;
    a_caller_that_hangs_up(&mut admin, &url).await;
    a_refused_refresh_is_still_a_200(&mut admin, &url).await;
    a_dry_run_closes_nothing(&mut admin, &url).await;
    let missing = cx(
        "postgresql://postgres@127.0.0.1:9/none",
        NOWHERE,
        Some("word"),
    );
    assert_eq!(
        ask(&missing, Method::GET, Some("Bearer word")).await,
        (500, r#"{"error":"internal_error"}"#.to_owned())
    );
}
