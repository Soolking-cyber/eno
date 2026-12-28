//! Answers recorded from TypeScript by `oracle/route.ts`: the real route and everything under it. A stand-in sign-in server gives both the
//! same answers.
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
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Map, json as object};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const NOTHING: &str = r#"{"dashboard":null}"#;
const P: &str = "00000000-0000-4000-8000-00000000abcd";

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

fn cx(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let mut settings = vec![
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("ADMIN_EMAILS", "boss@eno.test,two@eno.test"),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    settings.extend(auth.map(|auth| ("NEXT_PUBLIC_SUPABASE_URL", auth)));
    let settings = settings.into_iter();
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

const SESSION: &str = "00000000-0000-4000-9000-000000000001";

/// Made here, so that no file holds text in the shape of a token.
fn token(claims: &Value) -> String {
    if let Value::String(text) = claims {
        return text.clone();
    }
    let mut all = Map::from_iter([
        ("exp".to_owned(), 4_102_444_800_u64.into()),
        ("session_id".to_owned(), SESSION.into()),
    ]);
    all.extend(claims.as_object().unwrap().clone());
    let [head, claims] =
        [object!({ "alg": "HS256", "typ": "JWT" }), all.into()].map(|part: Value| {
            let part = part.to_string();
            base64::encode_url(part.as_bytes())
        });
    format!("{head}.{claims}.{}", base64::encode_url(b"sig"))
}

fn session(token: &str, expires_at: u64) -> String {
    let session = object!({
        "access_token": token, "refresh_token": "r", "token_type": "bearer", "expires_in": 3600,
        "expires_at": expires_at, "user": { "id": P }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    format!("lang=vi; sb-127-auth-token=base64-{session}")
}

async fn ask(
    cx: &Cx,
    method: Method,
    query: &str,
    bearer: Option<&str>,
    cookie: Option<&str>,
) -> (u16, HeaderMap, String) {
    let query = query.split('#').next().unwrap();
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(token) = bearer {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if let Some(value) = cookie {
        request = request.header(header::COOKIE, value);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let answer = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 24).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn a_401_only_where_nobody_is_signed_in() {
    let gone = server(|_| reply(403, "", r#"{"error_code":"session_not_found"}"#));
    for (auth, bearer, expected) in [
        (CLOSED, None, 401),
        (CLOSED, Some("t"), 503),
        (gone.as_str(), Some("t"), 401),
    ] {
        for query in ["", "?view=summary"] {
            let cx = cx(NOWHERE, Some(auth), CLOSED);
            let (status, head, body) = ask(&cx, Method::GET, query, bearer, None).await;
            assert_eq!((status, body.as_str()), (expected, NOTHING), "{bearer:?}");
            assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
            assert_eq!(head[header::CACHE_CONTROL], "private, no-store");
        }
    }
}

#[tokio::test]
async fn without_sign_in_or_database_a_bare_500() {
    let auth = server(|_| reply(200, "", &object!({ "id": P }).to_string()));
    for auth in [None, Some(auth.as_str())] {
        let cx = cx(NOWHERE, auth, CLOSED);
        let (status, _, body) = ask(&cx, Method::GET, "", Some("t"), None).await;
        assert_eq!((status, body.as_str()), (500, ""));
    }
}

#[tokio::test]
async fn only_get_is_exported() {
    let cx = cx(NOWHERE, Some(CLOSED), CLOSED);
    for (method, expected) in [
        (Method::HEAD, 401),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let (status, _, body) = ask(&cx, method.clone(), "", None, None).await;
        assert_eq!((status, body.as_str()), (expected, ""), "{method}");
    }
}

/// Only Next ends a session, and what it sets reaches the browser with the refusal too.
#[tokio::test]
async fn the_cookies_go_with_a_refusal() {
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0";
    let next = server(move |_| {
        let set = format!("Set-Cookie: {cleared}\r\n");
        reply(200, &set, r#"{"userId":null}"#)
    });
    let cx = cx(NOWHERE, Some(CLOSED), &next);
    let ended = session("old", 1000);
    let (status, head, body) = ask(&cx, Method::GET, "", None, Some(&ended)).await;
    assert_eq!((status, body.as_str()), (401, NOTHING));
    assert_eq!(head[header::SET_COOKIE], cleared);
}

/// ⚠️ Here half an emoji is U+FFFD, where TypeScript writes the escape of the half; every other line as JavaScript.
#[test]
fn the_first_picture() {
    for (images, expected) in [
        (None, "null"),
        (Some(""), "null"),
        (Some("[]"), "null"),
        (Some(r#"["u","v"]"#), r#""u""#),
        (Some("null"), "null"),
        (Some("not json"), "null"),
        (Some(r#""ab""#), r#""a""#),
        (Some(r#""""#), "null"),
        (Some(r#""😀""#), "\"\u{fffd}\""),
        (Some(r#"{"0":5}"#), "5"),
        (Some("[12000000.0]"), "12000000"),
        (Some("7"), "null"),
    ] {
        let got = json::stringify(&first_image(images)).unwrap();
        assert_eq!(got, expected, "{images:?}");
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    query: String,
    /// The claims of the token in the header; a text is sent as it is.
    token: Option<Value>,
    /// The claims of the token in the cookies.
    cookie: Option<Value>,
    /// What the sign-in server says, the last one again and again.
    auth: Vec<AuthAnswer>,
    /// `{"$t": -1000}`: a second before the case starts.
    rows: Vec<(String, Map<String, Value>)>,
    /// A table that is not there.
    broken: Option<String>,
    status: u16,
    #[serde(rename = "type")]
    kind: Option<String>,
    /// `T-1000` for that time.
    body: String,
    forgotten: Vec<String>,
    /// Whose token the sign-in server was shown, each time.
    asked: Vec<String>,
}

#[derive(Clone, Deserialize)]
struct AuthAnswer {
    status: u64,
    body: Value,
}

const TABLES: [&str; 13] = [
    "Profile",
    "Seller",
    "Handle",
    "Category",
    "Listing",
    "Conversation",
    "Report",
    "EnforcementAction",
    "TeacherProfile",
    "TeacherDraft",
    "TrustEvent",
    "Review",
    "visa_applications",
];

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

    /// Gives back each time that was put in, as an answer shows it, and as the recording does.
    async fn start(
        &mut self,
        rows: &[(String, Map<String, Value>)],
        start: i64,
    ) -> Vec<(String, String)> {
        let empty = TABLES.map(|table| format!(r#"DELETE FROM "{table}""#));
        let empty = empty.join("; ");
        self.run(format!(
            "SET session_replication_role = replica; {empty};
             INSERT INTO auth.sessions (id, user_id) VALUES ('{SESSION}', '{P}') ON CONFLICT DO NOTHING"
        ))
        .await;
        let mut times = Vec::new();
        for (table, row) in rows {
            let mut row = row.clone();
            for value in row.values_mut() {
                if let Some(ms) = value.get("$t").and_then(Value::as_i64) {
                    // A price drop also ends, three days on.
                    for ms in [ms, ms + 3 * 86_400_000] {
                        let at = DbTime::from_millis(start + ms).unwrap().to_string();
                        times.push((at, format!("T{ms}")));
                    }
                    let at = DbTime::from_millis(start + ms).unwrap().to_string();
                    *value = at.trim_end_matches('Z').into();
                }
            }
            let names: Vec<String> = row.keys().map(|name| format!(r#""{name}""#)).collect();
            let names = names.join(", ");
            let sql = format!(
                r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1)"#
            );
            let sql = sqlx::query(AssertSqlSafe(sql)).bind(Value::Object(row));
            sql.execute(&mut self.0).await.unwrap();
        }
        times
    }

    async fn digest(&mut self) -> String {
        let one = |table| {
            format!(r#"(SELECT string_agg(t::text, '|' ORDER BY t::text) FROM "{table}" t)"#)
        };
        let sql = format!("SELECT md5(concat({}))", TABLES.map(one).join(", "));
        let sql = sqlx::query_scalar(AssertSqlSafe(sql));
        sql.fetch_one(&mut self.0).await.unwrap()
    }
}

/// `AREA_DASHBOARD_1_DB` is `W/bin/fleetdb area-dashboard-1`. `AREA_DASHBOARD_1_CASES=<file>` for the whole recording after the part kept here.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_of_typescript() {
    let url = std::env::var("AREA_DASHBOARD_1_DB").unwrap();
    let mut bench = Bench::open(&url).await;
    let mut cases = concat!(
        include_str!("../../tests/fixtures/area-dashboard-1-route.jsonl"),
        include_str!("../../tests/fixtures/area-dashboard-1-route-more.jsonl")
    )
    .to_owned();
    if let Ok(file) = std::env::var("AREA_DASHBOARD_1_CASES") {
        cases += &std::fs::read_to_string(file).unwrap();
    }

    type Says = (Vec<AuthAnswer>, String, Vec<String>);
    let says: Arc<Mutex<Says>> = Arc::default();
    let heard = says.clone();
    let auth = server(move |head| {
        assert!(head.starts_with("GET /auth/v1/user "), "{head}");
        let mut says = heard.lock().unwrap();
        let bearer = format!("authorization: Bearer {}\r\n", says.1);
        let whose = if !says.1.is_empty() && head.contains(&bearer) {
            "token"
        } else {
            "cookie"
        };
        let answer = says.0[says.2.len().min(says.0.len() - 1)].clone();
        says.2.push(whose.to_owned());
        reply(answer.status, "", &answer.body.to_string())
    });

    let (mut done, mut wrong) = (0, Vec::new());
    for line in cases.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let name = format!("{} {}", case.name, case.query);
        let times = bench.start(&case.rows, DbTime::now().millis()).await;
        let before = bench.digest().await;
        if let Some(table) = &case.broken {
            let sql = format!(r#"ALTER TABLE "{table}" RENAME TO "x_broken""#);
            bench.run(sql).await;
        }
        let bearer = case.token.as_ref().map(token);
        *says.lock().unwrap() = (case.auth, bearer.clone().unwrap_or_default(), Vec::new());
        let cx = cx(&url, Some(&auth), CLOSED);
        let cookie = case.cookie.as_ref().map(token);
        let cookie = cookie.map(|token| session(&token, 4_102_444_800));
        let got = ask(
            &cx,
            Method::GET,
            &case.query,
            bearer.as_deref(),
            cookie.as_deref(),
        );
        let (status, head, mut body) = got.await;
        assert!(cx.db.shutdown(Duration::from_secs(10)).await, "{name}");
        if let Some(table) = &case.broken {
            let sql = format!(r#"ALTER TABLE "x_broken" RENAME TO "{table}""#);
            bench.run(sql).await;
        }
        assert_eq!(bench.digest().await, before, "{name}: it wrote");
        for (at, shown) in &times {
            body = body.replace(at, shown);
        }
        let kind = head.get(header::CONTENT_TYPE);
        let kind = kind.map(|kind| kind.to_str().unwrap().to_owned());
        // The recording checked the same as it was made.
        let cache = head.get(header::CACHE_CONTROL);
        let cache = cache.map(|cache| cache.to_str().unwrap());
        let expected = (status != 500).then_some("private, no-store");
        assert_eq!(cache, expected, "{name}");
        let forgotten: Vec<String> = head
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|cookie| {
                let (cookie, rest) = cookie.to_str().unwrap().split_once('=').unwrap();
                assert!(rest.starts_with("; Path=/; Max-Age=0;"), "{name}: {rest}");
                cookie.to_owned()
            })
            .collect();
        let asked = std::mem::take(&mut says.lock().unwrap().2);
        done += 1;
        let got = (status, kind, forgotten, asked, body);
        let expected = (
            case.status,
            case.kind,
            case.forgotten,
            case.asked,
            case.body,
        );
        if got != expected {
            wrong.push(format!(
                "{name}\n  rust       {got:?}\n  typescript {expected:?}"
            ));
        }
    }
    println!("{done} cases, {} differ", wrong.len());
    let first: Vec<String> = wrong.iter().take(12).cloned().collect();
    assert!(wrong.is_empty(), "{}", first.join("\n"));
}
