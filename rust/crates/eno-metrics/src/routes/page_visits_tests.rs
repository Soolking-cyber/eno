#![allow(clippy::unwrap_used)]

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{body::Body, http::Method};
use base64_line::decode;
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use sqlx::{Connection, PgConnection, Row};
use tower::ServiceExt;

use super::*;
use crate::page_visits_store::Ports as StorePorts;

/// What the `POST` of TypeScript asked its limiter, its admin question and its store.
const FIXTURE: &str = include_str!("../../tests/fixtures/area-page-visits-1-route.jsonl");

mod base64_line {
    /// The bodies of the fixture.
    pub fn decode(text: &str) -> Vec<u8> {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bytes = Vec::new();
        let (mut bits, mut count) = (0_u32, 0);
        for c in text.bytes().filter(|c| *c != b'=') {
            let six = ALPHABET.iter().position(|a| *a == c).unwrap();
            bits = (bits << 6) | u32::try_from(six).unwrap();
            count += 6;
            if count >= 8 {
                count -= 8;
                bytes.push(u8::try_from((bits >> count) & 0xff).unwrap());
            }
        }
        bytes
    }
}

#[derive(Deserialize)]
struct Case {
    h: Vec<(String, String)>,
    ip: String,
    b: String,
    admin: Value,
    allow: bool,
    asked: u32,
    limits: Vec<(String, u32)>,
    records: Vec<(String, String)>,
}

fn cases() -> impl Iterator<Item = (&'static str, Case)> {
    FIXTURE
        .lines()
        .skip(1)
        .map(|line| (line, serde_json::from_str(line).unwrap()))
}

/// The admin question: the answer it gives, and how often it was asked.
#[derive(Clone)]
struct Asked {
    admin: bool,
    times: Arc<Mutex<u32>>,
}

impl Who for Asked {
    async fn admin_by_claims(&self, _: &Cx, _: &HeaderMap, _: &str) -> Told {
        *self.times.lock().unwrap() += 1;
        Told {
            admin: self.admin,
            cookies: vec![HeaderValue::from_static("sb=1; Path=/")],
        }
    }
}

const STORE: StorePorts = StorePorts { log: |_, _| {} };

fn cx(database: &str, values: &[(&str, &str)]) -> Cx {
    let values = values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(values)),
    }
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:9/none";
const SITE: [(&str, &str); 2] = [(LIVE, "true"), ("NEXT_PUBLIC_APP_URL", "https://eno.vn")];

fn run<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(work)
}

fn request(method: Method, headers: &[(String, String)], ip: &str, body: Vec<u8>) -> Request {
    let mut request = Request::builder()
        .method(method)
        .uri("/api/page-visits")
        .extension(ClientIp(Arc::from(ip)));
    for (name, value) in headers {
        request = request.header(name, HeaderValue::from_str(value).unwrap());
    }
    request.body(Body::from(body)).unwrap()
}

/// What waits in the store, as page and count.
async fn written(visits: &PageVisits, sql: &mut PgConnection) -> Vec<(String, i64)> {
    visits.flush(now_ms()).await;
    let rows = sqlx::query("delete from page_visits returning page, n::int8")
        .fetch_all(sql)
        .await
        .unwrap();
    let mut rows: Vec<(String, i64)> = rows.iter().map(|row| (row.get(0), row.get(1))).collect();
    rows.sort();
    rows
}

/// What the route asked in one case: the admin question's count, and whether it answered as TypeScript does.
async fn send(visits: &PageVisits, rum: &RumStore, case: &Case) -> (u32, bool) {
    let times = Arc::default();
    let who = Asked {
        admin: case.admin == Value::Bool(true),
        times: Arc::clone(&times),
    };
    let cx = cx(NOWHERE, &SITE);
    let router = routes(who, visits.clone(), rum.clone(), &cx.config).with_state(cx);
    let request = request(Method::POST, &case.h, &case.ip, decode(&case.b));
    let answer = router.oneshot(request).await.unwrap();
    let plain = answer.status() == StatusCode::NO_CONTENT
        && answer.headers()[header::CACHE_CONTROL] == "no-store";
    let times = *times.lock().unwrap();
    // A cookie of the admin question goes on the answer, and none without it.
    let cookie = answer.headers().get(header::SET_COOKIE).is_some();
    (times, plain && cookie == (times > 0))
}

/// What the sender has used of TypeScript's limit before the request: all of it if TypeScript refused it, or else all but one. So a
/// smaller limit of the route refuses too early, and a larger one lets a refused sender through.
fn fill(rum: &RumStore, case: &Case) {
    for (key, per_minute) in &case.limits {
        for _ in 0..*per_minute - u32::from(case.allow) {
            assert!(rum.allow_beacon(key, *per_minute, now_ms()));
        }
    }
}

/// The answer, the admin question and the limiter of every case.
async fn replay() -> (usize, Vec<String>) {
    let db = cx(NOWHERE, &[]).db;
    let mut count = 0;
    let mut wrong = Vec::new();
    for (line, case) in cases() {
        count += 1;
        let visits = PageVisits::with(db.clone(), STORE).unwrap();
        let rum = RumStore::new(db.clone());
        fill(&rum, &case);
        let (asked, plain) = send(&visits, &rum, &case).await;
        // The route has used the last one of this key iff the next call is refused.
        let mut limited = true;
        if case.allow {
            for (key, per_minute) in &case.limits {
                limited &= !rum.allow_beacon(key, *per_minute, now_ms());
            }
        }
        // Each recorded visit is one the store has seen: recording it again does not count.
        let seen = case.records.iter().all(|(page, ip)| {
            let ua = case.h.iter().find(|(name, _)| name == "user-agent");
            let ua = ua.map_or("", |(_, value)| value.as_str());
            !visits.record_visit(page, ip, ua, now_ms())
        });
        if asked != case.asked || !plain || !limited || !seen {
            wrong.push(format!("{line} => {asked} {plain} {limited} {seen}"));
        }
    }
    (count, wrong)
}

#[test]
fn every_case_asks_what_typescript_asks() {
    let (count, wrong) = run(replay());
    assert!(count > 150, "{count}");
    assert!(
        wrong.is_empty(),
        "{} wrong: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
}

/// The tests with a database empty the same table.
static ONE_DATABASE: Mutex<()> = Mutex::new(());

/// The throwaway database, its table empty.
async fn database() -> (Db, PgConnection) {
    let url = std::env::var("PAGE_VISITS_ROUTE_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut sql = PgConnection::connect(&url).await.unwrap();
    sqlx::raw_sql("truncate page_visits; analyze page_visits")
        .execute(&mut sql)
        .await
        .unwrap();
    (cx(&url, &[]).db, sql)
}

/// The pages and counts written for every case are exactly the `recordVisit` calls of TypeScript.
#[test]
#[ignore = "needs a throwaway database"]
fn every_case_counts_what_typescript_counts() {
    let _one = ONE_DATABASE.lock().unwrap();
    run(async {
        let (db, mut sql) = database().await;
        let mut counted = 0;
        for (line, case) in cases() {
            let visits = PageVisits::with(db.clone(), STORE).unwrap();
            let rum = RumStore::new(db.clone());
            fill(&rum, &case);
            send(&visits, &rum, &case).await;
            let mut expected: Vec<(String, i64)> =
                case.records.iter().map(|(p, _)| (p.clone(), 1)).collect();
            expected.sort();
            counted += expected.len();
            assert_eq!(written(&visits, &mut sql).await, expected, "{line}");
        }
        assert!(counted > 60, "{counted}");
    });
}

/// One visit starts both timers: after 30 seconds its row is written, and the limiter has forgotten an address whose minute is over.
#[test]
#[ignore = "needs a throwaway database; takes half a minute"]
fn the_timers_write_and_forget() {
    let _one = ONE_DATABASE.lock().unwrap();
    run(async {
        let (db, mut sql) = database().await;
        let (_, case) = cases().find(|(_, case)| case.records.len() == 1).unwrap();
        let visits = PageVisits::new(db.clone()).unwrap();
        let rum = RumStore::new(db.clone());
        let past = now_ms() - 61_000;
        assert!(rum.allow_beacon("old", 1, past));
        send(&visits, &rum, &case).await;
        for (wait, there) in [(28, 0), (4, 1)] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            let rows: i64 = sqlx::query_scalar("select coalesce(sum(n), 0)::int8 from page_visits")
                .fetch_one(&mut sql)
                .await
                .unwrap();
            assert_eq!(rows, there);
            // A second one in the same minute passes only if the first is forgotten.
            assert_eq!(rum.allow_beacon("old", 1, past), there == 1);
        }
    });
}

#[test]
fn a_service_that_is_not_live_counts_nothing() {
    run(async {
        let (_, case) = cases().find(|(_, case)| !case.records.is_empty()).unwrap();
        for values in [&SITE[1..], &[(LIVE, "1"), SITE[1]]] {
            let cx = cx(NOWHERE, values);
            let times = Arc::default();
            let who = Asked {
                admin: false,
                times: Arc::clone(&times),
            };
            let visits = PageVisits::with(cx.db.clone(), STORE).unwrap();
            let rum = RumStore::new(cx.db.clone());
            let router = routes(who, visits, rum.clone(), &cx.config).with_state(cx);
            let request = request(Method::POST, &case.h, &case.ip, decode(&case.b));
            let answer = router.oneshot(request).await.unwrap();
            assert_eq!(answer.status(), StatusCode::NO_CONTENT);
            assert_eq!(*times.lock().unwrap(), 0);
            for (key, _) in &case.limits {
                assert!(rum.allow_beacon(key, 1, now_ms()));
            }
        }
    });
}

/// There is no way to read a number from outside.
#[test]
fn only_post_is_exported() {
    run(async {
        for (method, status) in [
            (Method::GET, 405),
            (Method::HEAD, 405),
            (Method::OPTIONS, 204),
        ] {
            let cx = cx(NOWHERE, &SITE);
            let who = Asked {
                admin: false,
                times: Arc::default(),
            };
            let visits = PageVisits::with(cx.db.clone(), STORE).unwrap();
            let rum = RumStore::new(cx.db.clone());
            let router = routes(who, visits, rum, &cx.config).with_state(cx);
            let request = request(method, &[], "1", Vec::new());
            let answer = router.oneshot(request).await.unwrap();
            assert_eq!(answer.status().as_u16(), status);
        }
    });
}
