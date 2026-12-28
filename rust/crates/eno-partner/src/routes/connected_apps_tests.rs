//! Answers and rows of both routes, recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is `shared:lib#3`);
//! here the token carries the same `sub` and a stand-in auth server accepts it.

use std::net::Ipv4Addr;

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::{super::connected_apps_app, *};

const CASES: [&str; 2] = [
    include_str!("../../tests/fixtures/area-connected-apps-1-cases.jsonl"),
    include_str!("../../tests/fixtures/area-connected-apps-1-random.jsonl"),
];
const LIST: &str = "/api/connected-apps";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";
const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;

/// Owner (p or q), prefix, name, scopes, seller, age in ms, age of the last use, revoked: null, "pending" or an age.
type Row = (
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    Option<i64>,
    Value,
);

#[derive(Deserialize)]
struct Case {
    name: String,
    rows: Vec<Row>,
    steps: Vec<Step>,
    #[serde(default)]
    broken: bool,
    /// Each moment in them as `@` and its age.
    answers: Vec<(u16, String)>,
    /// `revokedAt` of each row: null, "pending", "now" or an age.
    left: Vec<Value>,
}

#[derive(Deserialize)]
struct Step {
    /// Left out where TypeScript had `undefined`. Any JSON otherwise, `null` included.
    #[serde(default, deserialize_with = "present")]
    sub: Option<Value>,
    /// None: the list.
    app: Option<String>,
}

fn present<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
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
    let both = routes().merge(connected_apps_app::routes());
    (both.with_state(cx), db)
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: Option<&Value>) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let mut claims = json!({ "exp": 4_102_444_800_u64 });
    if let Some(sub) = sub {
        claims["sub"] = sub.clone();
    }
    format!("{}.{}.c2ln", part(json!({ "alg": "HS256" })), part(claims))
}

async fn send(
    routes: &Router,
    method: Method,
    path: &str,
    headers: &[(header::HeaderName, &str)],
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    let visitor = ClientIp(Ipv4Addr::LOCALHOST.to_string().into());
    request.extensions_mut().insert(visitor);
    let answer = routes.clone().oneshot(request).await.unwrap();
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

/// The address of an app, every byte that is no letter or digit as `%XX`.
fn item(app: &str) -> String {
    let mut path = format!("{LIST}/");
    for b in app.bytes() {
        if b.is_ascii_alphanumeric() {
            path.push(b.into());
        } else {
            path.push_str(&format!("%{b:02X}"));
        }
    }
    path
}

const BOTH: [(Method, &str); 2] = [
    (Method::GET, LIST),
    (Method::DELETE, "/api/connected-apps/not-an-app"),
];

#[tokio::test]
async fn nobody_is_a_401_before_anything_else() {
    let auth = auth_server().await;
    let signed_in = format!("Bearer {}", token(Some(&json!(P))));
    let (with, _db) = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let (without, _db) = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    for (method, path) in BOTH {
        for (routes, authorization) in [
            (&with, None),
            (&with, Some("Bearer nonsense")),
            (&with, Some("bearer x.y.z")),
            (&without, Some(&*signed_in)),
        ] {
            let headers: Vec<_> = authorization
                .map(|token| (header::AUTHORIZATION, token))
                .into_iter()
                .collect();
            let (status, head, body) = send(routes, method.clone(), path, &headers).await;
            assert_eq!((status, &*body), (401, SIGNED_OUT), "{method}");
            assert!(!head.contains_key(header::SET_COOKIE));
        }
    }
}

/// The limiter then lets everyone through, so an address that is wrong is still told so. One that is no text is wrong too.
#[tokio::test]
async fn a_database_that_is_down_is_a_500() {
    let auth = auth_server().await;
    let (routes, _db) = routes_on(NOWHERE, Some(&auth), "http://127.0.0.1:1");
    let authorization = format!("Bearer {}", token(Some(&json!(P))));
    let headers = [(header::AUTHORIZATION, &*authorization)];
    let failed = (500, r#"{"error":"internal_error"}"#);
    let bad = (400, r#"{"error":"bad_request"}"#);
    for (method, path, expected) in [
        (Method::GET, LIST, failed),
        (Method::DELETE, "/api/connected-apps/aaaaaaaaaa", failed),
        (Method::DELETE, "/api/connected-apps/AAAAAAAAAA", bad),
        (Method::DELETE, "/api/connected-apps/%FF", bad),
    ] {
        let (status, _, body) = send(&routes, method, path, &headers).await;
        assert_eq!((status, &*body), expected, "{path}");
    }
}

#[tokio::test]
async fn each_route_has_the_methods_of_its_file() {
    let (routes, _db) = routes_on(NOWHERE, None, "http://127.0.0.1:1");
    let wrong = [Method::POST, Method::PUT, Method::PATCH];
    let of_the_list = wrong.iter().chain([&Method::DELETE]);
    let of_an_app = wrong.iter().chain([&Method::GET, &Method::HEAD]);
    for (method, path) in of_the_list
        .map(|method| (method, LIST))
        .chain(of_an_app.map(|method| (method, BOTH[1].1)))
    {
        let (status, _, body) = send(&routes, method.clone(), path, &[]).await;
        assert_eq!((status, &*body), (405, ""), "{method} {path}");
    }
    for (path, allow) in [(LIST, "GET, HEAD, OPTIONS"), (BOTH[1].1, "DELETE, OPTIONS")] {
        let (status, head, _) = send(&routes, Method::OPTIONS, path, &[]).await;
        assert_eq!(status, 204);
        assert_eq!(head[header::ALLOW], allow);
    }
}

/// The cookies Next sends while it looks at an ended session reach the browser, on a refusal too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next_and_its_cookies_go_on_the_answer() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let more = format!("Set-Cookie: {cleared}\r\n");
    let next = server(reply("200 OK", &more, r#"{"userId":null}"#)).await;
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
    for (method, path) in BOTH {
        let headers = [(header::COOKIE, &*cookie)];
        let (status, head, body) = send(&routes, method, path, &headers).await;
        assert_eq!((status, &*body), (401, SIGNED_OUT));
        assert_eq!(head[header::SET_COOKIE], cleared);
    }
}

/// The first request of a session may come here: Next is told of it, once, for the sign-in record.
#[tokio::test]
async fn next_is_told_of_a_session_whose_first_request_comes_here() {
    let auth = auth_server().await;
    for (first, (method, path)) in (1_u128..).zip(BOTH) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let next = format!("http://{}", listener.local_addr().unwrap());
        let (routes, _db) = routes_on(NOWHERE, Some(&auth), &next);
        let mut claims = json!({ "exp": 4_102_444_800_u64, "sub": P });
        claims["session_id"] = json!(uuid::Uuid::from_u128(first << 64 | 0xc0).to_string());
        let part = |value: &Value| base64::encode_url(value.to_string().as_bytes());
        let head = part(&json!({ "alg": "HS256" }));
        let authorization = format!("Bearer {head}.{}.c2ln", part(&claims));
        let headers = [(header::AUTHORIZATION, &*authorization)];
        let (status, _, _) = send(&routes, method, path, &headers).await;
        assert_ne!(status, 401);
        let told = tokio::time::timeout(std::time::Duration::from_secs(5), listener.accept());
        let (mut stream, _) = told.await.unwrap().unwrap();
        let mut got = [0; 4096];
        let size = stream.read(&mut got).await.unwrap();
        let got = String::from_utf8_lossy(&got[..size]).to_lowercase();
        assert!(got.starts_with("post /api/internal/session "), "{path}");
        assert!(got.contains("x-eno-visitor-ip: 127.0.0.1"), "{path}");
    }
}

/// Each moment in an answer as `@` and its age, as the recording has it.
fn aged(answer: &str, start: i64) -> String {
    let mut parts = answer.split('"').map(str::to_owned).collect::<Vec<_>>();
    for part in &mut parts {
        if part.len() == 24
            && part.ends_with('Z')
            && let Ok(at) = js_compat::date::parse(part)
        {
            *part = format!("@{}", start - at as i64);
        }
    }
    parts.join("\"")
}

/// `AREA_CONNECTED_APPS_1_DB` is `W/bin/fleetdb area-connected-apps-1`. `AREA_CONNECTED_APPS_1_FULL` may name the unpacked `oracle/full`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = std::env::var("AREA_CONNECTED_APPS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let full = std::env::var("AREA_CONNECTED_APPS_1_FULL").ok();
    let text = full.map_or_else(
        || CASES.concat(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let run = async |owner: &mut PgConnection, sql: &'static str| {
        sqlx::raw_sql(sql).execute(owner).await.unwrap();
    };
    run(
        &mut owner,
        r#"DELETE FROM "ApiKey"; DELETE FROM "Seller"; INSERT INTO "Seller" (id, name) VALUES ('s1', 'S'), ('', 'E')"#,
    )
    .await;
    let auth = auth_server().await;
    let (routes, _db) = routes_on(&url, Some(&auth), "http://127.0.0.1:1");
    let mut count = 0;
    for line in text.lines() {
        count += 1;
        let case: Case = serde_json::from_str(line).unwrap();
        run(&mut owner, r#"DELETE FROM "ApiKey"; DELETE FROM rl_window"#).await;
        let start = DbTime::now().millis();
        let ago = |age: i64| DbTime::from_millis(start - age).unwrap();
        for (i, (who, prefix, name, scopes, seller, age, used, revoked)) in
            case.rows.iter().enumerate()
        {
            let revoked = match revoked {
                Value::Null => None,
                Value::String(_) => DbTime::from_millis(0),
                age => Some(ago(age.as_i64().unwrap())),
            };
            sqlx::query(
                r#"INSERT INTO "ApiKey" (id, "profileId", prefix, "hashedKey", name, scopes, "sellerId", "createdAt", "lastUsedAt", "revokedAt")
                VALUES ($1, $2::text::uuid, $3, $3, $4, $5, $6, $7, $8, $9)"#,
            )
            .bind(format!("{i:04}"))
            .bind(if who == "p" { P } else { Q })
            .bind(prefix)
            .bind(name)
            .bind(scopes)
            .bind(seller)
            .bind(ago(*age))
            .bind(used.map(ago))
            .bind(revoked)
            .execute(&mut owner)
            .await
            .unwrap();
        }
        if case.broken {
            run(&mut owner, r#"ALTER TABLE "ApiKey" RENAME TO "ApiKey_x""#).await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        for (step, expected) in case.steps.iter().zip(&case.answers) {
            let what = format!("{}: {:?} {:?}", case.name, step.sub, step.app);
            let authorization = format!("Bearer {}", token(step.sub.as_ref()));
            let headers = [(header::AUTHORIZATION, &*authorization)];
            let (method, path) = match &step.app {
                Some(app) => (Method::DELETE, item(app)),
                None => (Method::GET, LIST.to_owned()),
            };
            let (status, head, mut body) = send(&routes, method, &path, &headers).await;
            assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE, "{what}");
            assert_eq!(head.contains_key(header::RETRY_AFTER), status == 429);
            if status == 429 {
                let seconds = head[header::RETRY_AFTER].to_str().unwrap();
                assert!((1..=60).contains(&seconds.parse::<i32>().unwrap()));
                body = body.replace(&format!(":{seconds}}}"), ":N}");
            }
            let answer = (status, aged(&body, start));
            assert_eq!(&answer, expected, "{what}");
        }
        if case.broken {
            run(&mut owner, r#"ALTER TABLE "ApiKey_x" RENAME TO "ApiKey""#).await;
        }
        let left: Vec<Option<DbTime>> =
            sqlx::query_scalar(r#"SELECT "revokedAt" FROM "ApiKey" ORDER BY id"#)
                .fetch_all(&mut owner)
                .await
                .unwrap();
        let left: Vec<Value> = left
            .into_iter()
            .map(|at| match at.map(DbTime::millis) {
                None => Value::Null,
                Some(0) => json!("pending"),
                Some(at) if at >= start => json!("now"),
                Some(at) => json!(start - at),
            })
            .collect();
        assert_eq!(left, case.left, "{}", case.name);
    }
    assert!(count >= 91, "{count} cases");
}
