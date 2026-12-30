//! Both methods against `oracle/blocks.ts`: answers and rows of TypeScript. There the caller was mocked; here a stand-in auth server says
//! who a token names. What follows a call's end belongs to `server_finish.rs`; here it is written down.

use std::{
    cell::RefCell,
    io::{Read, Write},
    net::TcpListener,
    thread,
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
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::server_session::EndedCallRow;

const RECORDED: &str = include_str!("../../tests/fixtures/area-blocks-1.json");
const CASES: &str = concat!(
    include_str!("../../tests/fixtures/area-blocks-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-3.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-4.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-5.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-6.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-7.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-8.jsonl"),
    include_str!("../../tests/fixtures/area-blocks-1-9.jsonl"),
);
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const A: &str = "00000000-0000-4000-8000-00000000abc1";
const FAILED: &str = r#"{"error":"internal_error"}"#;

thread_local! {
    /// A test has a thread of its own, with all of its tasks.
    static ENDED: RefCell<Vec<String>> = RefCell::default();
}

pub(super) async fn after_call_ended(_: &Cx, before: EndedCallRow, reason: CallEndReason) {
    // Never before the answer's own work is through with it.
    tokio::task::yield_now().await;
    let (id, state) = (before.row.id, before.row.state.as_str());
    let line = format!("{id} {state} {}", reason.as_str());
    ENDED.with_borrow_mut(|ended| ended.push(line));
}

fn at(text: &str) -> usize {
    text.find(char::is_whitespace).unwrap_or(text.len())
}

/// It believes every token, and answers with the account that the token names. With `status` it refuses them all.
fn auth_server(status: Option<(&'static str, &'static str)>) -> String {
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
            let got = String::from_utf8_lossy(&got);
            let (status, body) = match status {
                Some((status, body)) => (status, body.to_owned()),
                None => {
                    let token = got.split_once("Bearer ").unwrap().1;
                    let claims = token[..at(token)].split('.').nth(1).unwrap();
                    let claims = base64::decode_lenient(claims);
                    let claims: Value = serde_json::from_slice(&claims).unwrap();
                    ("200 OK", json!({ "id": claims["sub"] }).to_string())
                }
            };
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// The settings of the recording.
fn cx(database: &str, auth: Option<&str>, case: &Settings) -> Cx {
    let mut settings = vec![
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", &*case.gates),
        ("MARKETPLACE_ALLOWED_OWNER_EMAILS", &*case.allow),
    ];
    if case.key {
        settings.push(("SUPABASE_SECRET_KEY", "words-for-a-test"));
    }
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
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// Made here, so that no key-shaped text is kept in a file.
fn token(who: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": who, "session_id": who }));
    format!("{head}.{claims}.c2ln")
}

struct Sent {
    status: u16,
    headers: HeaderMap,
    body: String,
}

async fn send(
    cx: &Cx,
    method: Method,
    query: &str,
    header: Option<(&str, String)>,
    body: Body,
) -> Sent {
    let path = format!("/api/blocks{query}");
    let mut request = Request::builder().method(method).uri(path);
    if let Some((name, value)) = header {
        request = request.header(name, value);
    }
    let request = request.body(body).unwrap();
    let service = any_service(routes().with_state(cx.clone()));
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let kind = head.headers.get(header::CONTENT_TYPE);
    let kind = kind.map(|kind| kind.to_str().unwrap());
    assert_eq!(kind, (!body.is_empty()).then_some(JSON_CONTENT_TYPE));
    Sent {
        status: head.status.as_u16(),
        headers: head.headers,
        body,
    }
}

fn bearer(who: &str) -> Option<(&'static str, String)> {
    Some(("authorization", format!("Bearer {}", token(who))))
}

const SAFETY: &str = "ugc-safety";

/// What a case says of the settings.
#[derive(PartialEq, Eq)]
struct Settings {
    gates: String,
    key: bool,
    allow: String,
}

impl Settings {
    fn usual() -> Self {
        Self {
            gates: SAFETY.to_owned(),
            key: true,
            allow: String::new(),
        }
    }
}

#[tokio::test]
async fn the_methods_next_answers_itself() {
    let cx = cx(NOWHERE, None, &Settings::usual());
    let sent = send(&cx, Method::OPTIONS, "", None, Body::empty()).await;
    assert_eq!((sent.status, &*sent.body), (204, ""));
    assert_eq!(sent.headers[header::ALLOW], "GET, HEAD, OPTIONS, POST");
    for method in [Method::PUT, Method::PATCH, Method::DELETE] {
        let sent = send(&cx, method, "", None, Body::empty()).await;
        assert_eq!((sent.status, &*sent.body), (405, ""));
    }
}

#[tokio::test]
async fn without_a_session_or_a_database() {
    let auth = auth_server(None);
    let guest = (401, r#"{"error":"auth_required"}"#);
    for (auth, header, expected) in [
        (Some(&*auth), None, guest),
        // Settings without a sign-in service, and no database: TypeScript throws.
        (None, bearer(A), (500, FAILED)),
        (Some(&*auth), bearer(A), (500, FAILED)),
    ] {
        let cx = cx(NOWHERE, auth, &Settings::usual());
        for method in [Method::GET, Method::POST] {
            let sent = send(&cx, method, "", header.clone(), Body::from("{")).await;
            assert_eq!((sent.status, &*sent.body), expected);
        }
    }
}

#[tokio::test]
async fn an_ended_session_is_forgotten_by_the_browser() {
    let gone = auth_server(Some((
        "403 Forbidden",
        r#"{"error_code":"session_not_found"}"#,
    )));
    let cx = cx(NOWHERE, Some(&gone), &Settings::usual());
    let session = format!(
        r#"{{"access_token":"{}","refresh_token":"r","expires_at":4102444800}}"#,
        token(A)
    );
    let cookie = ("cookie", format!("sb-127-auth-token={session}"));
    for method in [Method::GET, Method::POST] {
        let sent = send(&cx, method, "", Some(cookie.clone()), Body::empty()).await;
        assert_eq!(sent.status, 401);
        let forget = "sb-127-auth-token=; Path=/; Max-Age=0; Secure; SameSite=lax";
        assert_eq!(sent.headers.get(header::SET_COOKIE).unwrap(), forget);
    }
}

#[derive(Deserialize)]
struct Recorded {
    base: String,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    gates: Option<String>,
    key: Option<bool>,
    #[serde(default)]
    allow: String,
    sql: String,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    answers: Vec<Answer>,
}

#[derive(Debug, Deserialize)]
struct Step {
    m: char,
    /// Not there: A. `null`: nobody.
    #[serde(default = "a")]
    who: Option<String>,
    #[serde(default)]
    q: String,
    body: Option<String>,
    #[serde(default)]
    pad: usize,
    #[serde(default)]
    times: usize,
    /// Only the length of a long answer and its last characters were kept.
    #[serde(default)]
    tail: usize,
    sql: Option<String>,
    /// What is answered here on purpose.
    own: Option<(u16, String)>,
}

#[derive(Deserialize)]
struct Answer {
    got: (u16, String, Option<String>),
    #[serde(default)]
    after: Vec<String>,
    /// None: the same as after the step before.
    state: Option<String>,
}

#[allow(clippy::unnecessary_wraps)]
fn a() -> Option<String> {
    Some(A.to_owned())
}

async fn ask(cx: &Cx, step: &Step) -> (u16, String, Option<String>) {
    let method = if step.m == 'G' {
        Method::GET
    } else {
        Method::POST
    };
    let body = step.body.as_ref().map_or_else(Body::empty, |body| {
        let mut body = body.clone();
        while body.len() < step.pad {
            body.push(' ');
        }
        Body::from(body)
    });
    let who = step.who.as_deref().and_then(bearer);
    let Sent {
        status,
        headers,
        mut body,
    } = send(cx, method, &step.q, who, body).await;
    let wait = headers.get(header::RETRY_AFTER);
    let wait = wait.map(|wait| wait.to_str().unwrap());
    if let Some((before, seconds)) = body.split_once(r#""retryAfterSeconds":"#) {
        assert_eq!(wait, seconds.strip_suffix('}'));
        body = format!(r#"{before}"retryAfterSeconds":0}}"#);
    }
    if step.tail > 0 {
        assert!(body.is_ascii());
        body = format!("{} {}", body.len(), &body[body.len() - step.tail..]);
    }
    (status, today(&body), wait.map(|_| "wait".to_owned()))
}

/// The answer of [`ids`].
async fn mounted(cx: &Cx, step: &Step) -> (u16, String) {
    let next = || StatusCode::MISDIRECTED_REQUEST.into_response();
    let mut request = Request::builder().uri(format!("/api/blocks{}", step.q));
    if let Some((name, value)) = step.who.as_deref().and_then(bearer) {
        request = request.header(name, value);
    }
    let service = any_service(ids(next).with_state(cx.clone()));
    let request = request.body(Body::empty()).unwrap();
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let mut body = String::from_utf8(body.to_vec()).unwrap();
    if step.tail > 0 && !body.is_empty() {
        body = format!("{} {}", body.len(), &body[body.len() - step.tail..]);
    }
    (head.status.as_u16(), today(&body))
}

/// A session with the id of its person, as [`token`] names it.
fn signs_in(who: Uuid) -> String {
    format!(
        "INSERT INTO auth.users (id) VALUES ('{who}') ON CONFLICT DO NOTHING;
         INSERT INTO auth.sessions (id, user_id) VALUES ('{who}', '{who}') ON CONFLICT DO NOTHING"
    )
}

/// The time of a block that a step has just made is `now`, as in the recording.
fn today(body: &str) -> String {
    const KEY: &str = r#""blockedAt":""#;
    let mut parts = body.split(KEY);
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (at, rest) = part.split_once('"').unwrap();
        assert!(at.len() == 24 && at.ends_with('Z'), "{at}");
        let now = ("2026-12-2".."2028").contains(&at);
        out.extend([KEY, if now { "now" } else { at }, "\"", rest]);
    }
    out
}

async fn run(on: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(on).await.unwrap();
}

/// `AREA_BLOCKS_1_DB` is `W/bin/fleetdb area-blocks-1`; its tables are emptied.
fn database() -> String {
    checked(std::env::var("AREA_BLOCKS_1_DB").unwrap())
}

fn checked(url: String) -> String {
    let throwaway = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(throwaway, "not the throwaway database");
    url
}

/// What `after_call_ended` was given, once `expected` lines are there.
async fn ended(expected: usize) -> Vec<String> {
    for _ in 0..200 {
        if ENDED.with_borrow(Vec::len) >= expected {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }
    let mut ended = ENDED.take();
    ended.sort();
    ended
}

/// `AREA_BLOCKS_1_LOGIN`: the same database with the login of `oracle/grants.toml`, for the route alone.
/// `AREA_BLOCKS_1_CASES`: another recording, such as the whole of `oracle/full/blocks.jsonl.gz`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = database();
    let login = std::env::var("AREA_BLOCKS_1_LOGIN").map_or_else(|_| url.clone(), checked);
    let recorded: Recorded = serde_json::from_str(RECORDED).unwrap();
    let full = std::env::var("AREA_BLOCKS_1_CASES");
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let auth = auth_server(None);
    // One at a time: the login may not have more connections than two containers need.
    let mut open: Option<(Settings, Cx)> = None;
    let (mut steps, mut handed, mut ids, mut wrong) = (0, 0, 0, Vec::new());
    for line in full.as_deref().unwrap_or(CASES).lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        // The function wants the table, which every database has.
        if case.name == r#"no "SellerBlock""# {
            continue;
        }
        let settings = Settings {
            gates: case.gates.clone().unwrap_or_else(|| SAFETY.to_owned()),
            key: case.key.unwrap_or(true),
            allow: case.allow.clone(),
        };
        let cx = match open.take() {
            Some((known, cx)) if known == settings => cx,
            before => {
                if let Some((_, cx)) = before {
                    cx.db.shutdown(Duration::from_secs(5)).await;
                }
                cx(&login, Some(&auth), &settings)
            }
        };
        open = Some((settings, cx.clone()));
        run(&mut owner, &format!("{}{}", recorded.base, case.sql)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        let mut last = "";
        for (step, answer) in case.steps.iter().zip(&case.answers) {
            if let Some(sql) = &step.sql {
                run(&mut owner, sql).await;
            }
            if let Some([away, _]) = &case.away {
                run(&mut owner, away).await;
            }
            if step.times > 0 {
                // All of them in one window of the limiter.
                while DbTime::now().millis() % 3_600_000 > 3_570_000 {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                for _ in 1..step.times {
                    ask(&cx, step).await;
                }
            }
            if let Some(who) = step
                .who
                .as_deref()
                .and_then(|who| Uuid::try_parse(who).ok())
            {
                run(&mut owner, &signs_in(who)).await;
            }
            let got = ask(&cx, step).await;
            if step.m == 'G' {
                // The route that is mounted answers the same, or leaves it to Next.
                let mounted = mounted(&cx, step).await;
                if mounted.0 == 421 {
                    let list = got.0 != 200 || step.tail > 0 || got.1.contains(r#""blocked""#);
                    assert!(list && mounted.1.is_empty(), "{step:?}");
                    handed += 1;
                } else {
                    assert_eq!(mounted, (got.0, got.1.clone()), "{step:?}");
                    ids += 1;
                }
            }
            let after = ended(answer.after.len()).await;
            if let Some([_, back]) = &case.away {
                run(&mut owner, back).await;
            }
            let state: String = sqlx::query_scalar(AssertSqlSafe(&*recorded.state))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            last = answer.state.as_deref().unwrap_or(last);
            let expected = match &step.own {
                Some((status, body)) => (*status, body.clone(), None),
                None => answer.got.clone(),
            };
            if (&got, &after, &*state) != (&expected, &answer.after, last) {
                let (name, was) = (&case.name, &answer.after);
                wrong.push(format!(
                    "{name}: {step:?}\n{got:?} {after:?}\n{state}\nnot\n{expected:?} {was:?}\n{last}"
                ));
            }
            steps += 1;
        }
    }
    println!(
        "{steps} answers, {handed} of them handed on, {} wrong",
        wrong.len()
    );
    wrong.truncate(12);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(
        steps > 500 && handed > 50 && ids > 50,
        "{steps} {handed} {ids}"
    );
}

/// The visitor closes the page while the block waits for another one of the same two.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_call_ends_also_when_the_visitor_leaves() {
    const BLOCK: &str = r#"INSERT INTO "ForumUserBlock"("blockerProfileId", "blockedProfileId") VALUES ('00000000-0000-4000-8000-00000000abc1', '00000000-0000-4000-8000-00000000abc2')"#;
    let url = database();
    let recorded: Recorded = serde_json::from_str(RECORDED).unwrap();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let calls = CASES
        .lines()
        .find(|line| line.contains(r#""name":"calls""#));
    let calls: Case = serde_json::from_str(calls.unwrap()).unwrap();
    run(&mut owner, &format!("{}{}", recorded.base, calls.sql)).await;
    run(&mut owner, &format!("BEGIN; {BLOCK}")).await;
    let cx = cx(&url, Some(&auth_server(None)), &Settings::usual());
    let body = Body::from(r#"{"sellerId":"s1","blocked":true}"#);
    let sending = send(&cx, Method::POST, "", bearer(A), body);
    let left = tokio::time::timeout(Duration::from_millis(700), sending).await;
    assert!(left.is_err(), "it did not wait");
    run(&mut owner, "ROLLBACK").await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let live = "SELECT count(*) FROM call_session WHERE state <> 'ended' AND least(caller_id, callee_id) = $1::uuid AND greatest(caller_id, callee_id) = '00000000-0000-4000-8000-00000000abc2'";
    let live: i64 = sqlx::query_scalar(live)
        .bind(A)
        .fetch_one(&mut owner)
        .await
        .unwrap();
    let rows: (i64, i64) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM "ForumUserBlock"), (SELECT count(*) FROM "SellerBlock")"#,
    )
    .fetch_one(&mut owner)
    .await
    .unwrap();
    assert_eq!((live, rows), (0, (1, 1)));
    assert_eq!(ENDED.take().len(), 3);
}
