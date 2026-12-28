//! `oracle/route.ts`: the answers and rows of TypeScript, on equal rows. Who asks is another unit's and was mocked there as here.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::Method,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Mutex as AsyncMutex, Notify},
};

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-feedback-1-route.jsonl");
/// The tests with a database empty the same tables.
static DATABASE: AsyncMutex<()> = AsyncMutex::const_new(());
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

#[derive(Deserialize)]
struct Head {
    state: String,
    empty: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    method: String,
    /// One character for each byte, as in `agent`.
    body: String,
    ip: Option<String>,
    who: Option<String>,
    admin: Option<bool>,
    agent: Option<Vec<String>>,
    #[serde(default)]
    before: Vec<String>,
    #[serde(default)]
    after: Vec<String>,
    /// The code Rust answers instead, with 400 and nothing saved (DECISIONS-2 21 and 27).
    differs: Option<String>,
    status: u16,
    /// Every header the route sets itself.
    #[serde(rename = "type")]
    headers: String,
    text: String,
    /// The seeded rows / the new row / the limiter.
    left: String,
    /// Whether the failure was logged.
    log: bool,
}

fn cases(file: &str) -> (Head, Vec<Case>) {
    let mut lines = file.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
}

fn bytes(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

/// Everybody is this one, and asking sets a cookie.
#[derive(Clone, Default)]
struct Known {
    id: Option<String>,
    admin: bool,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Known {
    fn told<T>(&self, who: T, question: &str, headers: &HeaderMap, ip: &str) -> Told<T> {
        let token = headers.get("authorization").map(|v| v.to_str().unwrap());
        let line = format!("{question} {ip} {}", token.unwrap_or("-"));
        self.asked.lock().unwrap().push(line);
        let cookies = ["a=1; Path=/", "b=2; Path=/"].map(HeaderValue::from_static);
        Told {
            who,
            cookies: cookies.to_vec(),
        }
    }
}

impl Who for Known {
    async fn profile_id(&self, _: &Cx, headers: &HeaderMap, ip: &str) -> Told<Option<String>> {
        self.told(self.id.clone(), "id", headers, ip)
    }

    async fn admin(&self, _: &Cx, headers: &HeaderMap, ip: &str) -> Told<bool> {
        self.told(self.admin, "admin", headers, ip)
    }
}

fn cx(database: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    }
}

fn request(method: &str, ip: &str, body: impl Into<Body>) -> Request {
    Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri("/api/feedback")
        .extension(ClientIp(Arc::from(ip)))
        .body(body.into())
        .unwrap()
}

/// Status, headers and body.
async fn ask(cx: &Cx, who: &Known, request: Request) -> (u16, HeaderMap, String) {
    let service = any_service(routes_for(who.clone()).with_state(cx.clone()));
    let answer = Handler::call(service, request, ()).await;
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = to_bytes(answer.into_body(), 1000).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

async fn send(cx: &Cx, case: &Case) -> (u16, HeaderMap, String) {
    let who = Known {
        id: case.who.clone(),
        admin: case.admin.unwrap_or(true),
        ..Known::default()
    };
    let ip = case.ip.as_deref().unwrap_or("203.0.113.9");
    let mut request = request(&case.method, ip, bytes(&case.body));
    let usual = vec!["test-agent".to_owned()];
    for agent in case.agent.as_ref().unwrap_or(&usual) {
        let value = HeaderValue::from_bytes(&bytes(agent)).unwrap();
        request.headers_mut().append(header::USER_AGENT, value);
    }
    let got = ask(cx, &who, request).await;
    let set: Vec<_> = got.1.get_all("set-cookie").iter().collect();
    assert_eq!(set, ["a=1; Path=/", "b=2; Path=/"], "{}", case.body);
    got
}

fn check(case: &Case, (status, headers, text): &(u16, HeaderMap, String)) {
    let name = format!("{} {}", case.method, case.body);
    if let Some(code) = &case.differs {
        assert_eq!(case.status == 500, !case.body.contains(r#""n":"#), "{name}");
        let expected = format!(r#"{{"error":"{code}"}}"#);
        assert_eq!((*status, text), (400, &expected), "{name}");
    } else {
        assert_eq!((*status, text), (case.status, &case.text), "{name}");
        let own = headers.iter().filter(|(name, _)| {
            // Next's server names the length itself; the cookies are the test's.
            !["content-length", "set-cookie"].contains(&name.as_str())
        });
        let own: Vec<_> = own
            .map(|(name, value)| format!("{name}: {}", value.to_str().unwrap()))
            .collect();
        assert_eq!(own.join("; "), case.headers, "{name}");
    }
}

/// The lines a live server writes, of every crate; without a subscriber crate.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

struct Line(String);

impl tracing::field::Visit for Line {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0 += &format!("{field}={value:?} ");
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, line: &tracing::Metadata<'_>) -> bool {
        *line.level() <= tracing::Level::INFO
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut line = Line(format!("{} ", event.metadata().level()));
        event.record(&mut line);
        self.0.lock().unwrap().push(line.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[test]
fn the_limit_is_that_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    let mut sites = file["sites"].as_array().unwrap().iter();
    let site = sites.find(|site| site["file"] == "src/app/api/feedback/route.ts");
    let ours = json!({
        "file": "src/app/api/feedback/route.ts", "kind": "window", "key": "profileId || ip", "window": "1 h",
        "bucket": PER_SENDER.bucket, "limit": PER_SENDER.max, "strict": PER_SENDER.strict,
    });
    assert_eq!(site, Some(&ours));
    assert_eq!(PER_SENDER.window_sec, 3600);
}

/// What the body of each `POST` becomes, against the row TypeScript wrote. Needs no database.
#[test]
fn a_report_is_read_as_typescript_reads_it() {
    let (mut kept, mut refused) = (0, 0);
    for case in cases(CASES).1 {
        // Broken as JSON or refused by the database: not this function's.
        if case.method != "POST" || !matches!(case.status, 201 | 400) {
            continue;
        }
        let Ok(body) = js_compat::json::parse_bytes(&bytes(&case.body)) else {
            continue;
        };
        match Report::read(&body) {
            Ok(report) => {
                let shown =
                    |text: Option<String>| text.map_or("-".to_owned(), |t| format!("<{t}>"));
                let (email, url) = (shown(report.email), shown(report.url));
                let row = format!(" / t|{}|{}|{email}|{url}|", report.kind, report.message);
                assert!(case.left.contains(&row), "{}: {row}", case.body);
                assert_eq!(case.status, 201, "{}", case.body);
                kept += 1;
            }
            Err(refused_with) => {
                assert_eq!(refused_with, Refused::Empty, "{}", case.body);
                assert_eq!(case.text, r#"{"error":"empty"}"#, "{}", case.body);
                refused += 1;
            }
        }
    }
    assert!(kept > 50 && refused > 5, "{kept} {refused}");
}

/// Nobody listens at the database's address: a report is refused, never taken unlimited, and `PATCH` still says what is wrong with it.
#[tokio::test]
async fn without_a_database() {
    let cx = cx(NOWHERE);
    let (mut decided, mut failed) = (0, 0);
    for case in cases(CASES).1 {
        if case.method == "POST" {
            continue;
        }
        let got = send(&cx, &case).await;
        if case.differs.is_some() || matches!(case.status, 400 | 403) {
            check(&case, &got);
            decided += 1;
        } else {
            let failure = (503, r#"{"error":"save_failed"}"#);
            assert_eq!((got.0, got.2.as_str()), failure, "{}", case.body);
            failed += 1;
        }
    }
    assert!(decided > 15 && failed > 30, "{decided} {failed}");
    for (method, status, text) in [
        ("POST", 429, r#"{"error":"rate_limited"}"#),
        ("PATCH", 403, r#"{"error":"forbidden"}"#),
        ("OPTIONS", 204, ""),
        ("GET", 405, ""),
        ("HEAD", 405, ""),
        ("PUT", 405, ""),
        ("DELETE", 405, ""),
    ] {
        let got = ask(&cx, &Known::default(), request(method, "203.0.113.9", "{}")).await;
        assert_eq!((got.0, got.2.as_str()), (status, text), "{method}");
        assert!(!got.1.contains_key("retry-after"));
        if method == "OPTIONS" {
            assert_eq!(got.1["allow"], "OPTIONS, PATCH, POST");
        }
    }
}

#[tokio::test]
async fn each_method_asks_its_own_question_about_the_visitor() {
    let (cx, who) = (cx(NOWHERE), Known::default());
    for method in ["POST", "PATCH", "GET"] {
        let mut request = request(method, "2001:db8::7", "");
        let token = HeaderValue::from_static("Bearer x");
        request.headers_mut().insert("authorization", token);
        ask(&cx, &who, request).await;
    }
    let asked = who.asked.lock().unwrap().clone();
    assert_eq!(
        asked,
        ["id 2001:db8::7 Bearer x", "admin 2001:db8::7 Bearer x"]
    );
}

/// Who asks is known only when the test says so.
#[derive(Clone, Default)]
struct Slow {
    asked: Arc<Notify>,
    go: Arc<Notify>,
}

impl Slow {
    async fn told<T>(&self, who: T) -> Told<T> {
        self.asked.notify_one();
        self.go.notified().await;
        let cookies = Vec::new();
        Told { who, cookies }
    }
}

impl Who for Slow {
    async fn profile_id(&self, _: &Cx, _: &HeaderMap, _: &str) -> Told<Option<String>> {
        self.told(None).await
    }

    async fn admin(&self, _: &Cx, _: &HeaderMap, _: &str) -> Told<bool> {
        self.told(true).await
    }
}

/// The visitor leaves while the session is looked up, which is before anything else has begun.
async fn leave(cx: &Cx, request: Request) {
    let who = Slow::default();
    let service = any_service(routes_for(who.clone()).with_state(cx.clone()));
    let asked = who.asked.clone();
    let left = tokio::select! {
        _ = Handler::call(service, request, ()) => false,
        () = asked.notified() => true,
    };
    assert!(left, "answered too early");
    who.go.notify_one();
}

#[tokio::test]
async fn a_visitor_who_leaves_stops_neither_question() {
    let cx = cx(NOWHERE);
    let read = Arc::new(Notify::new());
    let seen = read.clone();
    // The body is asked for only after the gate.
    let body = futures_util::stream::once(async move {
        seen.notify_one();
        Ok::<_, std::io::Error>(r#"{"id":"x"}"#)
    });
    leave(&cx, request("PATCH", "ip", Body::from_stream(body))).await;
    let read = tokio::time::timeout(Duration::from_secs(5), read.notified()).await;
    assert!(read.is_ok());
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_report_is_kept_when_its_visitor_leaves() {
    let _alone = DATABASE.lock().await;
    let url = std::env::var("FEEDBACK_DB").unwrap();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let message = format!(
        "left at {}",
        OffsetDateTime::now_utc().unix_timestamp_nanos()
    );
    let body = json!({ "message": message }).to_string();
    leave(&cx(&url), request("POST", &message, body)).await;
    let mut kept = 0_i64;
    for _ in 0..50 {
        let count = sqlx::query_scalar(r#"SELECT count(*) FROM "Feedback" WHERE message = $1"#);
        kept = count.bind(&message).fetch_one(&mut owner).await.unwrap();
        if kept > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(kept, 1);
}

#[tokio::test]
async fn a_body_beyond_what_next_keeps_is_a_bad_body() {
    let cx = cx(NOWHERE);
    let who = Known {
        admin: true,
        ..Known::default()
    };
    // 503: read whole, and there is no database.
    for (pad, status) in [(3_000_000, 503), (MAX_BODY, 400)] {
        let body = format!(r#"{{"id":"c1"}}{}"#, " ".repeat(pad));
        let got = ask(&cx, &who, request("PATCH", "203.0.113.9", body)).await;
        assert_eq!(got.0, status, "{pad}");
    }
}

/// `FEEDBACK_DB="$(fleetdb area-feedback-1)"`: a throwaway database with the site's tables. Two of them are emptied.
/// `FEEDBACK_LOGIN`: the same database with the login of `oracle/grants.toml`, for the route alone.
/// `FEEDBACK_CASES`: another recording, `oracle/full/route.jsonl.gz` unpacked.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let _one = DATABASE.lock().await;
    let url = std::env::var("FEEDBACK_DB").unwrap();
    let login = std::env::var("FEEDBACK_LOGIN").unwrap_or_else(|_| url.clone());
    for url in [&url, &login] {
        assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"));
    }
    let full = std::env::var("FEEDBACK_CASES").map(|path| std::fs::read_to_string(path).unwrap());
    let log = Log::default();
    // With one listener in the process, a line that another test's thread reaches first stays silent for all of them.
    let _second = tracing::Dispatch::new(log.clone());
    let _guard = tracing::subscriber::set_default(log.clone());
    let cx = cx(&login);
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let mut run = async |text: &str| {
        let text = AssertSqlSafe(text.to_owned());
        sqlx::raw_sql(text).execute(&mut sql).await.unwrap();
    };
    let mut reader = PgConnection::connect(&url).await.unwrap();
    let (head, cases) = cases(full.as_deref().unwrap_or(CASES));
    let seeded =
        "c1=open;c2=resolved;c3=contacted;5=open; =weird;[object Object]=open;id-\u{fffd}=open";
    let count = cases.len();
    for case in cases {
        for text in head.empty.iter().chain(&case.before) {
            run(text).await;
        }
        log.0.lock().unwrap().clear();
        let got = send(&cx, &case).await;
        let lines = std::mem::take(&mut *log.0.lock().unwrap());
        for text in &case.after {
            run(text).await;
        }
        let left: String = sqlx::query_scalar(AssertSqlSafe(head.state.clone()))
            .fetch_one(&mut reader)
            .await
            .unwrap();
        check(&case, &got);
        if case.differs.is_some() {
            let limited = if case.method == "POST" {
                "feedback|203.0.113.9|1|7200"
            } else {
                ""
            };
            assert_eq!(left, format!("{seeded} /  / {limited}"), "{}", case.body);
        } else {
            assert_eq!(left, case.left, "{} {}", case.method, case.body);
        }
        let failures = lines
            .iter()
            .filter(|line| line.starts_with("ERROR message=[feedback] create failed error="));
        assert_eq!(failures.count() == 1, case.log, "{}: {lines:?}", case.body);
        let secret = lines.iter().any(|line| line.contains("someone@"));
        assert!(!secret, "{lines:?}");
    }
    assert!(count >= 190, "{count}");

    // The visitor leaves while the row waits for a lock; it is saved all the same.
    run(&head.empty[0]).await;
    let mut other = PgConnection::connect(&url).await.unwrap();
    let lock = r#"BEGIN; LOCK TABLE "Feedback""#;
    sqlx::raw_sql(lock).execute(&mut other).await.unwrap();
    let who = Known::default();
    let sent = request("POST", "198.51.100.4", r#"{"message":"hi"}"#);
    let left = tokio::time::timeout(Duration::from_millis(500), ask(&cx, &who, sent)).await;
    assert!(left.is_err());
    sqlx::raw_sql("COMMIT").execute(&mut other).await.unwrap();
    let mut rows = 0_i64;
    for _ in 0..200 {
        rows = sqlx::query_scalar(r#"SELECT count(*) FROM "Feedback""#)
            .fetch_one(&mut reader)
            .await
            .unwrap();
        if rows > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(rows, 1);
}

#[test]
fn an_answer_about_a_person_prints_nobody() {
    let told = Told {
        who: Some("0b9f6a52-3c1d-4e7f-8a90-1234567890ab"),
        cookies: vec![HeaderValue::from_static("session=x")],
    };
    assert_eq!(format!("{told:?}"), "Told { .. }");
}

/// Without the settings of a sign-in service nobody is an admin.
#[tokio::test]
async fn without_a_sign_in_service_nobody_is_an_admin() {
    let app = routes().with_state(cx(NOWHERE));
    let got = ask_app(&app, "PATCH", &[], r#"{"id":"c1"}"#).await;
    assert_eq!((got.0, &*got.2), (403, r#"{"error":"forbidden"}"#));
}

// ── With the real `Caller`, before stand-ins for the auth server and for Next ──

const ME: &str = "00000000-0000-4000-8000-000000000001";

fn in_seconds(left: i64) -> i64 {
    OffsetDateTime::now_utc().unix_timestamp() + left
}

/// A token whose signature the auth server has to judge. The signature part says whose it is; five letters would be no base64.
fn token(name: &str, left: i64) -> String {
    let part = |v: Value| js_compat::base64::encode_url(v.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256", "typ": "JWT" }));
    let body =
        part(json!({ "sub": ME, "email": format!("{name}@eno.vn"), "exp": in_seconds(left) }));
    format!("{head}.{body}.{name}")
}

fn cookie(token: &str, left: i64) -> String {
    format!(
        r#"sb-127-auth-token={{"access_token":"{token}","refresh_token":"r","expires_at":{}}}"#,
        in_seconds(left)
    )
}

async fn server(answer: impl Fn(&str) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(answer(&String::from_utf8_lossy(&got)).as_bytes())
                .await
                .unwrap();
        }
    });
    base
}

fn reply(status: &str, extra: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\n{extra}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

async fn ask_app(
    app: &Router,
    method: &str,
    headers: &[(&str, String)],
    body: &str,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(method)
        .uri("/api/feedback")
        .extension(ClientIp(Arc::from("203.0.113.9")));
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let answer = Handler::call(
        any_service(app.clone()),
        request.body(Body::from(body.to_owned())).unwrap(),
        (),
    )
    .await;
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = to_bytes(answer.into_body(), 1000).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn feedback_with_the_real_caller() {
    let _one = DATABASE.lock().await;
    let url = std::env::var("FEEDBACK_DB").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"));
    let auth = server(|head| {
        let token = head
            .lines()
            .find_map(|l| l.strip_prefix("authorization: Bearer "))
            .unwrap();
        match token.rsplit('.').next().unwrap() {
            "closed" => reply("403 Forbidden", "", r#"{"error_code":"session_not_found"}"#),
            "forged" => reply("403 Forbidden", "", r#"{"error_code":"bad_jwt"}"#),
            who => reply(
                "200 OK",
                "",
                &format!(r#"{{"id":"{ME}","email":"{who}@ENO.vn"}}"#),
            ),
        }
    })
    .await;
    let next = server(|head| {
        assert!(head.contains("x-eno-visitor-ip: 203.0.113.9"), "{head}");
        let set = format!(
            "Set-Cookie: {}; Path=/\r\n",
            cookie(&token("boss", 3600), 3600)
        );
        reply("200 OK", &set, &format!(r#"{{"userId":"{ME}"}}"#))
    })
    .await;
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", &*auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", " Boss@eno.vn ,"),
    ];
    let config = Config::new(settings.map(|(name, value)| (name.to_owned(), value.to_owned())));
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(&next, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };
    let app = routes().with_state(cx.clone());
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let bearer = |token: String| ("authorization", format!("Bearer {token}"));
    let session = |name: &str, left: i64| ("cookie", cookie(&token(name, left), left));
    let gone = "sb-127-auth-token=; Path=/; Max-Age=0; Secure; SameSite=lax";

    // Whose report it is, whose limit it counts for, and the cookie on the answer.
    for (case, headers, mine, cookie) in [
        ("nobody", vec![], false, None),
        ("the app", vec![bearer(token("member", 3600))], true, None),
        ("the web", vec![session("member", 3600)], true, None),
        (
            "a token that ended",
            vec![bearer(token("member", -5))],
            false,
            None,
        ),
        (
            "a forged token",
            vec![bearer(token("forged", 3600))],
            false,
            None,
        ),
        (
            "a session Next renews",
            vec![session("member", -5)],
            true,
            Some("access_token"),
        ),
        (
            "a session that was ended",
            vec![session("closed", 3600)],
            false,
            Some(gone),
        ),
    ] {
        sqlx::raw_sql(r#"TRUNCATE "Feedback", rl_window"#)
            .execute(&mut sql)
            .await
            .unwrap();
        let got = ask_app(&app, "POST", &headers, r#"{"message":"hi"}"#).await;
        assert_eq!((got.0, &*got.2), (201, r#"{"ok":true}"#), "{case}");
        let set = got.1.get("set-cookie").map(|v| v.to_str().unwrap());
        assert_eq!(set.is_some(), cookie.is_some(), "{case}: {set:?}");
        assert!(
            set.unwrap_or_default().contains(cookie.unwrap_or_default()),
            "{case}: {set:?}"
        );
        let row: (Option<String>, String) = sqlx::query_as(
            r#"SELECT (SELECT "profileId"::text FROM "Feedback"), (SELECT key FROM rl_window)"#,
        )
        .fetch_one(&mut sql)
        .await
        .unwrap();
        let expected = if mine {
            (Some(ME.to_owned()), ME.to_owned())
        } else {
            (None, "203.0.113.9".to_owned())
        };
        assert_eq!(row, expected, "{case}");
    }

    let seed = r#"TRUNCATE "Feedback"; INSERT INTO "Feedback" (id, message) VALUES ('c1', 'm')"#;
    for (case, headers, status, cookie) in [
        ("nobody", vec![], 403, None),
        (
            "an admin by the app's token",
            vec![bearer(token("boss", 3600))],
            403,
            None,
        ),
        ("somebody else", vec![session("member", 3600)], 403, None),
        ("the admin", vec![session("boss", 3600)], 200, None),
        (
            "the admin, renewed",
            vec![session("boss", -5)],
            200,
            Some("access_token"),
        ),
        ("ended", vec![session("closed", 3600)], 403, Some(gone)),
    ] {
        sqlx::raw_sql(seed).execute(&mut sql).await.unwrap();
        let got = ask_app(
            &app,
            "PATCH",
            &headers,
            r#"{"id":"c1","status":"resolved"}"#,
        )
        .await;
        let text = if status == 200 {
            r#"{"ok":true}"#
        } else {
            r#"{"error":"forbidden"}"#
        };
        assert_eq!((got.0, &*got.2), (status, text), "{case}");
        let set = got.1.get("set-cookie").map(|v| v.to_str().unwrap());
        assert_eq!(set.is_some(), cookie.is_some(), "{case}: {set:?}");
        assert!(
            set.unwrap_or_default().contains(cookie.unwrap_or_default()),
            "{case}: {set:?}"
        );
        let now: String = sqlx::query_scalar(r#"SELECT status FROM "Feedback""#)
            .fetch_one(&mut sql)
            .await
            .unwrap();
        assert_eq!(
            now,
            if status == 200 { "resolved" } else { "open" },
            "{case}"
        );
    }
}
