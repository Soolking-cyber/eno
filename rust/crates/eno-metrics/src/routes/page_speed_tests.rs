#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
};

use axum::{body::Body, http::Method};
use eno_bridge::Bridge;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use serde_json::json;
use sqlx::{Connection, PgConnection};
use tower::ServiceExt;

use super::*;

/// What `oracle/route.test.ts` recorded from the TypeScript route: a head, then one request a line.
const FIXTURE: &str = include_str!("../../tests/fixtures/area-page-speed-1-route.jsonl");

#[derive(Deserialize)]
struct Head {
    good: String,
    /// The usual browser, which the requests write as `@`.
    ua: String,
}

static HEAD: LazyLock<Head> =
    LazyLock::new(|| serde_json::from_str(FIXTURE.lines().next().unwrap()).unwrap());

#[derive(Deserialize)]
struct Case {
    h: HashMap<String, String>,
    s: Option<String>,
    x: Option<Vec<u8>>,
    a: Value,
    allow: bool,
    o: Value,
    asked: bool,
    limited: bool,
}

#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Log>>);

#[derive(Default)]
struct Log {
    admin: bool,
    refuse: bool,
    asked: Vec<String>,
    keys: Vec<String>,
    ops: Vec<Value>,
}

impl Totals for Seen {
    fn allow(&self, key: &str, _: i64) -> bool {
        let mut log = self.0.lock().unwrap();
        log.keys.push(key.to_owned());
        !log.refuse
    }

    fn record(&self, ops: &[RumOp], _: i64) {
        let row = |o: &RumOp| json!([o.family, o.dims, o.bucket, o.delta, o.day]);
        self.0.lock().unwrap().ops.extend(ops.iter().map(row));
    }
}

impl Who for Seen {
    async fn admin_by_claims(&self, _: &Cx, headers: &HeaderMap, ip: &str) -> Told {
        let mut log = self.0.lock().unwrap();
        let cookie = headers.get(header::COOKIE);
        log.asked.push(format!("{ip} {}", cookie.is_some()));
        Told {
            admin: log.admin,
            cookies: ["a=1", "b=2"]
                .into_iter()
                .filter(|_| cookie.is_some())
                .map(HeaderValue::from_static)
                .collect(),
        }
    }
}

/// The route asks the database nothing.
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:9/none";

fn cx(database: &str) -> Cx {
    Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([])),
    }
}

async fn send(
    live: bool,
    seen: &Seen,
    method: Method,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Response {
    let beacon = Beacon {
        who: seen.clone(),
        totals: seen.clone(),
        live,
    };
    ask(&router(beacon), cx(NOWHERE), method, headers, body).await
}

async fn ask(
    router: &Router<Cx>,
    cx: Cx,
    method: Method,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Response {
    let router = router
        .clone()
        .layer(Extension(ClientIp("2001:db8:1:2:3::4".into())))
        .with_state(cx);
    let mut request = Request::builder().method(method).uri("/api/page-speed");
    for (name, value) in headers {
        let value = if *value == "@" { &HEAD.ua } else { *value };
        request = request.header(*name, HeaderValue::from_bytes(value.as_bytes()).unwrap());
    }
    router
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap()
}

fn assert_no_content(answer: &Response) {
    assert_eq!(answer.status(), StatusCode::NO_CONTENT);
    assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn every_recorded_request_counts_as_in_typescript() {
    let mut cases = 0;
    let mut wrong = Vec::new();
    for line in FIXTURE.lines().skip(1) {
        let case: Case = serde_json::from_str(line).unwrap();
        cases += 1;
        let seen = Seen::default();
        {
            let mut log = seen.0.lock().unwrap();
            log.admin = case.a == json!(true);
            log.refuse = !case.allow;
        }
        let headers: Vec<(&str, &str)> = case
            .h
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let body = case.x.unwrap_or_else(|| {
            let text = case.s.as_deref().unwrap_or(&HEAD.good);
            text.as_bytes().to_vec()
        });
        let answer = send(true, &seen, Method::POST, &headers, body).await;
        assert_no_content(&answer);
        let log = seen.0.lock().unwrap();
        let got = (!log.ops.is_empty()).then(|| Value::from(log.ops.clone()));
        let got = got.unwrap_or(Value::Null);
        if got != case.o
            || !log.asked.is_empty() != case.asked
            || !log.keys.is_empty() != case.limited
        {
            wrong.push(format!(
                "{line} => {got} asked {:?} keys {:?}",
                log.asked, log.keys
            ));
        }
    }
    assert!(cases > 170, "{cases}");
    assert!(
        wrong.is_empty(),
        "{} of {cases} wrong: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
}

const USUAL: [(&str, &str); 4] = [
    ("host", "eno.vn"),
    ("origin", "https://eno.vn"),
    ("user-agent", "@"),
    ("content-length", "89"),
];

#[tokio::test]
async fn the_cookies_of_the_admin_check_go_with_the_answer() {
    for admin in [false, true] {
        let seen = Seen::default();
        seen.0.lock().unwrap().admin = admin;
        let headers = [USUAL.as_slice(), &[("cookie", "sb=1")]].concat();
        let body = HEAD.good.clone().into_bytes();
        let answer = send(true, &seen, Method::POST, &headers, body).await;
        assert_no_content(&answer);
        let cookies: Vec<_> = answer
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .collect();
        assert_eq!(cookies, ["a=1", "b=2"]);
        let log = seen.0.lock().unwrap();
        assert_eq!(log.ops.is_empty(), admin);
        // The limiter's key is the sender's /64; the admin check gets the address itself.
        assert_eq!(log.keys, ["2001:db8:1:2::/64"]);
        assert_eq!(log.asked, ["2001:db8:1:2:3::4 true"]);
    }
}

#[tokio::test]
async fn a_service_that_is_not_live_counts_nothing() {
    let seen = Seen::default();
    let body = HEAD.good.clone().into_bytes();
    let answer = send(false, &seen, Method::POST, &USUAL, body).await;
    assert_no_content(&answer);
    let log = seen.0.lock().unwrap();
    assert!(log.ops.is_empty() && log.keys.is_empty() && log.asked.is_empty());
}

#[tokio::test]
async fn only_post_is_a_method_of_the_route() {
    for (method, status) in [
        (Method::GET, StatusCode::METHOD_NOT_ALLOWED),
        (Method::HEAD, StatusCode::METHOD_NOT_ALLOWED),
        (Method::OPTIONS, StatusCode::NO_CONTENT),
    ] {
        let answer = send(true, &Seen::default(), method, &USUAL, Vec::new()).await;
        assert_eq!(answer.status(), status);
    }
}

/// 121 usual beacons of one sender, through [`routes`] and a real [`RumStore`]. Returns how many got past the limiter: only then is the
/// admin check asked.
async fn a_busy_minute(cx: &Cx, rum: &RumStore, live: Option<&str>) -> usize {
    let config = Config::new(live.map(|value| (LIVE.to_owned(), value.to_owned())));
    let seen = Seen::default();
    let router = routes(seen.clone(), rum.clone(), &config);
    for _ in 0..121 {
        let body = HEAD.good.clone().into_bytes();
        let answer = ask(&router, cx.clone(), Method::POST, &USUAL, body).await;
        assert_no_content(&answer);
    }
    seen.0.lock().unwrap().asked.len()
}

#[tokio::test]
async fn the_live_service_admits_120_a_minute() {
    let cx = cx(NOWHERE);
    for (live, admitted) in [
        (Some("true"), 120),
        (None, 0),
        (Some("1"), 0),
        (Some("TRUE"), 0),
        (Some(""), 0),
    ] {
        let rum = RumStore::new(cx.db.clone());
        assert_eq!(a_busy_minute(&cx, &rum, live).await, admitted, "{live:?}");
    }
}

/// `AREA_PAGE_SPEED_1_DB` is `W/bin/fleetdb area-page-speed-1`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rows_are_of_the_marketplace_and_of_today_in_vietnam() {
    let url = std::env::var("AREA_PAGE_SPEED_1_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let empty = sqlx::raw_sql("truncate rum_daily");
    empty.execute(&mut sql).await.unwrap();
    let cx = cx(&url);
    let rum = RumStore::new(cx.db.clone());
    let today = "select (now() at time zone 'Asia/Ho_Chi_Minh')::date::text";
    let before: String = sqlx::query_scalar(today).fetch_one(&mut sql).await.unwrap();
    assert_eq!(a_busy_minute(&cx, &rum, None).await, 0);
    assert_eq!(a_busy_minute(&cx, &rum, Some("true")).await, 120);
    let after: String = sqlx::query_scalar(today).fetch_one(&mut sql).await.unwrap();
    rum.flush(now_ms()).await.unwrap();
    let rows = "select family, edition, day::text, sum(n)::int8 from rum_daily group by 1, 2, 3 order by 1, 3";
    let rows: Vec<(String, String, String, i64)> =
        sqlx::query_as(rows).fetch_all(&mut sql).await.unwrap();
    let mut counts = HashMap::new();
    for (family, edition, day, n) in rows {
        assert_eq!(edition, "marketplace");
        // Midnight may come between two beacons.
        assert!(day == before || day == after, "{day}");
        *counts.entry(family).or_insert(0) += n;
    }
    let expected = ["ttfb", "lcp", "edge"].map(|family| (family.to_owned(), 120));
    assert_eq!(counts, HashMap::from(expected));
}
