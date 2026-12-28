//! Both route files against what TypeScript answered and left behind (`fixtures/saved-listings-routes.jsonl`), through the real routers, with
//! an auth server of this machine. The throwaway database is named by `AREA_SAVED_LISTINGS_1_DB`.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use axum::{
    body::{Body as Sent, to_bytes},
    handler::Handler,
    http::{HeaderMap, Method},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck, sqlx};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::saved_listings_price_alerts;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";
const ALERTS: &str = "/api/saved-listings/price-alerts";
const HANDLERS: [(&str, &str); 4] = [
    ("GET", PATH),
    ("POST", PATH),
    ("GET", ALERTS),
    ("POST", ALERTS),
];
const EMPTY: &str = r#"SET session_replication_role = replica;
    TRUNCATE "Profile", "SavedListing", "Listing", "Seller", "Category", compliance_audit, rl_window CASCADE;
    SET session_replication_role = origin"#;
const WORLD: &str = include_str!("../../tests/fixtures/saved-listings-world.sql");
const CASES: &str = include_str!("../../tests/fixtures/saved-listings-routes.jsonl");
/// One database for the two replays.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A server on this machine that gives every request the same answer.
fn auth_server(id: &str) -> String {
    let body = json!({ "id": id }).to_string();
    let size = body.len();
    let answer =
        format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut one = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                got.push(one[0]);
            }
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

fn cx(database: &str, auth: Option<&str>) -> Cx {
    cx_in("production", database, auth)
}

fn cx_in(node_env: &str, database: &str, auth: Option<&str>) -> Cx {
    let mut settings = vec![
        ("NODE_ENV", node_env),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL", auth));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    }
    let settings = settings.into_iter();
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(CLOSED, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file. The session has the id of its
/// person.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub }));
    format!("Bearer {head}.{claims}.c2ln")
}

fn stopped() -> DbTime {
    DbTime::from_millis(1_780_000_000_000).unwrap()
}

fn app(cx: &Cx) -> Router {
    routes_at(stopped)
        .merge(saved_listings_price_alerts::routes())
        .with_state(cx.clone())
}

async fn send(
    app: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    named: &[String],
    body: Option<String>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, token);
    }
    for name in named {
        request = request.header("x-eno-acting-account", name);
    }
    let body = body.map_or_else(Sent::empty, Sent::from);
    let mut request = request.body(body).unwrap();
    request
        .extensions_mut()
        .insert(ClientIp("203.0.113.9".into()));
    let answer = Handler::call(any_service(app.clone()), request, ()).await;
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn a_guest_is_refused_by_all_four() {
    let app = app(&cx(NOWHERE, Some(CLOSED)));
    for (method, path) in HANDLERS {
        let (status, head, body) = send(&app, method, path, None, &[], Some("{".into())).await;
        assert_eq!(
            (status, &*body),
            (401, r#"{"error":"auth_required"}"#),
            "{method} {path}"
        );
        assert!(!head.contains_key(header::CACHE_CONTROL));
    }
}

#[tokio::test]
async fn without_sign_in_settings_it_is_an_internal_error() {
    let app = app(&cx(NOWHERE, None));
    for (method, path) in HANDLERS {
        let (status, _, body) = send(&app, method, path, Some(&bearer(P)), &[], None).await;
        assert_eq!(
            (status, &*body),
            (500, r#"{"error":"internal_error"}"#),
            "{method} {path}"
        );
    }
}

#[test]
fn a_body_is_refused_where_typescript_refuses_it() {
    let cases = include_str!("../../tests/fixtures/saved-listings-bodies.jsonl");
    assert!(cases.lines().count() > 300);
    for line in cases.lines() {
        let (body, ok): (String, bool) = serde_json::from_str(line).unwrap();
        let parsed = js_compat::json::parse_bytes(body.as_bytes()).ok();
        let parsed = parsed.as_ref().and_then(parse);
        assert_eq!(parsed.is_some(), ok, "{line}");
    }
}

#[derive(Deserialize)]
struct Step {
    r: String,
    m: String,
    b: Option<String>,
    pad: Option<usize>,
    /// Absent: P. `null`: a guest.
    #[serde(default, deserialize_with = "present")]
    u: Option<Option<String>>,
    #[serde(default)]
    h: Vec<String>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: Vec<String>,
    steps: Vec<Step>,
    #[serde(default)]
    away: bool,
    #[serde(default)]
    store: bool,
    answers: Vec<(u16, Option<String>, bool, String)>,
    rows: Vec<(String, String, String)>,
    count: i64,
    audit: Vec<(String, String, String)>,
}

async fn run(sql: &mut PgConnection, statement: &str) {
    sqlx::raw_sql(AssertSqlSafe(statement.to_owned()))
        .execute(sql)
        .await
        .unwrap();
}

/// `retryAfterSeconds` depends on the clock.
fn settled(body: &str) -> String {
    match body.split_once(r#""retryAfterSeconds":"#) {
        Some((before, after)) => {
            let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
            format!(r#"{before}"retryAfterSeconds":N{rest}"#)
        }
        None => body.to_owned(),
    }
}

/// The throwaway database, and the login the routes use there: the one with the rights of `oracle/grants.toml` if there is one.
fn database() -> (String, String) {
    let url = std::env::var("AREA_SAVED_LISTINGS_1_DB").unwrap();
    let (before, name) = url.split_once('@').unwrap();
    assert!(
        before == "postgresql://postgres" && name.starts_with("127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let login = std::env::var("AREA_SAVED_LISTINGS_1_LOGIN").unwrap_or_else(|_| url.clone());
    assert!(login.ends_with(&format!("@{name}")), "another database");
    (url, login)
}

/// The functions the login asks through.
async fn functions(sql: &mut PgConnection) {
    let sessions = "CREATE SCHEMA IF NOT EXISTS auth; CREATE TABLE IF NOT EXISTS auth.sessions (id uuid PRIMARY KEY, user_id uuid NOT NULL)";
    for all in [
        sessions,
        include_str!("../../../../../scripts/rust-login-own-rows.sql"),
        include_str!("../../../../../scripts/rust-login-own-writes.sql"),
    ] {
        sqlx::raw_sql(all).execute(&mut *sql).await.unwrap();
    }
}

/// Everybody is signed in.
const SESSIONS: [&str; 2] = [
    "DELETE FROM auth.sessions",
    r#"INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile""#,
];

/// The cases that reach `lib/price-alerts`, or those that do not.
async fn replay(store: bool) -> usize {
    let (url, login) = database();
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut sql = PgConnection::connect(&url).await.unwrap();
    functions(&mut sql).await;
    let apps = [P, Q].map(|who| app(&cx(&login, Some(&auth_server(who)))));
    let mut steps = 0;
    for line in CASES.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        if case.store != store {
            continue;
        }
        let name = &case.name;
        run(&mut sql, EMPTY).await;
        run(&mut sql, WORLD).await;
        for statement in &case.sql {
            run(&mut sql, statement).await;
        }
        for statement in SESSIONS {
            run(&mut sql, statement).await;
        }
        if case.away {
            run(&mut sql, r#"ALTER TABLE "SavedListing" RENAME TO away"#).await;
        }
        for (n, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            let who = match &step.u {
                None => Some(P),
                Some(u) => u.as_deref(),
            };
            let path = if step.r == "ids" { PATH } else { ALERTS };
            let token = who.map(bearer);
            let body = match step.pad {
                Some(pad) => Some(format!(r#"{{"on":false,"pad":"{}"}}"#, "a".repeat(pad))),
                None => step.b.clone(),
            };
            let app = &apps[usize::from(who == Some(Q))];
            let (status, head, body) =
                send(app, &step.m, path, token.as_deref(), &step.h, body).await;
            let cache = head.get(header::CACHE_CONTROL);
            let got = (
                status,
                cache.map(|v| v.to_str().unwrap().to_owned()),
                head.contains_key(header::RETRY_AFTER),
                settled(&body),
            );
            assert_eq!(&got, expected, "{name}, step {n}");
            steps += 1;
        }
        if case.away {
            run(&mut sql, r#"ALTER TABLE away RENAME TO "SavedListing""#).await;
        }
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT "profileId"::text, "listingId", "createdAt"::text FROM "SavedListing"
               WHERE "listingId" NOT LIKE 'old%' ORDER BY "profileId", "listingId" COLLATE "C""#,
        )
        .fetch_all(&mut sql)
        .await
        .unwrap();
        assert_eq!(rows, case.rows, "{name}");
        let count: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "SavedListing""#)
            .fetch_one(&mut sql)
            .await
            .unwrap();
        assert_eq!(count, case.count, "{name}");
        let audit: Vec<(String, String, String)> = sqlx::query_as(
            r#"SELECT action, "subjectId", detail::text FROM compliance_audit ORDER BY id"#,
        )
        .fetch_all(&mut sql)
        .await
        .unwrap();
        assert_eq!(audit, case.audit, "{name}");
    }
    steps
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_routes_answer_and_leave_what_typescript_does() {
    assert!(replay(false).await > 60);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_switch_saves_what_typescript_saves() {
    assert!(replay(true).await >= 10);
}

/// `route()` leaves the limit out under `next dev`, and nowhere else.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_a_development_server_has_no_limit() {
    let (url, login) = database();
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut sql = PgConnection::connect(&url).await.unwrap();
    functions(&mut sql).await;
    // An account that has used up its hour.
    let mut cases = CASES
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    let spent = cases.find(|case: &Case| case.name == "limit counts bad bodies");
    let spent = spent.unwrap();
    let auth = auth_server(P);
    for (node_env, expected) in [("production", 429), ("test", 429), ("development", 200)] {
        run(&mut sql, EMPTY).await;
        run(&mut sql, WORLD).await;
        for statement in &spent.sql {
            run(&mut sql, statement).await;
        }
        for statement in SESSIONS {
            run(&mut sql, statement).await;
        }
        let app = app(&cx_in(node_env, &login, Some(&auth)));
        for (step, expected) in spent.steps.iter().zip([400, expected]) {
            let (status, ..) =
                send(&app, "POST", PATH, Some(&bearer(P)), &[], step.b.clone()).await;
            assert_eq!(status, expected, "{node_env}");
        }
    }
}
