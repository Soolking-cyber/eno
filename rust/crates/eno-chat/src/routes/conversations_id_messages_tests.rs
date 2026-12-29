//! Answers and rows recorded from TypeScript by `oracle/route.ts`. There the caller was mocked; here a cookie names the same person, and a
//! stand-in auth server says who that is and which address the account has.

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Instant,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, header},
    response::Response,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::{base64, json as js};
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::messages_id_reactions::tests::SESSIONS;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-000000000001";

/// What went to WhatsApp.
pub(super) mod stand_in {
    use std::sync::Mutex;

    use super::*;

    pub(super) static SENT: Mutex<Vec<Value>> = Mutex::new(Vec::new());

    #[allow(clippy::unused_async)]
    pub(in super::super) async fn send_whatsapp_text(_: &Cx, to: &str, body: &str) -> SendResult {
        SENT.lock().unwrap().push(json!([to, body]));
        SendResult::Failed {
            error: "wa_131047".to_owned(),
            outside_window: true,
        }
    }
}

/// The auth server: the account is the token's `sub`, and its address the token's `server`.
fn auth_server() -> String {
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
            let head = String::from_utf8(got).unwrap();
            let token = head.split("Bearer ").nth(1).unwrap_or_default();
            let claims = base64::decode_lenient(token.split('.').nth(1).unwrap_or_default());
            let claims: Value = serde_json::from_slice(&claims).unwrap_or_default();
            let body = json!({ "id": claims["sub"], "email": claims["server"] }).to_string();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// The settings of the recording.
fn cx(database: &str, variant: &str, auth: &str) -> Cx {
    let gates = if variant == "on" {
        "ugc-safety,ios-hide-visa"
    } else {
        ""
    };
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("ITINERARY_THREADS_ENABLED", "true"),
        ("VISA_THREADS_ENABLED", "true"),
        ("TRIP_DESK_OWNER_EMAIL", "visa@example.test"),
        ("VISA_SHOP_OWNER_EMAIL", "visa@example.test"),
        ("IDENTITY_HASH_PEPPER", "pepper"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let db = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&db).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A session only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str, admin: bool) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let mail = if admin {
        "Admin@example.test"
    } else {
        "somebody@example.test"
    };
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub, "email": mail, "server": mail });
    format!("{}.{}.c2ln", part(json!({ "alg": "HS256" })), part(claims))
}

fn cookie(sub: &str, admin: bool) -> String {
    let session = json!({
        "access_token": token(sub, admin), "refresh_token": "r", "expires_at": 4_102_444_800_u64, "token_type": "bearer",
        "user": { "id": sub }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    format!("sb-127-auth-token=base64-{session}")
}

#[derive(Debug, Deserialize)]
struct Step {
    to: String,
    /// Not there: P. `null`: nobody.
    #[serde(default = "buyer")]
    who: Option<String>,
    body: String,
    ua: Option<String>,
    #[serde(default)]
    admin: bool,
    #[serde(default)]
    agent: bool,
    /// Runs before.
    sql: Option<String>,
    /// What another transaction has open while the request runs.
    hold: Option<String>,
}

#[allow(clippy::unnecessary_wraps)]
fn buyer() -> Option<String> {
    Some(P.to_owned())
}

fn step(to: &str, body: &Value) -> Step {
    serde_json::from_value(json!({ "to": to, "body": body.to_string() })).unwrap()
}

/// A path as a browser writes it.
fn path(thread: &str) -> String {
    let id: String = thread.bytes().map(|b| format!("%{b:02X}")).collect();
    format!("/api/conversations/{id}/messages")
}

fn to_next() -> Response {
    StatusCode::IM_A_TEAPOT.into_response()
}

async fn ask(cx: &Cx, request: Request) -> Response {
    let service = any_service(mount(Arc::default(), to_next).with_state(cx.clone()));
    Handler::call(service, request, ()).await
}

async fn send(cx: &Cx, step: &Step) -> Response {
    let mut request = Request::post(path(&step.to));
    if let Some(who) = &step.who {
        request = request.header("cookie", cookie(who, step.admin));
    }
    if let Some(ua) = &step.ua {
        // As a browser would send it: Latin-1.
        let ua: Vec<u8> = ua.chars().map(|c| c as u8).collect();
        request = request.header("user-agent", ua);
    }
    ask(cx, request.body(Body::from(step.body.clone())).unwrap()).await
}

/// As the MCP server asks.
async fn by_agent(cx: &Cx, step: &Step) -> Response {
    let state: Arc<ThreadMessages> = Arc::default();
    let agent = AgentActor {
        profile_id: step.who.as_deref().unwrap().parse().unwrap(),
        key_id: "key".to_owned(),
    };
    let body = js::parse(&step.body).unwrap();
    let sent = state.send_by_agent(cx, agent, &step.to, body).await;
    sent.map_or_else(Refusal::into_response, |sent| Json(sent).into_response())
}

async fn text_of(answer: Response) -> String {
    let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, "on", &auth_server());
    for method in [Method::GET, Method::PUT, Method::PATCH, Method::DELETE] {
        let request = Request::builder().method(method).uri(path("a"));
        let answer = ask(&cx, request.body(Body::empty()).unwrap()).await;
        assert_eq!(answer.status(), 405);
        assert_eq!(text_of(answer).await, "");
    }
    let request = Request::builder().method(Method::OPTIONS).uri(path("a"));
    let answer = ask(&cx, request.body(Body::empty()).unwrap()).await;
    assert_eq!(answer.status(), 204);
    assert_eq!(answer.headers()[header::ALLOW], "OPTIONS, POST");
    let mut own = step("a", &json!({ "body": "x" }));
    let answer = send(&cx, &own).await;
    assert_eq!(answer.status(), 500);
    assert_eq!(text_of(answer).await, r#"{"error":"internal_error"}"#);
    own.who = None;
    let answer = send(&cx, &own).await;
    assert_eq!(answer.status(), 401);
    assert_eq!(text_of(answer).await, r#"{"error":"auth_required"}"#);
}

/// Takes 23 seconds: with less time for all of them the third call would be cut off.
#[tokio::test]
async fn next_is_told_three_times_when_it_does_not_answer() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    thread::spawn(move || {
        let mut open = Vec::new();
        for stream in silent.incoming() {
            open.push(stream.unwrap());
            seen.fetch_add(1, Ordering::SeqCst);
        }
    });
    let mut cx = cx(NOWHERE, "on", "http://127.0.0.1:1");
    cx.bridge = Bridge::new(&base, &"s".repeat(32)).unwrap();
    let start = Instant::now();
    tell_next(&cx, "m".to_owned(), DbTime::now());
    assert!(cx.db.shutdown(Duration::from_secs(40)).await);
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    // The last one had its whole time.
    assert!(
        start.elapsed() >= Duration::from_secs(22),
        "{:?}",
        start.elapsed()
    );
}

#[derive(Deserialize)]
struct Case {
    name: String,
    variant: String,
    sql: String,
    steps: Vec<Step>,
    answers: Vec<Answer>,
}

/// Status, body, `Content-Type`, whether there is a `Retry-After`, what went to WhatsApp, and which rows went (`-`) and came (`+`). None: a
/// table is away.
type Answer = (u16, String, String, bool, String, Option<Vec<String>>);

const BASE: &str = include_str!("../../tests/fixtures/conversations-id-messages-base.sql");
const STATE: &str = include_str!("../../tests/fixtures/conversations-id-messages-state.sql");
macro_rules! fixture {
    ($($name:literal)*) => {
        concat!($(include_str!(concat!("../../tests/fixtures/conversations-id-messages-", $name, ".jsonl"))),*)
    };
}
const KEPT: &str = fixture!("1" "2" "3" "4" "5" "6" "7" "8" "9" "10" "11" "12" "13" "14");

/// `@@-1000@@` is one second before `start`.
fn moments(text: &str, start: i64) -> String {
    let parts = text.split("@@").enumerate();
    let parts = parts.map(|(i, part)| match part.parse::<f64>() {
        Ok(ms) if i % 2 == 1 => {
            let at = DbTime::from_millis(start + ms.round() as i64).unwrap();
            at.to_string().trim_end_matches('Z').to_owned()
        }
        _ => part.to_owned(),
    });
    parts.collect()
}

/// Puts what `new` says in the place of the first value after `key`, up to `end`.
fn value(text: String, key: &str, end: char, new: &str, is_new: impl Fn(&str) -> bool) -> String {
    let Some((head, rest)) = text.split_once(key) else {
        return text;
    };
    let (old, tail) = rest.split_at(rest.find(end).unwrap());
    if is_new(old) {
        format!("{head}{key}{new}{tail}")
    } else {
        text
    }
}

/// New ids and moments as the recording writes them.
fn plain(text: String) -> String {
    let is_id = |id: &str| id.len() == 25 && id.starts_with('c');
    let text = value(text, r#""id":""#, '"', "new", is_id);
    let text = value(text, r#""createdAt":""#, '"', "@", |at| {
        at.starts_with("20")
    });
    value(text, r#""retryAfterSeconds":"#, '}', "0", |_| true)
}

/// Where the port decided on another answer than TypeScript's; the rows of these cases are not compared.
fn decided(step: &Step) -> Option<(u16, &'static str)> {
    let says = match (&*step.body, step.to.contains('\0')) {
        (_, true) => (404, r#"{"error":"not_found"}"#),
        // Decision 27.
        ("null", _) => (400, r#"{"error":"empty"}"#),
        (r#"{"body":"a\u0000b"}"#, _) => (400, r#"{"error":"bad_request"}"#),
        (r#"{"body":"a","replyToId":"\u0000"}"#, _) => (200, ""),
        // Decision 21.
        (r#"{"body":"a","offerAmount":1e999}"#, _) => (400, r#"{"error":"bad_request"}"#),
        // Decision 24: TypeScript drops the half at the end.
        (r#"{"body":"half \ud83d"}"#, _) => (200, "half \u{fffd}\""),
        _ => return None,
    };
    Some(says)
}

async fn run(conn: &mut PgConnection, sql: String) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(conn).await.unwrap();
}

/// `CONVERSATIONS_ID_MESSAGES_DB` is `W/bin/fleetdb shared-app_api_conversations_id_messages-1`; it is emptied.
fn database() -> String {
    let url = std::env::var("CONVERSATIONS_ID_MESSAGES_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

/// `CONVERSATIONS_ID_MESSAGES_FULL` may name the unpacked `oracle/full`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let full = std::env::var("CONVERSATIONS_ID_MESSAGES_FULL").ok();
    let cases = full.map_or_else(
        || KEPT.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    assert!(compare(&cases).await > 1000);
    a_visitor_who_leaves_does_not_stop_the_message().await;
}

async fn compare(cases: &str) -> usize {
    let url = database();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut other = PgConnection::connect(&url).await.unwrap();
    let auth = auth_server();
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in cases.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let start = DbTime::now().millis();
        run(
            &mut owner,
            format!("{BASE};{}{SESSIONS}", moments(&case.sql, start)),
        )
        .await;
        assert_eq!(case.steps.len(), case.answers.len());
        let mut state: Vec<String> = Vec::new();
        // After a step that is Next's the rows are no longer those of the recording.
        let mut apart = false;
        for (step, answer) in case.steps.iter().zip(&case.answers) {
            let (status, body, kind, retry, relayed, rows) = answer;
            let what = format!("{} ({}): {step:?}", case.name, case.variant);
            if let Some(sql) = &step.sql {
                run(&mut owner, moments(sql, start)).await;
            }
            // What staff write in somebody's support thread is not answered here.
            let own_of = match &*step.to {
                "support" => Some('1'),
                "support2" => Some('7'),
                "support3" => Some('8'),
                _ => None,
            };
            let who = step.who.as_ref().and_then(|who| who.chars().last());
            let handed_on = step.admin && !step.agent && own_of.is_some() && who != own_of;
            apart |= handed_on;
            for row in rows.iter().flatten().filter(|_| !apart) {
                match row.strip_prefix('+') {
                    Some(came) => state.push(came.to_owned()),
                    None => {
                        let went = state.iter().position(|had| *had == row[1..]);
                        state.swap_remove(went.unwrap());
                    }
                }
            }
            state.sort_unstable();
            // A pool of its own, so that all work after the answer can be waited for.
            let cx = cx(&url, &case.variant, &auth);
            if let Some(hold) = &step.hold {
                let hold = moments(hold, start);
                let sql = format!("BEGIN; SET LOCAL session_replication_role = replica; {hold}");
                run(&mut other, sql).await;
            }
            let ask = async {
                if step.agent {
                    by_agent(&cx, step).await
                } else {
                    send(&cx, step).await
                }
            };
            let release = async {
                if step.hold.is_some() {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    run(&mut other, "COMMIT".to_owned()).await;
                }
            };
            let (got, ()) = tokio::join!(ask, release);
            assert!(cx.db.shutdown(Duration::from_secs(20)).await, "{what}");
            let sent = std::mem::take(&mut *stand_in::SENT.lock().unwrap());
            let retry_after = got.headers().get(header::RETRY_AFTER);
            if handed_on {
                steps += 1;
                assert_eq!(got.status(), StatusCode::IM_A_TEAPOT, "{what}");
                assert!(!got.headers().contains_key(header::SET_COOKIE), "{what}");
                assert_eq!(sent, Vec::<Value>::new(), "{what}");
                continue;
            }
            let head = (
                got.status().as_u16(),
                got.headers()[header::CONTENT_TYPE]
                    .to_str()
                    .unwrap()
                    .to_owned(),
                retry_after.is_some(),
                Value::Array(sent).to_string(),
            );
            let text = plain(text_of(got).await);
            steps += 1;
            if let Some((status, body)) = decided(step) {
                if head.0 != status || !text.contains(body) {
                    wrong.push(format!("{what}\n  {head:?} {text}"));
                }
                continue;
            }
            let expected = (*status, kind.clone(), *retry, relayed.clone());
            if head != expected || text != *body {
                wrong.push(format!("{what}\n  {head:?} {text}\n  {expected:?} {body}"));
            }
            if rows.is_none() || apart {
                continue;
            }
            let left: String = sqlx::query_scalar(AssertSqlSafe(STATE))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            let mut left: Vec<&str> = left.lines().collect();
            left.sort_unstable();
            if left != state {
                let more: Vec<_> = left
                    .iter()
                    .filter(|row| !state.contains(&(**row).to_owned()))
                    .collect();
                let less: Vec<_> = state
                    .iter()
                    .filter(|row| !left.contains(&row.as_str()))
                    .collect();
                wrong.push(format!("{what}\n  too much {more:#?}\n  missing {less:#?}"));
            }
        }
    }
    println!("{steps} answers");
    let first = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        first.join("\n")
    );
    steps
}

/// The message is saved and so is the answer for the next try.
async fn a_visitor_who_leaves_does_not_stop_the_message() {
    let url = database();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut other = PgConnection::connect(&url).await.unwrap();
    run(&mut owner, format!("{BASE}{SESSIONS}")).await;
    let cx = cx(&url, "on", &auth_server());
    let hold = r#"BEGIN; SELECT 1 FROM "Conversation" WHERE id = 'a' FOR UPDATE"#;
    run(&mut other, hold.to_owned()).await;
    let first = step("a", &json!({ "body": "x", "clientId": "k" }));
    let left = tokio::time::timeout(Duration::from_millis(700), send(&cx, &first)).await;
    assert!(left.is_err());
    // Its claim stands as long as it runs.
    let second = send(&cx, &first).await;
    assert_eq!(second.status(), 409);
    assert_eq!(text_of(second).await, r#"{"error":"send_in_flight"}"#);
    run(&mut other, "COMMIT".to_owned()).await;
    let mut answer = String::new();
    for _ in 0..12 {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let again = send(&cx, &step("a", &json!({ "clientId": "k" }))).await;
        if again.status() == 200 {
            answer = text_of(again).await;
            break;
        }
    }
    assert!(answer.contains(r#""body":"x""#), "{answer}");
    let messages: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "Message""#)
        .fetch_one(&mut owner)
        .await
        .unwrap();
    assert_eq!(messages, 1);
}
