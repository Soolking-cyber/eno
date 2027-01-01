//! The five routes under `/api/profile` against what TypeScript answered and left in the tables (`oracle/route.ts`). There the caller was
//! mocked; here a token carries the same `sub` and a stand-in auth server takes it.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::{BTreeMap, HashMap},
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderValue, Method, header},
    response::{IntoResponse, Response},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::super::{
    account::tests::Bench, profile, profile::has_no_text, profile_digest_prefs, profile_locale,
    profile_reminder_prefs,
};
use super::*;

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const SESSION: &str = "00000000-0000-4000-9000-00000000abcd";
const ALL: [(&str, &str); 5] = [
    ("", "OPTIONS, PATCH"),
    ("account-type", "OPTIONS, POST"),
    ("locale", "OPTIONS, POST"),
    ("digest-prefs", "GET, HEAD, OPTIONS, POST"),
    ("reminder-prefs", "GET, HEAD, OPTIONS, POST"),
];

/// Where a request goes that Next answers.
fn handed_on() -> Response {
    StatusCode::MISDIRECTED_REQUEST.into_response()
}

/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A server on this machine that answers 200 with the JSON `answer` makes of the body it got.
fn server(answer: impl Fn(String) -> Value + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let (mut line, mut length) = (String::new(), 0);
            while reader.read_line(&mut line).unwrap() > 2 {
                if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = size.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body = answer(String::from_utf8(body).unwrap()).to_string();
            let head = "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nConnection: close";
            let reply = format!("{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });
    base
}

fn cx(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = auth.map(|auth| {
        [
            ("NEXT_PUBLIC_SUPABASE_URL", auth),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
    });
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.into_iter().flatten())),
    }
}

/// Made here, so that no file holds text in the shape of a token.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": SESSION });
    let head = part(json!({ "alg": "HS256" }));
    format!("{head}.{}.{}", part(claims), part(json!("s")))
}

fn request(route: &str, sub: Option<&str>, body: impl Into<Body>) -> Request {
    let path = format!("/api/profile/{route}");
    let mut request = Request::new(body.into());
    *request.uri_mut() = path.trim_end_matches('/').parse().unwrap();
    *request.method_mut() = if route.is_empty() {
        Method::PATCH
    } else {
        Method::POST
    };
    if let Some(sub) = sub {
        let bearer = format!("Bearer {}", token(sub)).parse().unwrap();
        request.headers_mut().insert(header::AUTHORIZATION, bearer);
    }
    request
}

async fn ask(cx: &Cx, mut request: Request) -> (u16, HeaderMap, String) {
    let ip = ClientIp("203.0.113.9".into());
    request.extensions_mut().insert(ip);
    let all = routes()
        .merge(profile::routes(handed_on))
        .merge(profile_locale::routes(handed_on))
        .merge(profile_digest_prefs::routes(handed_on))
        .merge(profile_reminder_prefs::routes(handed_on));
    let answer = Handler::call(any_service(all.with_state(cx.clone())), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn the_methods_are_those_of_next() {
    let cx = cx(NOWHERE, Some(CLOSED), CLOSED);
    for (route, allow) in ALL {
        for method in ["GET", "HEAD", "PUT", "PATCH", "DELETE", "POST", "OPTIONS"] {
            let mut asked = request(route, None, Body::empty());
            *asked.method_mut() = method.parse().unwrap();
            let (status, head, body) = ask(&cx, asked).await;
            let expected = match method {
                "OPTIONS" => 204,
                _ if allow.contains(method) => 401,
                _ => 405,
            };
            assert_eq!(status, expected, "{method} {route}");
            assert_eq!(body.is_empty(), expected != 401 || method == "HEAD");
            if method == "OPTIONS" {
                assert_eq!(head[header::ALLOW], allow);
            }
        }
    }
}

#[tokio::test]
async fn without_a_sign_in_service_nothing_works() {
    let cx = cx(NOWHERE, None, CLOSED);
    for (route, _) in ALL {
        let (status, _, body) = ask(&cx, request(route, Some(P), "{}")).await;
        assert_eq!(
            (status, body.as_str()),
            (500, r#"{"error":"internal_error"}"#)
        );
    }
}

#[test]
fn a_text_as_javascript_makes_it() {
    for (value, expected) in [
        (json!(null), Some("")),
        (json!(false), Some("")),
        (json!(0), Some("")),
        (json!([]), Some("")),
        (json!(["a", 1]), Some("a,1")),
        (json!({}), Some("[object Object]")),
        (json!({ "toString": 1 }), None),
        (json!([[{ "toString": 1 }]]), None),
        (json!({ "a": { "toString": 1 } }), Some("[object Object]")),
    ] {
        assert_eq!(text(Some(&value)).as_deref(), expected, "{value}");
    }
    assert_eq!(text(None).as_deref(), Some(""));
    assert_eq!(digits("+84 90-１２ 3"), "84903");
}

#[derive(Deserialize)]
struct Head {
    empty: String,
    seeds: HashMap<String, String>,
    state: String,
    starts: HashMap<String, Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    route: String,
    #[serde(default)]
    method: Option<String>,
    #[serde(default = "new")]
    seed: String,
    /// Null: a guest. Not named: `P`.
    #[serde(default = "usual")]
    sub: Option<String>,
    verified: Option<String>,
    #[serde(default)]
    head: BTreeMap<String, String>,
    body: String,
    status: u16,
    text: String,
    /// `Retry-After` was there; its number is 0 in `text`.
    #[serde(default)]
    wait: bool,
    /// The places in the start of its seed of the rows that are gone, or not as they were.
    #[serde(default)]
    gone: Vec<usize>,
    #[serde(default)]
    came: Vec<String>,
    #[serde(default)]
    purged: Vec<String>,
}

fn new() -> String {
    "new".to_owned()
}

fn usual() -> Option<String> {
    Some(P.to_owned())
}

fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

impl Case {
    /// The ordinary error that stands here where the recording has a 500. None: a failure that stays one.
    fn instead(&self) -> Option<&'static str> {
        let body = js_compat::json::parse_bytes(&latin1(&self.body)).unwrap();
        let written = body.to_string();
        let nul = |name: &str| to_nul(body.get(name));
        let mute = |name: &str| body.get(name).is_some_and(has_no_text);
        if body.is_null() {
            return Some("Invalid body");
        }
        if !written.contains("toString") && !written.contains(r"\u0000") {
            return None;
        }
        let fields = [
            ("displayName", "name_too_short"),
            ("avatarUrl", "bad_avatar"),
            ("phone", "bad_phone"),
        ];
        match self.route.as_str() {
            "" => {
                let first = fields.iter().find(|(name, _)| mute(name));
                first
                    .or(fields.iter().find(|(name, _)| nul(name)))
                    .map(|f| f.1)
            }
            "locale" => Some("invalid_locale"),
            _ => Some("invalid_account_type"),
        }
    }

    fn request(&self) -> Request {
        let mut request = request(&self.route, self.sub.as_deref(), latin1(&self.body));
        if let Some(method) = &self.method {
            *request.method_mut() = method.parse().unwrap();
        }
        let minute_ago = (DbTime::now().millis() / 1000 - 60).to_string();
        for (name, value) in &self.head {
            let value = HeaderValue::from_str(&value.replace('§', &minute_ago)).unwrap();
            let name: header::HeaderName = name.parse().unwrap();
            request.headers_mut().insert(name, value);
        }
        request
    }
}

fn to_nul(value: Option<&Value>) -> bool {
    value.is_some_and(|value| value.to_string().contains(r"\u0000"))
}

/// The owner's connection to the throwaway database.
async fn bench() -> (String, PgConnection) {
    let url = std::env::var("AREA_PROFILE_1_DB").unwrap();
    let ours = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(ours, "not the throwaway database");
    let mut connection = PgConnection::connect(&url).await.unwrap();
    let signed_in = format!(
        "INSERT INTO auth.users (id) VALUES ('{P}') ON CONFLICT DO NOTHING;
         INSERT INTO auth.sessions (id, user_id) VALUES ('{SESSION}', '{P}') ON CONFLICT DO NOTHING"
    );
    run(&mut connection, &signed_in).await;
    (url, connection)
}

async fn run(connection: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(connection).await.unwrap();
}

async fn rows(connection: &mut PgConnection, state: &str) -> Vec<String> {
    let rows = sqlx::query_scalar(AssertSqlSafe(state.to_owned()));
    let mut rows: Vec<String> = rows.fetch_all(connection).await.unwrap();
    rows.sort();
    rows
}

/// The `revalidatePublicPath` calls the bodies sent to Next stand for.
fn purges(bodies: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for body in bodies {
        let body: Value = serde_json::from_str(body).unwrap();
        out.extend(
            body["paths"]
                .as_array()
                .unwrap()
                .iter()
                .map(|path| json!([path]).to_string()),
        );
        assert_eq!(body["patterns"], json!([]));
    }
    out.sort();
    out
}

const HEAD: &str = include_str!("../../tests/fixtures/area-profile-1-head.json");

fn head() -> Head {
    serde_json::from_str(HEAD).unwrap()
}

/// `AREA_PROFILE_1_DB` is `W/bin/fleetdb area-profile-1`. `AREA_PROFILE_1_FULL=<file>`: the whole recording in the place of the short one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    compared(false).await;
}

/// The account type once more, with the rights that are asked for and no others. The four routes beside it have theirs.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_account_type_with_the_listed_rights() {
    compared(true).await;
}

async fn compared(narrow: bool) {
    const LOGIN: &str = "eno_account_type";
    const RIGHTS: &str = include_str!("../../../../../scripts/db-gate/account-type.toml");
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut url, mut admin) = bench().await;
    if narrow {
        let mut bench = Bench(PgConnection::connect(&url).await.unwrap());
        url = bench.login(&url, LOGIN, RIGHTS).await;
    }
    let mut head = HEAD.to_owned();
    let mut lines: Vec<String> = [
        include_str!("../../tests/fixtures/area-profile-1-patch-1.jsonl"),
        include_str!("../../tests/fixtures/area-profile-1-patch-2.jsonl"),
        include_str!("../../tests/fixtures/area-profile-1-small-1.jsonl"),
        include_str!("../../tests/fixtures/area-profile-1-type-1.jsonl"),
        include_str!("../../tests/fixtures/area-profile-1-type-2.jsonl"),
        include_str!("../../tests/fixtures/area-profile-1-type-3.jsonl"),
    ]
    .iter()
    .flat_map(|file| file.lines().map(str::to_owned))
    .collect();
    if let Ok(file) = std::env::var("AREA_PROFILE_1_FULL") {
        let file = std::fs::read_to_string(file).unwrap();
        let mut all = file.lines();
        head = all.next().unwrap().to_owned();
        lines = all.map(str::to_owned).collect();
    }
    let user: Arc<Mutex<Value>> = Arc::default();
    let who = user.clone();
    let auth = server(move |_| who.lock().unwrap().clone());
    let told: Arc<Mutex<Vec<String>>> = Arc::default();
    let hears = told.clone();
    let next = server(move |body| {
        hears.lock().unwrap().push(body);
        json!({})
    });
    // One setting names the auth server and the storage: the photos of the recording lie at the stand-in too.
    let here = |text: &str| text.replace("https://supabase.eno.vn", &auth);
    let head: Head = serde_json::from_str(&here(&head)).unwrap();
    // The functions know the storage of the site by its address.
    run(&mut admin, &format!("DO $$ BEGIN EXECUTE regexp_replace(pg_get_functiondef('public.is_our_picture(text)'::regprocedure), '''https?://[^/]+/', '''{auth}/', 'g'); END $$")).await;
    let shared = cx(&url, Some(&auth), &next);
    let (mut count, mut other, mut handed, mut wrong) = (0, 0, 0, Vec::new());
    for line in lines {
        let line = here(&line);
        let case: Case = serde_json::from_str(&line).unwrap();
        if narrow && case.route != "account-type" {
            continue;
        }
        run(&mut admin, &head.empty).await;
        run(&mut admin, &head.seeds[&case.seed]).await;
        // As the auth server says it: without the plus, and confirmed while phones could be.
        let phone = case
            .verified
            .as_deref()
            .unwrap_or_default()
            .trim_start_matches('+');
        *user.lock().unwrap() =
            json!({ "id": case.sub, "phone": phone, "phone_confirmed_at": "2026-08-01T00:00:00Z" });
        // A prepared statement finds a function by its number, whatever its name is now.
        let own = (case.seed == "broken").then(|| cx(&url, Some(&auth), &next));
        let (status, headers, mut text) =
            ask(own.as_ref().unwrap_or(&shared), case.request()).await;
        let (mut expected, mut left) = (
            (case.status, case.text.clone()),
            head.starts[&case.seed].clone(),
        );
        // Another number, or one that is refused: Next's, with nothing done here.
        if status == 421 {
            let sent = js_compat::json::parse_bytes(&latin1(&case.body)).unwrap();
            assert!(
                case.route.is_empty() && sent.get("phone").is_some(),
                "{line}"
            );
            assert_eq!(text, "", "{line}");
            let mut start = head.starts[&case.seed].clone();
            start.sort();
            assert_eq!(rows(&mut admin, &head.state).await, start, "{line}");
            assert!(told.lock().unwrap().is_empty(), "{line}");
            handed += 1;
            count += 1;
            continue;
        }
        let instead = (case.status == 500).then(|| case.instead()).flatten();
        // Only the count of the limiter: here nothing is written before such a body is refused.
        let counts = |row: &&String| instead.is_none() || row.starts_with(r#"["R""#);
        let start = left.clone();
        let gone: Vec<&String> = case
            .gone
            .iter()
            .map(|at| &start[*at])
            .filter(counts)
            .collect();
        left.retain(|row| !gone.contains(&row));
        left.extend(case.came.iter().filter(counts).cloned());
        left.sort();
        // A language that could not be written: TypeScript logs that and says `ok`.
        if case.route == "locale" && case.seed == "noprofile" && case.status == 200 {
            expected = (500, r#"{"error":"internal_error"}"#.to_owned());
        }
        // A trigger of this seed fails every write with the error of a number that is taken. A write without a number has no such reason.
        if case.route.is_empty() && case.seed == "noprofile" && case.status == 409 {
            expected = (500, r#"{"error":"internal_error"}"#.to_owned());
        }
        if let Some(error) = instead {
            expected = (400, json!({ "error": error }).to_string());
            other += 1;
        }
        assert_eq!(
            headers.contains_key(header::RETRY_AFTER),
            case.wait,
            "{line}"
        );
        if let Some(wait) = headers.get(header::RETRY_AFTER) {
            let wait = wait.to_str().unwrap();
            assert!((1..=3600).contains(&wait.parse::<i32>().unwrap()));
            text = text.replace(&format!(":{wait}}}"), ":0}");
        }
        if (status, &text) != (expected.0, &expected.1) {
            wrong.push(format!("{line}\n  {status} {text}, not {expected:?}"));
        }
        assert_eq!(headers[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
        assert!(!headers.contains_key(header::SET_COOKIE), "{line}");
        // The channel of a visitor is written after the answer.
        let mut now = rows(&mut admin, &head.state).await;
        for _ in 0..40 {
            if now == left {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            now = rows(&mut admin, &head.state).await;
        }
        if now != left {
            wrong.push(format!("{line}\n  {now:#?}\n  not {left:#?}"));
        }
        let purged = purges(&std::mem::take(&mut *told.lock().unwrap()));
        if purged != case.purged {
            wrong.push(format!("{line}\n  purged {purged:?}"));
        }
        count += 1;
    }
    run(&mut admin, &head.empty).await;
    let first: Vec<_> = wrong.iter().take(12).collect();
    assert!(
        wrong.is_empty(),
        "{} wrong of {count}: {first:#?}",
        wrong.len()
    );
    println!("{count} cases, {other} of them not a 500 here, {handed} handed on");
    assert!(count > if narrow { 100 } else { 800 } && (narrow || other > 20));
    assert!(shared.db.shutdown(Duration::from_secs(10)).await);
    if narrow {
        Bench(admin).forget(LOGIN).await;
    }
}

/// No page or app sends these.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_body_too_long_or_too_deep_is_a_bad_one() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    run(&mut admin, &head().empty).await;
    let auth = server(|_| json!({ "id": P }));
    let cx = cx(&url, Some(&auth), CLOSED);
    let long = format!(r#"{{"accountType":"individual"}}{}"#, " ".repeat(MAX_BODY));
    let deep = format!(r#"{{"x":{}{}}}"#, "[".repeat(200), "]".repeat(200));
    for body in [long, deep, r#"{"x":1e400}"#.to_owned()] {
        for (route, _) in ALL {
            let (status, _, text) = ask(&cx, request(route, Some(P), body.clone())).await;
            let expected = match route {
                "account-type" => (400, r#"{"error":"invalid_account_type"}"#),
                "locale" if body.len() > MAX_BODY => (413, r#"{"error":"payload_too_large"}"#),
                "locale" => (400, r#"{"error":"bad_request"}"#),
                _ => (400, r#"{"error":"Invalid body"}"#),
            };
            assert_eq!((status, text.as_str()), expected, "{route}");
        }
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
}

/// As `oracle/dev.ts` recorded it: `route()` has no limiter there, but the one PATCH asks by itself stays.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn in_development_only_the_limiter_of_route_is_off() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let empty = head().empty;
    let auth = server(|_| json!({ "id": P }));
    let live = cx(&url, Some(&auth), CLOSED);
    let mut dev = live.clone();
    let mut settings = vec![("NODE_ENV".to_owned(), "development".to_owned())];
    for name in [
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    ] {
        settings.push((name.to_owned(), live.config.get(name).unwrap().to_owned()));
    }
    dev.config = Arc::new(Config::new(settings));
    for (cx, refused_after) in [(&live, 12), (&dev, usize::MAX)] {
        run(&mut admin, &empty).await;
        for n in 0..14 {
            let (status, _, _) = ask(cx, request("account-type", Some(P), "{}")).await;
            let expected = if n < refused_after { 400 } else { 429 };
            assert_eq!(status, expected, "account-type {n}");
        }
        for n in 0..22 {
            let (status, _, _) = ask(cx, request("", Some(P), "{}")).await;
            assert_eq!(status, if n < 20 { 200 } else { 429 }, "PATCH {n}");
        }
    }
    run(&mut admin, &empty).await;
    assert!(live.db.shutdown(Duration::from_secs(10)).await);
}

/// The visitor leaves while the shop waits for a lock. A business without one must not be what is left.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves_still_gets_the_shop() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let head = head();
    run(&mut admin, &head.empty).await;
    let auth = server(|_| json!({ "id": P }));
    let cx = cx(&url, Some(&auth), CLOSED);
    run(
        &mut admin,
        r#"BEGIN; LOCK TABLE "Seller" IN EXCLUSIVE MODE"#,
    )
    .await;
    let body = r#"{"accountType":"business","businessName":"Lan shop"}"#;
    let asked = ask(&cx, request("account-type", Some(P), body));
    let left = tokio::time::timeout(Duration::from_secs(2), asked).await;
    assert!(left.is_err());
    run(&mut admin, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let shops = r#"SELECT s.name || ' ' || h.handle || ' ' || p."accountType" FROM "Seller" s JOIN "Handle" h ON h."sellerId" = s.id JOIN "Profile" p ON p.id = s."ownerId""#;
    assert_eq!(
        rows(&mut admin, shops).await,
        ["Lan shop lan-shop business"]
    );
    run(&mut admin, &head.empty).await;
}
