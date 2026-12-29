//! view, availability, publish-attempt, buildings and bulk against `tests/fixtures/area-listings-2-*`, recorded from the TypeScript
//! routes by `w/area-listings-2/oracle/routes.ts` on the rows of `area-listings-2-seed.sql`. There the caller was mocked (its unit
//! is `shared:lib#3`); here a token carries the same `sub` and a stand-in auth server accepts it.
//! `AREA_LISTINGS_2_DB="$(fleetdb area-listings-2)"`: it is emptied.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Mutex;
use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, header},
};
use eno_base::edition::{Edition, EditionConfig};
use eno_bridge::Bridge;
use eno_core::{cx::Config, edition_scope::EditionScope};
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection, Row};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::super::{availability, buildings, bulk, publish_attempt};
use super::*;
use crate::feed_query::Feeds;

const SEED: &str = include_str!("../../tests/fixtures/area-listings-2-seed.sql");

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn person(n: u64) -> String {
    format!("00000000-0000-4000-8000-0000000000{n:02}")
}

/// The bodies the purge route of Next was sent.
type Purged = Arc<Mutex<Vec<String>>>;

/// The auth server, which says the token's own `sub`, and Next's purge route, which keeps what it is told.
async fn stand_in(purged: Purged) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let purged = purged.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(stream.read_u8().await.unwrap());
                }
                let head = String::from_utf8(head).unwrap();
                let value = |name: &str| {
                    head.lines().find_map(|line| {
                        let (key, value) = line.split_once(':')?;
                        key.eq_ignore_ascii_case(name).then(|| value.trim())
                    })
                };
                let size = value("content-length").map_or(0, |n| n.parse().unwrap());
                let mut body = vec![0; size];
                stream.read_exact(&mut body).await.unwrap();
                let answer = if head.starts_with("POST /api/internal/purge") {
                    purged
                        .lock()
                        .unwrap()
                        .push(String::from_utf8(body).unwrap());
                    "{}".to_owned()
                } else {
                    let token = value("authorization").unwrap_or_default();
                    let claims = token.split('.').nth(1).unwrap_or_default();
                    let claims: Value =
                        serde_json::from_slice(&base64::decode_lenient(claims)).unwrap_or_default();
                    json!({ "id": claims["sub"], "email": "a@example.test" }).to_string()
                };
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{answer}",
                    answer.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            });
        }
    });
    base
}

struct Run {
    url: String,
    admin: PgConnection,
    purged: Purged,
    base: String,
}

impl Run {
    async fn seed(&mut self) {
        for statement in SEED.split(";\u{1e}\n").filter(|s| !s.trim().is_empty()) {
            sqlx::query(AssertSqlSafe(statement.to_owned()))
                .execute(&mut self.admin)
                .await
                .unwrap();
        }
        self.purged.lock().unwrap().clear();
    }

    async fn run(&mut self, statement: &str) {
        sqlx::query(AssertSqlSafe(statement.to_owned()))
            .execute(&mut self.admin)
            .await
            .unwrap();
    }

    fn cx(&self) -> Cx {
        let config = DbConfig::new(&self.url).unwrap().role_check(RoleCheck::Off);
        let settings = [
            ("NEXT_PUBLIC_SUPABASE_URL", self.base.as_str()),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
            ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
        ];
        Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new(&self.base, &"s".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(
                settings.map(|(name, value)| (name.to_owned(), value.to_owned())),
            )),
        }
    }

    async fn funnel(&mut self) -> Value {
        let rows: Vec<(String, i32)> = sqlx::query_as(
            r#"SELECT outcome, count::int FROM publish_funnel ORDER BY outcome COLLATE "C""#,
        )
        .fetch_all(&mut self.admin)
        .await
        .unwrap();
        json!(rows)
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub });
    format!(
        "Bearer {}.{}.c2ln",
        part(json!({ "alg": "HS256" })),
        part(claims)
    )
}

async fn send(
    routes: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    who: Option<u64>,
    body: &str,
) -> (u16, Option<String>, String) {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        let value = header::HeaderValue::from_bytes(value.as_bytes()).unwrap();
        request = request.header(*name, value);
    }
    if let Some(who) = who {
        request = request.header(header::AUTHORIZATION, bearer(&person(who)));
    }
    let mut request = request.body(Body::from(body.to_owned())).unwrap();
    let address = headers
        .iter()
        .find(|(name, _)| *name == "cf-connecting-ip")
        .map_or("9.9.9.9", |(_, value)| value);
    request.extensions_mut().insert(ClientIp(address.into()));
    let answer = routes.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let cache = answer.headers().get(header::CACHE_CONTROL);
    let cache = cache.map(|v| v.to_str().unwrap().to_owned());
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, cache, String::from_utf8(body.to_vec()).unwrap())
}

fn answer_of_next() -> Response {
    axum::http::StatusCode::MISDIRECTED_REQUEST.into_response()
}

async fn view(run: &mut Run) {
    run.seed().await;
    let cx = run.cx();
    let routes = routes(answer_of_next).with_state(cx.clone());
    for case in lines(include_str!(
        "../../tests/fixtures/area-listings-2-view.jsonl"
    )) {
        let id = case[0].as_str().unwrap();
        let mut headers = Vec::new();
        for (name, value) in [("user-agent", &case[1]), ("cf-connecting-ip", &case[2])] {
            if let Some(value) = value.as_str() {
                headers.push((name, value));
            }
        }
        let uri = format!("/api/listings/{id}/view");
        let (status, _, body) =
            send(&routes, Method::POST, &uri, &headers, case[3].as_u64(), "").await;
        assert_eq!(
            (json!(status), json!(body)),
            (case[4].clone(), case[5].clone()),
            "{case}"
        );
        let views: Option<i32> = sqlx::query_scalar(r#"SELECT views FROM "Listing" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&mut run.admin)
            .await
            .unwrap();
        assert_eq!(json!(views), case[6], "{case}");
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// The same, but for `confirmed`: the two updates run at the same time and a bumped row is counted again when the second starts
/// after the first has committed, so TypeScript answers anything from the rows to the rows plus the bumped ones.
fn same_answer(answer: &str, case: &Value) {
    let mut got: Value = serde_json::from_str(answer).unwrap();
    let mut want: Value = serde_json::from_str(case[3].as_str().unwrap()).unwrap();
    if want["confirmed"].as_u64().is_some_and(|n| n > 0) {
        let rows = case[6]["rows"].as_array().unwrap();
        let count = |i: usize| rows.iter().filter(|row| row[i] == true).count() as u64;
        // [id, status, sold, bumped, confirmed, touched]
        let (bumped, confirmed) = (count(3), count(4));
        for answer in [&got, &want] {
            let n = answer["confirmed"].as_u64().unwrap();
            assert!((confirmed..=confirmed + bumped).contains(&n), "{case}");
        }
        got["confirmed"] = Value::Null;
        want["confirmed"] = Value::Null;
    }
    assert_eq!(got.to_string(), want.to_string(), "{case}");
}

async fn availability_cases(run: &mut Run) {
    for case in lines(include_str!(
        "../../tests/fixtures/area-listings-2-availability.jsonl"
    )) {
        run.seed().await;
        let cx = run.cx();
        let routes = availability::routes().with_state(cx.clone());
        let (who, body) = (case[0].as_u64(), case[1].as_str().unwrap());
        let uri = "/api/listings/availability";
        let (status, _, answer) = send(&routes, Method::POST, uri, &[], who, body).await;
        assert_eq!(json!(status), case[2], "{case}");
        same_answer(&answer, &case);
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        let mut purged: Vec<String> = Vec::new();
        for body in run.purged.lock().unwrap().iter() {
            let body: Value = serde_json::from_str(body).unwrap();
            let paths = body["paths"].as_array().unwrap().iter();
            purged.extend(paths.map(|p| p.as_str().unwrap().to_owned()));
        }
        purged.sort();
        assert_eq!(json!(purged), case[4], "{case}");
        let rows = sqlx::query(
            r#"SELECT id, status, "soldAt" IS NOT NULL, "postedAt" > now() - interval '1 hour',
                      "availabilityConfirmedAt" IS NOT NULL, "updatedAt" > now() - interval '1 hour'
               FROM "Listing" WHERE id LIKE 's%' ORDER BY id COLLATE "C""#,
        )
        .fetch_all(&mut run.admin)
        .await
        .unwrap();
        let changed: Vec<Value> = rows
            .iter()
            .map(|row| {
                let flag = |i: usize| row.get::<bool, _>(i);
                let flags = [flag(2), flag(3), flag(4), flag(5)];
                let line = json!([
                    row.get::<String, _>(0),
                    row.get::<String, _>(1),
                    flags[0],
                    flags[1],
                    flags[2],
                    flags[3]
                ]);
                (flags.contains(&true), line)
            })
            .filter_map(|(changed, line)| changed.then_some(line))
            .collect();
        assert_eq!(json!(changed), case[6]["rows"], "{case}");
        let skips: Option<i32> = match who {
            None => None,
            Some(who) => sqlx::query_scalar(
                r#"SELECT "availabilitySkips" FROM "Profile" WHERE id = $1::uuid"#,
            )
            .bind(person(who))
            .fetch_optional(&mut run.admin)
            .await
            .unwrap(),
        };
        assert_eq!(json!(skips), case[6]["skips"], "{case}");
    }
}

async fn publish_attempts(run: &mut Run) {
    run.seed().await;
    let cx = run.cx();
    let routes = publish_attempt::routes().with_state(cx.clone());
    let uri = "/api/listings/publish-attempt";
    for case in lines(include_str!(
        "../../tests/fixtures/area-listings-2-attempt.jsonl"
    )) {
        run.run("TRUNCATE publish_funnel").await;
        run.run("TRUNCATE rl_window").await;
        let body = case[1].as_str().unwrap();
        let mut headers: Vec<(&str, &str)> = Vec::new();
        let times = case[0]["times"].as_str().map(|n| n.parse::<u32>().unwrap());
        if times.is_none() {
            for (name, value) in case[0].as_object().unwrap() {
                headers.push((name.as_str(), value.as_str().unwrap()));
            }
        }
        for _ in 0..times.unwrap_or(1) {
            let (status, _, answer) = send(&routes, Method::POST, uri, &headers, None, body).await;
            assert_eq!(
                (json!(status), answer.as_str()),
                (case[2].clone(), ""),
                "{case}"
            );
        }
        // A number beyond a double is a body nobody can read (decision 21); JavaScript reads it as Infinity.
        let want = if body.contains("1e999") {
            json!([])
        } else {
            case[3].clone()
        };
        assert_eq!(run.funnel().await, want, "{case}");
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// Projects with the same count come in the order the database happens to give them in TypeScript, and by their key here: both
/// sides are put by key within a count, after the counts have been seen to fall.
fn ties_apart(case: &Value) -> Value {
    let mut case = case.clone();
    let mut body: Value = serde_json::from_str(case[3].as_str().unwrap()).unwrap();
    let pins = body["buildings"].as_array_mut().unwrap();
    let count = |pin: &Value| pin["count"].as_u64().unwrap();
    assert!(pins.windows(2).all(|two| count(&two[0]) >= count(&two[1])));
    pins.sort_by_key(|pin| {
        (
            std::cmp::Reverse(count(pin)),
            pin["key"].as_str().unwrap().to_owned(),
        )
    });
    case[3] = json!(body.to_string());
    case
}

async fn building_pins(run: &mut Run) {
    run.seed().await;
    let cx = run.cx();
    let edition = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    let feeds = Feeds::new(&cx, EditionScope::new(cx.db.clone(), &edition));
    let routes = buildings::routes(feeds).with_state(cx.clone());
    let mut wrong = Vec::new();
    for case in lines(include_str!(
        "../../tests/fixtures/area-listings-2-buildings.jsonl"
    )) {
        let query = case[0].as_str().unwrap().replace(' ', "%20");
        let uri = format!(
            "/api/listings/buildings?{}",
            query.replace('ậ', "%E1%BA%AD")
        );
        let (status, cache, body) = send(&routes, Method::GET, &uri, &[], None, "").await;
        let got = json!([case[0], status, cache, body]);
        if ties_apart(&got) != ties_apart(&case) {
            wrong.push(format!("{got}\n{case}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

async fn bulk_refusals(run: &mut Run) {
    let cases = lines(include_str!(
        "../../tests/fixtures/area-listings-2-bulk.jsonl"
    ));
    run.seed().await;
    let cx = run.cx();
    let routes = bulk::routes().with_state(cx.clone());
    let uri = "/api/listings/bulk";
    for case in cases.iter().filter(|case| case[0] != "core") {
        let who = case[0].as_u64();
        let body = case[1].as_str().unwrap();
        // The two that follow a run of calls: the same run first.
        let (before, body) = match body {
            "eleventh" => (10, "{}"),
            "thirteenth" => (12, "{}"),
            body => {
                run.seed().await;
                (0, body)
            }
        };
        if before > 0 {
            run.run("TRUNCATE rl_window").await;
        }
        for _ in 0..before {
            send(&routes, Method::POST, uri, &[], who, body).await;
        }
        let (status, _, answer) = send(&routes, Method::POST, uri, &[], who, body).await;
        assert_eq!(
            (json!(status), json!(answer)),
            (case[2].clone(), case[3].clone()),
            "{case}"
        );
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// The visitor leaves while a write waits for `table`; then the way is free and everything still running comes to its end.
async fn leaves(run: &mut Run, table: &str, routes: Router<Cx>, uri: &str, body: &str) {
    run.seed().await;
    let cx = run.cx();
    let routes = routes.with_state(cx.clone());
    let mut lock = PgConnection::connect(&run.url).await.unwrap();
    let mut held = lock.begin().await.unwrap();
    let statement = format!(r#"LOCK TABLE "{table}" IN ACCESS EXCLUSIVE MODE"#);
    sqlx::query(AssertSqlSafe(statement))
        .execute(&mut *held)
        .await
        .unwrap();
    let headers = [("user-agent", "Mozilla/5.0 Chrome/130")];
    tokio::select! {
        answer = send(&routes, Method::POST, uri, &headers, None, body) => panic!("{answer:?}"),
        () = waits(&mut run.admin) => {}
    }
    held.rollback().await.unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// Until a statement of this database waits for a lock.
async fn waits(admin: &mut PgConnection) {
    let sql = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')";
    for _ in 0..500 {
        if sqlx::query_scalar(sql)
            .fetch_one(&mut *admin)
            .await
            .unwrap()
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("nothing waits for the lock");
}

/// Next runs a handler to its end when the visitor has gone (decision 48).
async fn a_visitor_who_leaves(run: &mut Run) {
    let uri = "/api/listings/v-other/view";
    leaves(run, "Listing", routes(answer_of_next), uri, "").await;
    let views: i32 = sqlx::query_scalar(r#"SELECT views FROM "Listing" WHERE id = 'v-other'"#)
        .fetch_one(&mut run.admin)
        .await
        .unwrap();
    let uri = "/api/listings/publish-attempt";
    let body = r#"{"outcome":"client_missing_fields","fields":["photo"]}"#;
    leaves(run, "publish_funnel", publish_attempt::routes(), uri, body).await;
    let missing = format!("{}photo", crate::publish_funnel_codes::MISSING_FIELD_PREFIX);
    assert_eq!(
        (views, run.funnel().await),
        (1, json!([["client_missing_fields", 1], [missing, 1]]))
    );
}

/// `AREA_LISTINGS_2_DB`, which is emptied.
async fn start() -> Run {
    let url = std::env::var("AREA_LISTINGS_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let purged = Purged::default();
    Run {
        admin: PgConnection::connect(&url).await.unwrap(),
        base: stand_in(purged.clone()).await,
        purged,
        url,
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_routes_as_typescript() {
    let mut run = start().await;
    a_visitor_who_leaves(&mut run).await;
    view(&mut run).await;
    availability_cases(&mut run).await;
    publish_attempts(&mut run).await;
    building_pins(&mut run).await;
    bulk_refusals(&mut run).await;
}
