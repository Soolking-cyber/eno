//! Answers and rows recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is `shared:lib#3`); here the token
//! carries the same `sub` and a stand-in auth server accepts it.
#![allow(clippy::unwrap_used)]

use std::{net::Ipv4Addr, sync::Arc};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-availability-1-route.jsonl");
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";
const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;

#[derive(Deserialize)]
struct Case {
    /// Left out where TypeScript had `undefined`. Any JSON otherwise, `null` included.
    #[serde(default, deserialize_with = "present")]
    sub: Option<Value>,
    counter: i32,
    body: Option<String>,
    #[serde(default)]
    broken: bool,
    status: u16,
    #[serde(rename = "type")]
    kind: String,
    answer: String,
    /// The counter, and whether `updatedAt` moved: of `P`, then of `Q`.
    rows: Vec<(i32, bool)>,
}

fn present<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

fn cases() -> Vec<Case> {
    let lines = CASES.lines();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// A server on this machine that gives every request the same answer.
async fn server(answer: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply(status: &str, more: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\n{more}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

async fn auth_server() -> String {
    let user = json!({ "id": P, "email": "a@eno.vn" }).to_string();
    server(reply("200 OK", "", &user)).await
}

fn routes_on(database: &str, auth: Option<&str>, next: &str) -> (Router, Db) {
    let mut settings = Vec::new();
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.to_owned()));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), "k".into()));
    }
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    (routes().with_state(cx), db)
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: Option<&Value>) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let mut claims = json!({ "exp": 4_102_444_800_u64 });
    if let Some(sub) = sub {
        claims["sub"] = sub.clone();
        // Each person's session has the person's id, spelled as the auth server does.
        let digits = |sub: &str| sub.replace(|c: char| !c.is_ascii_hexdigit(), "");
        let session = sub
            .as_str()
            .and_then(|sub| Uuid::try_parse(&digits(sub)).ok());
        claims["session_id"] = session.map_or_else(|| sub.clone(), |id| json!(id.to_string()));
    }
    format!("{}.{}.c2ln", part(json!({ "alg": "HS256" })), part(claims))
}

fn bearer(sub: &str) -> String {
    format!("Bearer {}", token(Some(&json!(sub))))
}

async fn send(
    routes: &Router,
    method: Method,
    headers: &[(header::HeaderName, &str)],
    body: &str,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(PATH);
    for (name, value) in headers {
        request = request.header(name, *value);
    }
    let mut request = request.body(Body::from(body.to_owned())).unwrap();
    let visitor = ClientIp(Ipv4Addr::LOCALHOST.to_string().into());
    request.extensions_mut().insert(visitor);
    let answer = routes.clone().oneshot(request).await.unwrap();
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

async fn post_as(routes: &Router, sub: &str) -> (u16, String) {
    let authorization = bearer(sub);
    let headers = [(header::AUTHORIZATION, authorization.as_str())];
    let (status, _, body) = send(routes, Method::POST, &headers, "").await;
    (status, body)
}

#[tokio::test]
async fn nobody_is_a_401_and_writes_nothing() {
    let auth = auth_server().await;
    let (routes, _db) = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    for headers in [
        vec![],
        vec![(header::AUTHORIZATION, "Bearer nonsense")],
        vec![(header::AUTHORIZATION, "bearer x.y.z")],
    ] {
        let (status, head, body) = send(&routes, Method::POST, &headers, "{not json").await;
        assert_eq!((status, body.as_str()), (401, SIGNED_OUT), "{headers:?}");
        assert!(!head.contains_key(header::SET_COOKIE));
    }
}

#[tokio::test]
async fn without_sign_in_settings_nobody_is_signed_in() {
    let (routes, _db) = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    assert_eq!(post_as(&routes, P).await, (401, SIGNED_OUT.to_owned()));
}

#[tokio::test]
async fn only_post_is_exported() {
    let (routes, _db) = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    for method in [
        Method::GET,
        Method::HEAD,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
    ] {
        let (status, _, body) = send(&routes, method.clone(), &[], "").await;
        assert_eq!((status, body.as_str()), (405, ""), "{method}");
    }
    let (status, head, _) = send(&routes, Method::OPTIONS, &[], "").await;
    assert_eq!(status, 204);
    assert_eq!(head[header::ALLOW], "OPTIONS, POST");
}

#[tokio::test]
async fn a_database_that_is_down_answers_zero() {
    let auth = auth_server().await;
    let (routes, _db) = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let expected = r#"{"ok":true,"skips":0}"#.to_owned();
    assert_eq!(post_as(&routes, P).await, (200, expected));
}

/// The cookies Next sends while it looks at an ended session reach the browser, on a refusal too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next_and_its_cookies_go_on_the_answer() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = server(reply(
        "200 OK",
        &format!("Set-Cookie: {cleared}\r\n"),
        r#"{"userId":null}"#,
    ))
    .await;
    let auth = auth_server().await;
    let (routes, _db) = routes_on(NOWHERE, Some(&auth), &next);
    let session = json!({
        "access_token": token(Some(&json!(P))), "refresh_token": "r", "expires_at": 1_000,
        "token_type": "bearer", "user": { "id": P }
    });
    let cookie = format!(
        "sb-127-auth-token=base64-{}",
        base64::encode_url(session.to_string().as_bytes())
    );
    let headers = [(header::COOKIE, cookie.as_str())];
    let (status, head, body) = send(&routes, Method::POST, &headers, "").await;
    assert_eq!((status, body.as_str()), (401, SIGNED_OUT));
    assert_eq!(head[header::SET_COOKIE], cleared);
}

/// `AREA_AVAILABILITY_1_DB` is `W/bin/fleetdb area-availability-1`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = std::env::var("AREA_AVAILABILITY_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut run = async |sql: String| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut owner)
            .await
            .unwrap();
    };
    run(include_str!("../../../../../scripts/rust-login-small-reads.sql").into()).await;
    run(r#"DELETE FROM auth.sessions; DELETE FROM "Profile""#.into()).await;
    run(format!(
        r#"INSERT INTO "Profile" ("id", "unsubscribeToken", "updatedAt") VALUES ('{P}', 't1', '2020-01-01'), ('{Q}', 't2', '2020-01-01');
           INSERT INTO auth.users (id) VALUES ('{P}'), ('{Q}') ON CONFLICT DO NOTHING;
           INSERT INTO auth.sessions (id, user_id) VALUES ('{P}', '{P}'), ('{Q}', '{Q}')"#
    ))
    .await;
    let mut look = PgConnection::connect(&url).await.unwrap();
    let mut rows = async || -> Vec<(i32, bool)> {
        sqlx::query_as(
            r#"SELECT "availabilitySkips", "updatedAt" <> '2020-01-01' FROM "Profile" ORDER BY "id""#,
        )
        .fetch_all(&mut look)
        .await
        .unwrap()
    };
    let auth = auth_server().await;
    // `ENO_SMALL_READS_LOGIN`: the same database with the rights of the service's login (`w/small-reads/oracle/role.sh`).
    let login = std::env::var("ENO_SMALL_READS_LOGIN").unwrap_or_else(|_| url.clone());
    let (routes, _db) = routes_on(&login, Some(&auth), "http://127.0.0.1:1");

    let cases = cases();
    assert_eq!(cases.len(), 45);
    for case in cases {
        let what = format!("sub {:?}, counter {}", case.sub, case.counter);
        run(format!(
            r#"UPDATE "Profile" SET "availabilitySkips" = {}, "updatedAt" = '2020-01-01'"#,
            case.counter
        ))
        .await;
        if case.broken {
            run(r#"ALTER TABLE "Profile" RENAME TO "Profile_x""#.into()).await;
        }
        let authorization = format!("Bearer {}", token(case.sub.as_ref()));
        let headers = [(header::AUTHORIZATION, authorization.as_str())];
        let body = case.body.as_deref().unwrap_or_default();
        let (status, head, answer) = send(&routes, Method::POST, &headers, body).await;
        if case.broken {
            run(r#"ALTER TABLE "Profile_x" RENAME TO "Profile""#.into()).await;
        }
        assert_eq!((status, answer), (case.status, case.answer), "{what}");
        assert_eq!(head[header::CONTENT_TYPE], case.kind.as_str(), "{what}");
        assert_eq!(rows().await, case.rows, "{what}");
    }

    // Two at once: both are counted.
    run(r#"UPDATE "Profile" SET "availabilitySkips" = 0"#.into()).await;
    let (first, second) = tokio::join!(post_as(&routes, P), post_as(&routes, P));
    let mut answers = [first.1, second.1];
    answers.sort();
    assert_eq!(
        answers,
        [r#"{"ok":true,"skips":1}"#, r#"{"ok":true,"skips":2}"#]
    );
    assert_eq!(rows().await[0].0, 2);

    // A session the auth server has ended counts nothing.
    run(format!("DELETE FROM auth.sessions WHERE user_id = '{P}'")).await;
    let answer = post_as(&routes, P).await;
    assert_eq!(answer, (200, r#"{"ok":true,"skips":0}"#.to_owned()));
    assert_eq!(rows().await[0].0, 2);
}
