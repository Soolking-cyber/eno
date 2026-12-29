//! Answers and rows recorded from TypeScript by `oracle/route.ts`: the real route, `lib/admin`, `lib/profile`, `lib/trust` and
//! `lib/storefront`. A stand-in auth server gives both the same answer; a stand-in of Next makes the account that TypeScript made.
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
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const NOBODY: &str = r#"{"user":null}"#;
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";

/// The two tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A server on this machine: `answer` gets the head of a request and gives the whole answer.
fn server(answer: impl Fn(&str) -> String + Send + 'static) -> String {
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
            let answer = answer(&String::from_utf8_lossy(&got));
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

fn reply(status: u64, more: &str, body: &str) -> String {
    let size = body.len();
    format!(
        "HTTP/1.1 {status} X\r\n{more}Content-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
    )
}

/// The auth server: it knows everybody as `P`.
fn knows_everybody() -> String {
    server(|_| reply(200, "", &json!({ "id": P }).to_string()))
}

fn cx(database: &str, settings: &[(&str, &str)], next: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = settings.iter();
    let settings = settings.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn signs_in(auth: &str) -> [(&'static str, &str); 2] {
    [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ]
}

/// Made here, so that no file holds text in the shape of a session.
fn session(token: &str, expires_at: u64) -> String {
    let session = json!({
        "access_token": token, "refresh_token": "r", "token_type": "bearer", "expires_in": 3600,
        "expires_at": expires_at, "user": { "id": P }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    format!("sb-127-auth-token=base64-{session}")
}

async fn ask(
    cx: &Cx,
    method: Method,
    authorization: Option<&str>,
    cookie: Option<&str>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    if let Some(value) = cookie {
        request = request.header(header::COOKIE, value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(ClientIp("203.0.113.9".into()));
    let service = any_service(routes().with_state(cx.clone()));
    let answer = Handler::call(service, request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn nobody_is_an_answer_like_any_other() {
    let auth = knows_everybody();
    let known = cx(NOWHERE, &signs_in(&auth), CLOSED);
    let down = cx(NOWHERE, &signs_in(CLOSED), CLOSED);
    for (cx, authorization) in [
        (&known, None),
        (&known, Some("bearer t-1")),
        (&known, Some("Bearer ")),
        (&down, Some("Bearer t-1")),
    ] {
        let (status, head, body) = ask(cx, Method::GET, authorization, None).await;
        assert_eq!((status, body.as_str()), (200, NOBODY), "{authorization:?}");
        assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
        assert!(!head.contains_key(header::SET_COOKIE));
        assert!(!head.contains_key(header::CACHE_CONTROL));
    }
}

#[tokio::test]
async fn without_sign_in_or_database_a_bare_500() {
    let auth = knows_everybody();
    for cx in [
        cx(NOWHERE, &[], CLOSED),
        cx(NOWHERE, &signs_in(&auth), CLOSED),
    ] {
        let (status, _, body) = ask(&cx, Method::GET, Some("Bearer t-1"), None).await;
        assert_eq!((status, body.as_str()), (500, ""));
    }
}

#[tokio::test]
async fn only_get_is_exported() {
    let cx = cx(NOWHERE, &signs_in(CLOSED), CLOSED);
    for (method, expected) in [
        (Method::HEAD, 200),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let (status, head, body) = ask(&cx, method.clone(), None, None).await;
        assert_eq!((status, body.as_str()), (expected, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(head[header::ALLOW], "GET, HEAD, OPTIONS");
        }
    }
}

/// Only Next ends or refreshes a session, and what it sets reaches the browser with `{"user":null}` too.
#[tokio::test]
async fn an_ended_cookie_session_goes_to_next() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = server(move |_| {
        let set = format!("Set-Cookie: {cleared}\r\n");
        reply(200, &set, r#"{"userId":null}"#)
    });
    let auth = knows_everybody();
    let cookie = session("old", 1000);
    let over = cx(NOWHERE, &signs_in(&auth), &next);
    let (status, head, body) = ask(&over, Method::GET, None, Some(&cookie)).await;
    assert_eq!((status, body.as_str()), (200, NOBODY));
    assert_eq!(head[header::SET_COOKIE], cleared);

    let no_next = cx(NOWHERE, &signs_in(&auth), CLOSED);
    let (status, head, body) = ask(&no_next, Method::GET, None, Some(&cookie)).await;
    assert_eq!((status, body.as_str()), (200, NOBODY));
    assert!(!head.contains_key(header::SET_COOKIE));
}

#[derive(Deserialize)]
struct Case {
    name: String,
    app: Option<String>,
    authorization: Option<String>,
    /// The token of a session that has not ended.
    cookie: Option<String>,
    auth: AuthAnswer,
    /// The caller's row. None: an account without one yet.
    profile: Option<Map<String, Value>>,
    /// How many ms ago the caller was last here.
    seen: Option<f64>,
    seller: Option<Map<String, Value>>,
    handle: Option<String>,
    shop: Option<String>,
    others: Vec<String>,
    brands: Vec<String>,
    /// A table that is not there.
    broken: Option<String>,
    status: u16,
    #[serde(rename = "type")]
    kind: Option<String>,
    body: String,
    forgotten: Vec<String>,
    asked: Vec<String>,
    /// The rows TypeScript made for a new account.
    made: Option<Map<String, Value>>,
    after: Option<Value>,
}

#[derive(Clone, Deserialize)]
struct AuthAnswer {
    status: u64,
    body: Value,
}

/// Either every line is whole, or each says how it differs from the first.
fn recorded(recording: &str) -> Vec<Case> {
    let mut lines = recording.lines();
    let plain: Map<String, Value> = serde_json::from_str(lines.next().unwrap()).unwrap();
    let whole = |line: &str| {
        let mut case = plain.clone();
        let own: Map<String, Value> = serde_json::from_str(line).unwrap();
        if own.contains_key("asked") && own.contains_key("auth") && own.contains_key("brands") {
            case.clear();
        }
        case.extend(own);
        serde_json::from_value(Value::Object(case)).unwrap()
    };
    recording.lines().map(whole).collect()
}

const SESSION: &str = "00000000-0000-4000-9000-000000000001";

/// The recording's `t-1` with a session of P in it, as every token of the auth server has one.
fn whole(name: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = part(json!({ "session_id": SESSION, "name": name }));
    format!("{}.{claims}.{}", part(json!({})), part(json!({})))
}

/// The owner's connection to the throwaway database: it is emptied.
struct Bench(PgConnection);

impl Bench {
    async fn open(url: &str) -> Self {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        Self(PgConnection::connect(url).await.unwrap())
    }

    async fn run(&mut self, sql: String) {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql));
        sql.execute(&mut self.0).await.unwrap();
    }

    async fn sign_in(&mut self) {
        self.run(format!(
            "INSERT INTO auth.users (id) VALUES ('{P}') ON CONFLICT DO NOTHING;
             INSERT INTO auth.sessions (id, user_id) VALUES ('{SESSION}', '{P}') ON CONFLICT DO NOTHING"
        ))
        .await;
    }

    async fn insert(&mut self, table: &str, row: &Map<String, Value>) {
        let names: Vec<String> = row.keys().map(|name| format!(r#""{name}""#)).collect();
        let names = names.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1)"#
        );
        let sql = sqlx::query(AssertSqlSafe(sql)).bind(Value::Object(row.clone()));
        sql.execute(&mut self.0).await.unwrap();
    }

    async fn put(&mut self, table: &str, row: Value) {
        self.insert(table, row.as_object().unwrap()).await;
    }

    async fn start(&mut self, case: &Case) {
        let empty = r#"DELETE FROM "Handle"; DELETE FROM "Brand"; DELETE FROM "Seller"; DELETE FROM "Profile""#;
        self.run(empty.to_owned()).await;
        self.sign_in().await;
        if let Some(own) = &case.profile {
            let mut row = json!({ "id": P, "unsubscribeToken": "t1", "updatedAt": "2020-01-01" });
            row.as_object_mut().unwrap().extend(own.clone());
            self.put("Profile", row).await;
            if let Some(ago) = case.seen {
                self.run(format!(
                    r#"UPDATE "Profile" SET "lastSeenAt" = now() AT TIME ZONE 'utc' - interval '1 millisecond' * {ago}"#
                ))
                .await;
            }
        }
        let another = json!({ "id": Q, "unsubscribeToken": "t2", "updatedAt": "2020-01-01", "displayName": "Another" });
        self.put("Profile", another).await;
        let shop = json!({ "id": "other", "name": "Another shop", "ownerId": Q });
        self.put("Seller", shop).await;
        if let Some(own) = &case.seller {
            let mut row = json!({ "ownerId": P });
            row.as_object_mut().unwrap().extend(own.clone());
            self.put("Seller", row).await;
        }
        let mut handles = Vec::new();
        for (i, handle) in case.others.iter().enumerate() {
            let id = format!("o{i}");
            self.put("Seller", json!({ "id": id, "name": id })).await;
            handles.push(json!({ "handle": handle, "sellerId": id }));
        }
        if let Some(handle) = &case.handle {
            handles.push(json!({ "handle": handle, "profileId": P }));
        }
        if let Some(handle) = &case.shop {
            let id = &case.seller.as_ref().unwrap()["id"];
            handles.push(json!({ "handle": handle, "sellerId": id }));
        }
        if case.shop.is_some() && case.shop < case.handle {
            handles.reverse();
        }
        for handle in handles {
            self.put("Handle", handle).await;
        }
        for name in &case.brands {
            let brand = json!({ "id": name, "slug": name, "name": name, "normalized": name });
            self.put("Brand", brand).await;
        }
    }

    /// What Next does for an account without a row.
    async fn make(&mut self, made: &Map<String, Value>) {
        for table in ["Profile", "Seller", "Handle"] {
            for row in made[table].as_array().unwrap() {
                self.insert(table, row.as_object().unwrap()).await;
            }
        }
    }

    /// The caller's row as the recording shows it. TypeScript writes this computer's time, which may be a little ahead of the database's.
    async fn after(&mut self) -> Option<Value> {
        let sql = format!(
            r#"SELECT jsonb_build_object('trustScore', "trustScore", 'trustTier', "trustTier", 'moved', "updatedAt" <> '2020-01-01',
                 'here', "lastSeenAt" > now() AT TIME ZONE 'utc' - interval '20 seconds' AND "lastSeenAt" <= now() AT TIME ZONE 'utc' + interval '5 seconds',
                 'people', (SELECT count(*) FROM "Profile"),
                 'events', (SELECT coalesce(jsonb_agg(jsonb_build_array(type, delta, reason) ORDER BY type, reason), '[]')
                            FROM "TrustEvent" WHERE "subjectProfileId" = p.id))
               FROM "Profile" p WHERE id = '{P}'"#
        );
        let sql = sqlx::query_scalar(AssertSqlSafe(sql));
        sql.fetch_optional(&mut self.0).await.unwrap()
    }
}

/// `AREA_ME_1_DB` is `W/bin/fleetdb area-me-1`. `AREA_ME_1_CASES=<file>` for the whole recording after the part kept here.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let url = std::env::var("AREA_ME_1_DB").unwrap();
    let mut bench = Bench::open(&url).await;
    let kept = include_str!("../../tests/fixtures/area-me-1-route.jsonl");
    let mut cases = recorded(kept);
    assert_eq!(cases.len(), 127);
    if let Ok(file) = std::env::var("AREA_ME_1_CASES") {
        cases.extend(recorded(&std::fs::read_to_string(file).unwrap()));
    }

    let says: Arc<Mutex<(Option<AuthAnswer>, Vec<String>)>> = Arc::default();
    let heard = says.clone();
    let auth = server(move |head| {
        let mut says = heard.lock().unwrap();
        let line = head.lines().next().unwrap();
        let line = line.strip_suffix(" HTTP/1.1").unwrap();
        let mut token = head.lines();
        let token = token.find_map(|line| line.strip_prefix("authorization: "));
        let asked = ["t-1", "t-2"]
            .into_iter()
            .fold(token.unwrap().to_owned(), |line, name| {
                line.replace(&whole(name), name)
            });
        says.1.push(format!("{line} {asked}"));
        let AuthAnswer { status, body } = says.0.clone().unwrap();
        reply(status, "", &body.to_string())
    });
    let made: Arc<Mutex<Option<Map<String, Value>>>> = Arc::default();
    let (to_make, database) = (made.clone(), url.clone());
    let next = server(move |head| {
        assert!(head.starts_with("POST /api/internal/session "), "{head}");
        let Some(rows) = to_make.lock().unwrap().take() else {
            return reply(503, "", "{}");
        };
        let work = async { Bench::open(&database).await.make(&rows).await };
        let mut runtime = tokio::runtime::Builder::new_current_thread();
        runtime.enable_all().build().unwrap().block_on(work);
        reply(200, "", &json!({ "userId": P }).to_string())
    });

    println!("{} cases", cases.len());
    let mut wrong = Vec::new();
    for case in cases {
        let name = &case.name;
        bench.start(&case).await;
        let before = bench.after().await;
        if let Some(table) = &case.broken {
            let sql = format!(r#"ALTER TABLE "{table}" RENAME TO "x_broken""#);
            bench.run(sql).await;
        }
        *says.lock().unwrap() = (Some(case.auth.clone()), Vec::new());
        made.lock().unwrap().clone_from(&case.made);
        let mut settings = signs_in(&auth).to_vec();
        if let Some(app) = &case.app {
            settings.push(("NEXT_PUBLIC_APP_URL", app));
        }
        let cx = cx(&url, &settings, &next);
        let cookie = case.cookie.as_ref();
        let cookie =
            cookie.map(|token| format!("lang=vi; {}", session(&whole(token), 4_102_444_800)));
        let authorization = case.authorization.as_deref();
        let authorization = authorization.map(|line| line.replace("t-1", &whole("t-1")));
        let asked = ask(
            &cx,
            Method::GET,
            authorization.as_deref(),
            cookie.as_deref(),
        );
        let (status, head, body) = asked.await;
        assert!(cx.db.shutdown(Duration::from_secs(10)).await, "{name}");
        if let Some(table) = &case.broken {
            let sql = format!(r#"ALTER TABLE "x_broken" RENAME TO "{table}""#);
            bench.run(sql).await;
        }

        let mut expected = case.body;
        if let Some(made) = &case.made {
            // TypeScript shows the score a new row starts with; the row, read again here, already has the one worked out for it.
            let score = &made["Profile"][0]["trustScore"];
            let shown =
                expected.replace(r#""trustScore":100"#, &format!(r#""trustScore":{score}"#));
            assert_ne!(shown, expected, "{name}");
            expected = shown;
        }
        let kind = head.get(header::CONTENT_TYPE);
        let kind = kind.map(|kind| kind.to_str().unwrap().to_owned());
        let mut forgotten = Vec::new();
        for cookie in head.get_all(header::SET_COOKIE) {
            let (cookie, rest) = cookie.to_str().unwrap().split_once('=').unwrap();
            assert!(rest.starts_with("; Path=/; Max-Age=0;"), "{name}: {rest}");
            forgotten.push(cookie.to_owned());
        }
        let asked = says.lock().unwrap().1.clone();
        // What TypeScript writes here, the visit and the credit for a phone, is written by Next when it is shown the session.
        let (mut after, mut then) = (bench.after().await, case.after);
        if case.made.is_none() {
            then = before;
        } else {
            // The ledger of a new account is written by Next, whose stand-in here leaves it out.
            for row in [&mut after, &mut then].into_iter().flatten() {
                row["events"].take();
            }
        }
        let got = (status, body, kind, forgotten, asked, after);
        let expected = (
            case.status,
            expected,
            case.kind,
            case.forgotten,
            case.asked,
            then,
        );
        if got != expected {
            wrong.push(format!("{name}\n  {got:?}\n  {expected:?}"));
        }
    }
    let first = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} differ\n{}",
        wrong.len(),
        first.join("\n")
    );
}

/// Next refreshes an ended session: the answer is about that account and carries the new session.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_refreshed_session_is_answered_in_the_same_request() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let url = std::env::var("AREA_ME_1_DB").unwrap();
    let mut bench = Bench::open(&url).await;
    bench.run(r#"DELETE FROM "Profile""#.to_owned()).await;
    let row = json!({ "id": P, "unsubscribeToken": "t1", "updatedAt": "2020-01-01", "displayName": "Back again" });
    bench.put("Profile", row).await;
    bench.sign_in().await;
    let fresh = session(&whole("new"), 4_102_444_800);
    let set = format!("{fresh}; Path=/; Secure; SameSite=lax");
    let sent = set.clone();
    let next = server(move |_| {
        let body = json!({ "userId": P }).to_string();
        reply(200, &format!("Set-Cookie: {sent}\r\n"), &body)
    });
    let auth = server(|head| {
        let bearer = format!("authorization: Bearer {}\r\n", whole("new"));
        assert!(head.contains(&bearer), "{head}");
        reply(200, "", &json!({ "id": P }).to_string())
    });
    let cx = cx(&url, &signs_in(&auth), &next);
    let ended = session("old", 1000);
    let (status, head, body) = ask(&cx, Method::GET, None, Some(&ended)).await;
    assert_eq!(status, 200);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["user"]["displayName"], "Back again");
    assert_eq!(head[header::SET_COOKIE], set.as_str());
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}
