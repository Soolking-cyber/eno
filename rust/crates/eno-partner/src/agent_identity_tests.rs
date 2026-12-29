//! The four routes against the recording of `oracle/route.ts`, which ran those of TypeScript on such a database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{collections::HashMap, time::Duration};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderValue, Method},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use regress::Regex;
use sqlx::{Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::{replay::Call, *};
use crate::routes::{
    agent_identity, agent_identity_claim, agent_identity_claim_complete,
    agent_identity_claim_lookup,
};

const RECORDED: [&str; 4] = [
    include_str!("../tests/fixtures/area-agent-1-1.jsonl"),
    include_str!("../tests/fixtures/area-agent-1-2.jsonl"),
    include_str!("../tests/fixtures/area-agent-1-3.jsonl"),
    include_str!("../tests/fixtures/area-agent-1-4.jsonl"),
];
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

#[derive(Deserialize)]
struct Start {
    base: Vec<String>,
    /// What the auth server says of a token.
    users: HashMap<String, Value>,
    paths: HashMap<String, String>,
    own: String,
    ceremony: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: Vec<String>,
    undo: Vec<String>,
    steps: Vec<Step>,
    answers: Vec<Answer>,
    /// The rows of the routes and of `oauth_grant`.
    own: String,
    /// The rows of `agent_auth`.
    ceremony: String,
}

#[derive(Clone, Deserialize)]
struct Step {
    route: String,
    #[serde(default)]
    method: Option<String>,
    /// Null: signed out. Absent: the owner.
    #[serde(default = "owner")]
    user: Option<String>,
    origin: Option<Vec<String>>,
    kind: Option<String>,
    #[serde(default)]
    body: String,
    #[serde(default)]
    before: Vec<String>,
    times: Option<usize>,
    ip: Option<String>,
}

/// Status, headers, address, body, calls of the ceremony. Of a step that is repeated, the last.
#[derive(Deserialize)]
struct Answer(u16, String, Option<String>, String, Vec<Call>);

fn owner() -> Option<String> {
    Some("owner".to_owned())
}

fn recorded() -> (Start, Vec<Case>) {
    let mut lines = RECORDED.iter().flat_map(|file| file.lines());
    let start = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (start, cases.collect())
}

/// A server with one answer for each head of a request. Returns its address.
async fn server(answer: impl Fn(&str) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let answer = answer(&String::from_utf8_lossy(&got));
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply(headers: &str, body: &Value) -> String {
    let body = body.to_string();
    let size = body.len();
    format!("HTTP/1.1 200 OK\r\n{headers}Content-Length: {size}\r\n\r\n{body}")
}

/// Next renews the session `old-<user>` to that of the user, and ends any other.
async fn all_routes(database: &str) -> Router {
    let (start, _) = recorded();
    let auth = server(move |head| {
        let mut lines = head.lines();
        let token = lines.find_map(|line| line.strip_prefix("authorization: Bearer "));
        reply("", &start.users[token.unwrap()])
    });
    let next = server(|head| {
        assert!(head.contains("x-eno-visitor-ip: 203.0.113.9"), "{head}");
        let old = head.split_once(r#""access_token":"old-"#);
        let user = old.map(|(_, rest)| rest.split('"').next().unwrap());
        let cookies = match user {
            Some(user) => format!("Set-Cookie: {}; Path=/\r\n", session(user, 3600)),
            None => "Set-Cookie: sb-127-auth-token=; Max-Age=0\r\n".to_owned(),
        };
        let id = user.map(|_| "00000000-0000-4000-8000-000000000001");
        let cookies = format!("{cookies}Set-Cookie: b=2\r\n");
        reply(&cookies, &json!({ "userId": id }))
    });
    let keys = eno_oauth::oauth::OAuth::settings_from("test-secret-for-agent-auth");
    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("NEXT_PUBLIC_SUPABASE_URL", &*auth.await),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        (keys[0].0, &keys[0].1),
        (keys[1].0, &keys[1].1),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(&next.await, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    agent_identity::routes()
        .merge(agent_identity_claim::routes())
        .merge(agent_identity_claim_lookup::routes())
        .merge(agent_identity_claim_complete::routes())
        .with_state(cx)
}

/// The cookie of a session with so many seconds left.
fn session(token: &str, left: i64) -> String {
    let at = now() + left;
    let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": at });
    format!("sb-127-auth-token={session}")
}

fn oauth() -> eno_oauth::oauth_grant::OAuth {
    eno_oauth::oauth_grant::OAuth::new("https://eno.vn", Some(b"test-secret-for-agent-auth"))
}

/// What the answers of a case gave, for its later steps.
#[derive(Default)]
struct Seen(HashMap<&'static str, Vec<String>>);

impl Seen {
    /// `{code}` is the newest code, `{code1}` the first.
    fn fill(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (name, values) in &self.0 {
            for (at, value) in values.iter().enumerate() {
                text = text.replace(&format!("{{{name}{}}}", at + 1), value);
            }
            text = text.replace(&format!("{{{name}}}"), values.last().unwrap());
        }
        text
    }

    fn look(&mut self, name: &'static str, pattern: &str, text: &str) {
        if let Some(found) = Regex::new(pattern).unwrap().find(text) {
            let value = text[found.group(1).unwrap()].to_owned();
            self.0.entry(name).or_default().push(value);
        }
    }

    fn note(&mut self, to: &str, body: &str) {
        self.look("code", r#""user_code":"(\d+)""#, body);
        self.look("token", r#""claim_token":"(.*?)""#, body);
        self.look("ticket", "ticket=(.+)", to);
        if to.contains("ticket=") {
            let ticket = oauth().open_agent_ticket(self.0["ticket"].last().unwrap(), now());
            self.0
                .entry("nonce")
                .or_default()
                .push(ticket.unwrap().nonce);
        }
    }
}

fn tens(seconds: f64) -> i64 {
    (seconds / 10.0).round() as i64 * 10
}

/// Without what differs from run to run, as `plain` of the oracle.
fn plain(text: &str) -> String {
    let swap = |text: &str, pattern: &str, by: &dyn Fn(&str) -> String| {
        let (mut done, mut at) = (String::new(), 0);
        for found in Regex::new(pattern).unwrap().find_iter(text) {
            done.push_str(&text[at..found.start()]);
            done.push_str(&by(&text[found.range()]));
            at = found.end();
        }
        done + &text[at..]
    };
    let token = "clm_[a-f0-9]{20}_(?:[A-Za-z0-9_-]{43}|TOKEN)";
    let text = swap(text, token, &|_| "clm_REG_TOKEN".to_owned());
    let id = |id: &str| format!("{}_REG", &id[..3]);
    let text = swap(&text, "(?:reg|cla)_[a-f0-9]{20}", &id);
    let code = |_: &str| r#""user_code":"CODE""#.to_owned();
    let text = swap(&text, r#""user_code":"\d{6}""#, &code);
    let date = |date: &str| {
        let at = js_compat::date::parse(date.trim_matches('"')).unwrap();
        format!(r#""+{}""#, tens(at / 1000.0 - now() as f64))
    };
    let text = swap(&text, r#""\d{4}-\d\d-\d\dT[\d:]+\.000Z""#, &date);
    swap(&text, "ticket=[^&]+", &|ticket| {
        let ticket = ticket.trim_start_matches("ticket=");
        let ticket = oauth().open_agent_ticket(ticket, now()).unwrap();
        let end = serde_json::to_value(&ticket).unwrap()["exp"].as_f64();
        let hex = ticket.reg.len() == 20 && ticket.reg.bytes().all(|b| b.is_ascii_hexdigit());
        let left = tens(end.unwrap() - now() as f64);
        let shown = json!([hex, ticket.n, ticket.profile_id, ticket.seller_id, left]);
        format!("ticket={shown}")
    })
}

fn request(start: &Start, step: &Step, body: String) -> Request {
    let page = matches!(&*step.route, "lookup" | "complete");
    let method = step.method.as_deref().unwrap_or("POST");
    let mut request = Request::builder()
        .method(method)
        .uri(&start.paths[&step.route]);
    let ours: &[String] = &[String::from("https://eno.vn")];
    let origins = step.origin.as_deref();
    for origin in origins.unwrap_or(if page { ours } else { &[] }) {
        request = request.header(header::ORIGIN, origin);
    }
    if let Some(kind) = step.kind.as_ref().filter(|kind| !kind.is_empty()) {
        request = request.header(header::CONTENT_TYPE, kind);
    }
    if let Some(user) = &step.user {
        request = request.header(header::COOKIE, session(user, 3600));
    }
    let ip = step.ip.as_deref().unwrap_or("203.0.113.9");
    request
        .extension(ClientIp(Arc::from(ip)))
        .body(Body::from(body))
        .unwrap()
}

/// Status, headers, address and body.
async fn send(routes: &Router, request: Request) -> (u16, String, Option<String>, String) {
    let answer = routes.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let mut to = None;
    let mut headers = Vec::new();
    for (name, value) in answer.headers() {
        let value = value.to_str().unwrap();
        match name.as_str() {
            "location" => to = Some(value.to_owned()),
            "content-length" => {}
            "retry-after" => {
                assert!((1..=3600).contains(&value.parse::<u32>().unwrap()));
                headers.push("retry-after: N".to_owned());
            }
            name => headers.push(format!("{name}: {value}")),
        }
    }
    headers.sort_unstable();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (status, headers.join("\n"), to, body)
}

/// `with_calls`: the ceremony answers as recorded, and must be asked as recorded.
async fn play(
    routes: &Router,
    start: &Start,
    case: &Case,
    mut admin: Option<&mut PgConnection>,
    with_calls: bool,
) {
    let name = &case.name;
    let mut seen = Seen::default();
    for (step, expected) in case.steps.iter().zip(&case.answers) {
        for sql in &step.before {
            run(admin.as_deref_mut().unwrap(), &seen.fill(sql)).await;
        }
        let Answer(status, headers, to, body, calls) = expected;
        let mut last = None;
        for _ in 0..step.times.unwrap_or(1) {
            if with_calls {
                replay::expect(calls);
            }
            let asked = request(start, step, seen.fill(&step.body));
            last = Some(send(routes, asked).await);
            let none: [&str; 0] = [];
            assert_eq!(replay::wrong(), none, "{name}");
        }
        let got = last.unwrap();
        seen.note(got.2.as_deref().unwrap_or_default(), &got.3);
        let got = (got.0, got.1, got.2.as_deref().map(plain), plain(&got.3));
        let expected = (*status, headers.clone(), to.clone(), body.clone());
        assert_eq!(got, expected, "{name}: {}", step.body);
    }
}

async fn run(connection: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(connection).await.unwrap();
}

async fn state(connection: &mut PgConnection, sql: &str) -> String {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::query_scalar(sql).fetch_one(connection).await.unwrap()
}

/// These cases end before the first row is read.
#[tokio::test]
async fn what_needs_no_database_is_answered_as_in_typescript() {
    let routes = all_routes(NOWHERE).await;
    let (start, cases) = recorded();
    let names = [
        "identity: types",
        "identity: hints",
        "identity: no hint",
        "identity: bodies",
        "claim: bodies",
        "claim: refused",
        "identity and claim: any content type",
        "options",
        "lookup: origins",
        "lookup: who",
        "lookup: signed out and no form",
        "lookup: bodies",
        "complete: origins",
        "complete: who",
        "complete: signed out and no form",
        "complete: bodies",
    ];
    for name in names {
        let case = cases.iter().find(|case| case.name == name).unwrap();
        play(&routes, &start, case, None, true).await;
    }
}

#[tokio::test]
async fn other_methods_get_what_next_answers() {
    let routes = all_routes(NOWHERE).await;
    let (start, _) = recorded();
    for (name, path) in &start.paths {
        for method in ["GET", "HEAD", "PUT", "PATCH", "DELETE"] {
            let asked = Request::builder().method(method).uri(path);
            let asked = asked.body(Body::empty()).unwrap();
            let empty = (405, String::new(), None, String::new());
            assert_eq!(send(&routes, asked).await, empty, "{method} {path}");
        }
        if matches!(&**name, "lookup" | "complete") {
            let asked = Request::builder().method(Method::OPTIONS).uri(path);
            let asked = asked.body(Body::empty()).unwrap();
            let allowed = (204, "allow: OPTIONS, POST".to_owned(), None, String::new());
            assert_eq!(send(&routes, asked).await, allowed, "{path}");
        }
    }
}

/// The person of a renewed session is asked for again, with the new cookie: only so is the email known.
#[tokio::test]
async fn a_renewed_session_counts_and_its_cookies_go_on_the_answer() {
    let routes = all_routes(NOWHERE).await;
    let (start, cases) = recorded();
    let wrong_code = cases.iter().find(|case| case.name == "lookup: too many");
    let calls = &wrong_code.unwrap().answers[0].4;
    for (token, visitor, to, set, calls) in [
        ("old-owner", "203.0.113.9", "?e=code", 2, &calls[..]),
        ("old-unconfirmed", "203.0.113.9", "?e=email", 2, &[]),
        ("ended", "203.0.113.9", "", 2, &[]),
        ("old-owner", "off-edge", "", 0, &[]),
    ] {
        replay::expect(calls);
        let step = json!({ "route": "lookup", "body": "user_code=x", "ip": visitor, "user": null,
            "kind": "application/x-www-form-urlencoded" });
        let step: Step = serde_json::from_value(step).unwrap();
        let mut asked = request(&start, &step, step.body.clone());
        let cookie = HeaderValue::try_from(session(token, -5)).unwrap();
        asked.headers_mut().insert(header::COOKIE, cookie);
        let (status, headers, at, _) = send(&routes, asked).await;
        let none: [&str; 0] = [];
        assert_eq!(replay::wrong(), none, "{token}");
        let expected = (303, Some(format!("/oauth/agent{to}")));
        assert_eq!((status, at), expected, "{token}");
        assert_eq!(headers.matches("set-cookie: ").count(), set, "{token}");
    }
}

fn database() -> String {
    let url = std::env::var("AREA_AGENT_1_DB").unwrap();
    let ours = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(ours, "not a throwaway database");
    url
}

async fn play_all(with_calls: bool) {
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let routes = all_routes(&url).await;
    let (start, cases) = recorded();
    assert!(cases.len() > 50);
    for case in &cases {
        for sql in start.base.iter().chain(&case.sql) {
            run(&mut admin, sql).await;
        }
        // The limits count by the minute.
        while !(1..=50).contains(&(now() % 60)) {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        play(&routes, &start, case, Some(&mut admin), with_calls).await;
        for sql in &case.undo {
            run(&mut admin, sql).await;
        }
        let own = state(&mut admin, &start.own).await;
        assert_eq!(own, case.own, "{}", case.name);
        if !with_calls {
            let ceremony = state(&mut admin, &start.ceremony).await;
            assert_eq!(ceremony, case.ceremony, "{}", case.name);
        }
    }
}

/// `AREA_AGENT_1_DB="$(fleetdb area-agent-1)"`. Same answers, same questions to the ceremony, same rows of the limiter and the tickets.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_calls_and_rows_as_typescript() {
    play_all(true).await;
}

/// The same with the ceremony itself, and its rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_whole_ceremony_as_typescript() {
    play_all(false).await;
}
