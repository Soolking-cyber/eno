//! The five routes under `/api/push/` against what TypeScript answered and left in the tables (`oracle/route.ts`). There the caller was
//! mocked; here a token carries the same `sub` and a stand-in auth server takes it.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderValue, Method},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::{
    push_native_subscribe, push_native_unsubscribe, push_subscription, push_unsubscribe,
};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const FCM: &str = "https://fcm.googleapis.com/fcm/send/";
const ALL: [&str; 5] = [
    "native-subscribe",
    "native-unsubscribe",
    "subscribe",
    "unsubscribe",
    "subscription",
];

/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A server on this machine: `answer` gives the whole answer.
fn server(answer: impl Fn() -> String + Send + 'static) -> String {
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
            stream.write_all(answer().as_bytes()).unwrap();
        }
    });
    base
}

fn reply(more: &str, body: &Value) -> String {
    let body = body.to_string();
    let size = body.len();
    format!(
        "HTTP/1.1 200 X\r\n{more}Content-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
    )
}

fn cx(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = auth.map(|auth| {
        [
            ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.to_owned()),
            (
                "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(),
                "k".to_owned(),
            ),
        ]
    });
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.into_iter().flatten())),
    }
}

/// Made here, so that no file holds text in the shape of a token.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub });
    format!(
        "{}.{}.{}",
        part(json!({ "alg": "HS256" })),
        part(claims),
        part(json!("s"))
    )
}

fn request(route: &str, sub: Option<&str>, body: impl Into<Body>) -> Request {
    let request = Request::post(format!("/api/push/{route}"));
    let request = match sub {
        Some(sub) => request.header(header::AUTHORIZATION, format!("Bearer {}", token(sub))),
        None => request,
    };
    request.body(body.into()).unwrap()
}

async fn ask(cx: &Cx, mut request: Request) -> (u16, HeaderMap, String) {
    request
        .extensions_mut()
        .insert(ClientIp("203.0.113.9".into()));
    let all = routes()
        .merge(push_unsubscribe::routes())
        .merge(push_subscription::routes())
        .merge(push_native_subscribe::routes())
        .merge(push_native_unsubscribe::routes());
    let answer = Handler::call(any_service(all.with_state(cx.clone())), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn only_post_is_exported() {
    let cx = cx(NOWHERE, Some(CLOSED), CLOSED);
    for route in ALL {
        for (method, expected) in [
            (Method::GET, 405),
            (Method::HEAD, 405),
            (Method::PUT, 405),
            (Method::PATCH, 405),
            (Method::DELETE, 405),
            (Method::OPTIONS, 204),
        ] {
            let mut asked = request(route, None, Body::empty());
            *asked.method_mut() = method.clone();
            let (status, head, body) = ask(&cx, asked).await;
            assert_eq!((status, body.as_str()), (expected, ""), "{method} {route}");
            if method == Method::OPTIONS {
                assert_eq!(head[header::ALLOW], "OPTIONS, POST");
            }
        }
    }
}

/// `createSupabaseServer()` throws without settings; `getCurrentProfileId()` catches that.
#[tokio::test]
async fn without_sign_in_or_database() {
    let auth = server(|| reply("", &json!({ "id": P })));
    let unset = cx(NOWHERE, None, CLOSED);
    let no_database = cx(NOWHERE, Some(&auth), CLOSED);
    let down = cx(NOWHERE, Some(CLOSED), CLOSED);
    for route in ALL {
        let own = route == "subscription";
        let failed = (500, r#"{"error":"internal_error"}"#);
        let refused = (401, r#"{"error":"auth_required"}"#);
        let unread = (400, r#"{"error":"Invalid body"}"#);
        for (cx, expected) in [
            (&unset, if own { refused } else { failed }),
            (&down, refused),
            (&no_database, if own { unread } else { failed }),
        ] {
            let (status, head, body) = ask(cx, request(route, Some(P), "not json")).await;
            assert_eq!((status, body.as_str()), expected, "{route}");
            assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
        }
    }
}

/// Only Next ends or refreshes a session, and what it sets reaches the browser with a refusal too.
#[tokio::test]
async fn an_ended_session_is_cleared_on_a_401() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = server(move || {
        let set = format!("Set-Cookie: {cleared}\r\n");
        reply(&set, &json!({ "userId": null }))
    });
    let session = json!({
        "access_token": "old", "refresh_token": "r", "token_type": "bearer", "expires_in": 3600, "expires_at": 1000, "user": { "id": P }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    let cookie = HeaderValue::try_from(format!("sb-127-auth-token=base64-{session}")).unwrap();
    let cx = cx(NOWHERE, Some(CLOSED), &next);
    for route in ALL {
        let mut asked = request(route, None, "{}");
        asked.headers_mut().insert(header::COOKIE, cookie.clone());
        let (status, head, _) = ask(&cx, asked).await;
        assert_eq!(status, 401, "{route}");
        assert_eq!(head[header::SET_COOKIE], cleared, "{route}");
    }
}

/// `node:http` keeps the first of a header that is sent twice (`oracle/agent.ts`).
#[test]
fn the_first_user_agent_counts() {
    let mut headers = HeaderMap::new();
    assert_eq!(user_agent(&headers), None);
    for agent in ["one", "two"] {
        headers.append(header::USER_AGENT, HeaderValue::from_static(agent));
    }
    assert_eq!(user_agent(&headers).as_deref(), Some("one"));
}

/// Header values and bodies hold one byte in each character.
#[derive(Deserialize)]
struct Case {
    route: String,
    /// Null: a guest. Not named: `P`.
    #[serde(default = "usual")]
    sub: Option<String>,
    #[serde(default)]
    acting: Vec<String>,
    agent: Option<String>,
    body: String,
    status: u16,
    text: String,
    /// Rows that were there and are not now, or not as they were.
    #[serde(default)]
    gone: Vec<String>,
    #[serde(default)]
    came: Vec<String>,
}

fn usual() -> Option<String> {
    Some(P.to_owned())
}

#[derive(Deserialize)]
struct Head {
    empty: String,
    state: String,
    start: Vec<String>,
}

fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

impl Case {
    /// What Rust answers on purpose (DECISIONS-2 27). None: a failure of the database that stays one.
    fn instead(&self) -> Option<(u16, String)> {
        let body = js_compat::json::parse_bytes(&latin1(&self.body)).unwrap();
        let written = body.to_string();
        let crafted = body.is_null() || written.contains("toString") || written.contains(r"\u0000");
        if !crafted {
            return None;
        }
        let me = self.sub.as_deref().unwrap();
        Some(match self.route.as_str() {
            _ if body.is_null() => (400, r#"{"error":"Invalid body"}"#.to_owned()),
            "native-subscribe" => (400, r#"{"error":"invalid_token"}"#.to_owned()),
            "subscribe" => (400, r#"{"error":"invalid_subscription"}"#.to_owned()),
            "subscription" => (
                200,
                format!(r#"{{"me":"{me}","mine":false,"known":false}}"#),
            ),
            _ => (200, r#"{"ok":true}"#.to_owned()),
        })
    }

    fn request(&self) -> Request {
        let mut request = request(&self.route, self.sub.as_deref(), latin1(&self.body));
        // Space around a value never reaches a route: hyper takes it off, as `Headers` does.
        let value =
            |text: &str| HeaderValue::from_bytes(&latin1(text.trim_matches([' ', '\t']))).unwrap();
        for name in &self.acting {
            request
                .headers_mut()
                .append("x-eno-acting-account", value(name));
        }
        if let Some(agent) = &self.agent {
            request
                .headers_mut()
                .insert(header::USER_AGENT, value(agent));
        }
        request
    }
}

/// The owner's connection to the throwaway database: three tables are emptied.
async fn bench() -> (String, PgConnection) {
    let url = std::env::var("AREA_PUSH_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let connection = PgConnection::connect(&url).await.unwrap();
    (url, connection)
}

async fn run(connection: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(connection).await.unwrap();
}

/// `AREA_PUSH_1_DB` is `W/bin/fleetdb area-push-1`. `AREA_PUSH_1_FULL=<file>`: the whole recording too.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let asked: Arc<Mutex<String>> = Arc::default();
    let who = asked.clone();
    let auth = server(move || reply("", &json!({ "id": *who.lock().unwrap() })));
    let cx = cx(&url, Some(&auth), CLOSED);
    let mut files = vec![
        include_str!("../../tests/fixtures/area-push-1-native.jsonl").to_owned(),
        include_str!("../../tests/fixtures/area-push-1-subscribe.jsonl").to_owned(),
        include_str!("../../tests/fixtures/area-push-1-browser.jsonl").to_owned(),
    ];
    if let Ok(file) = std::env::var("AREA_PUSH_1_FULL") {
        files.push(std::fs::read_to_string(file).unwrap());
    }
    let (mut count, mut other, mut wrong) = (0, 0, Vec::new());
    for file in files {
        let file = file.replace('§', FCM);
        let mut lines = file.lines();
        let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
        for line in lines {
            let case: Case = serde_json::from_str(line).unwrap();
            run(&mut admin, &head.empty).await;
            // Only the token holds a `sub` that is no uuid: the auth server knows no such account.
            let account = match case.sub.as_deref() {
                Some(sub) if case.route != "subscription" => sub,
                _ => P,
            };
            account.clone_into(&mut asked.lock().unwrap());
            let (status, headers, text) = ask(&cx, case.request()).await;
            let mut expected = (case.status, case.text.clone());
            if case.status == 500
                && let Some(instead) = case.instead()
            {
                expected = instead;
                other += 1;
            }
            if (status, &text) != (expected.0, &expected.1) {
                wrong.push(format!("{line}\n  {status} {text}, not {expected:?}"));
            }
            assert_eq!(headers[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
            assert!(!headers.contains_key(header::SET_COOKIE), "{line}");
            let mut left: Vec<String> = head.start.clone();
            left.retain(|row| !case.gone.contains(row));
            left.extend(case.came);
            left.sort();
            let mut rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(head.state.clone()))
                .fetch_all(&mut admin)
                .await
                .unwrap();
            rows.sort();
            if rows != left {
                wrong.push(format!("{line}\n  {rows:?}"));
            }
            count += 1;
        }
    }
    let first: Vec<_> = wrong.iter().take(20).collect();
    assert!(wrong.is_empty(), "{} wrong: {first:#?}", wrong.len());
    println!("{count} cases, {other} of them not a 500 here");
    assert!(count > 850 && other > 40, "{count} {other}");

    // JavaScript reads these; no page or app sends them.
    P.clone_into(&mut asked.lock().unwrap());
    let long = format!(r#"{{"token":"t"}}{}"#, " ".repeat(MAX_BODY));
    let deep = format!(r#"{{"x":{}{}}}"#, "[".repeat(200), "]".repeat(200));
    for body in [long, deep, r#"{"x":1e400}"#.to_owned()] {
        for route in ALL {
            let (status, _, text) = ask(&cx, request(route, Some(P), body.clone())).await;
            let expected = (400, r#"{"error":"Invalid body"}"#);
            assert_eq!((status, text.as_str()), expected, "{route}");
        }
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// The visitor leaves while the row waits for a lock; it is saved all the same.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves_is_still_subscribed() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let head = include_str!("../../tests/fixtures/area-push-1-subscribe.jsonl");
    let head: Head = serde_json::from_str(head.lines().next().unwrap()).unwrap();
    run(&mut admin, &head.empty).await;
    let auth = server(|| reply("", &json!({ "id": P })));
    let cx = cx(&url, Some(&auth), CLOSED);
    run(&mut admin, r#"BEGIN; LOCK TABLE "PushSubscription""#).await;
    let body = json!({ "endpoint": format!("{FCM}left"), "keys": { "p256dh": "p", "auth": "a" } });
    let asked = ask(&cx, request("subscribe", Some(P), body.to_string()));
    let left = tokio::time::timeout(Duration::from_secs(1), asked).await;
    assert!(left.is_err());
    run(&mut admin, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let rows: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "PushSubscription" WHERE endpoint LIKE '%/left'"#,
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(rows, 1);
}

/// The service's login may use named columns only, and never reads the keys of a browser. What stands in `EXCLUDED` counts as read.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rights_of_the_service_are_enough() {
    const LOGIN: &str = "area_push_1_login";
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let drop_login = format!(
        "DO $$ BEGIN IF to_regrole('{LOGIN}') IS NOT NULL THEN DROP OWNED BY {LOGIN}; DROP ROLE {LOGIN}; END IF; END $$"
    );
    run(&mut admin, &drop_login).await;
    let head = include_str!("../../tests/fixtures/area-push-1-subscribe.jsonl");
    let head: Head = serde_json::from_str(head.lines().next().unwrap()).unwrap();
    run(&mut admin, &head.empty).await;
    // The two tables as in `grants.toml`. `Profile` belongs to who reads the caller.
    let rights = format!(
        r#"CREATE ROLE {LOGIN} LOGIN BYPASSRLS; GRANT USAGE ON SCHEMA public TO {LOGIN};
           GRANT SELECT, INSERT, UPDATE ON "Profile" TO {LOGIN};
           GRANT SELECT (endpoint, "profileId"), INSERT (id, "profileId", endpoint, p256dh, auth, "userAgent", "createdAt"),
             UPDATE ("profileId", p256dh, auth, "userAgent"), DELETE ON "PushSubscription" TO {LOGIN};
           GRANT SELECT (token, "profileId"), INSERT (id, "profileId", token, platform, "createdAt"),
             UPDATE ("profileId", platform), DELETE ON "NativePushToken" TO {LOGIN}"#
    );
    run(&mut admin, &rights).await;
    let auth = server(|| reply("", &json!({ "id": P })));
    let login = url.replace("//postgres@", &format!("//{LOGIN}@"));
    assert_ne!(login, url);
    let cx = cx(&login, Some(&auth), CLOSED);
    let mut wrong = Vec::new();
    for place in ["new", "theirs"] {
        let browser =
            json!({ "endpoint": format!("{FCM}{place}"), "keys": { "p256dh": "p", "auth": "a" } });
        let app = json!({ "token": place, "platform": "android" });
        for (route, body) in [
            ("subscribe", &browser),
            ("subscription", &browser),
            ("unsubscribe", &browser),
            ("native-subscribe", &app),
            ("native-unsubscribe", &app),
        ] {
            let (status, _, text) = ask(&cx, request(route, Some(P), body.to_string())).await;
            let known = format!(r#"{{"me":"{P}","mine":true,"known":true}}"#);
            let expected = if route == "subscription" {
                &known
            } else {
                r#"{"ok":true}"#
            };
            if (status, text.as_str()) != (200, expected) {
                wrong.push(format!("{route} {place}: {status} {text}"));
            }
        }
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let left = r#"SELECT (SELECT count(*) FROM "PushSubscription") + (SELECT count(*) FROM "NativePushToken")"#;
    let left: i64 = sqlx::query_scalar(left)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    run(&mut admin, &drop_login).await;
    assert!(wrong.is_empty(), "{wrong:#?}");
    // Of three rows in each table the one taken over is gone again.
    assert_eq!(left, 4);
}
