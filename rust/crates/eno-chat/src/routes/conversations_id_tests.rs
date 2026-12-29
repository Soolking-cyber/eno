//! Answers and rows recorded from TypeScript by `oracle/route.ts`. There the caller was mocked; here a token names the same person and a
//! stand-in auth server accepts it, and an admin comes with the cookie of a session.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::Ordering,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::header,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::messages_id_reactions::tests::SESSIONS;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const THREAD: &str = "/api/conversations/k1";
const P: &str = "00000000-0000-4000-8000-000000000001";
const Q: &str = "00000000-0000-4000-8000-000000000002";
const NOBODY: &str = "somebody@example.test";
const ADMIN: &str = "Admin@example.test";
const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;

/// What the route answers with where Next is asked.
const NEXT: u16 = 299;

fn to_next() -> Response {
    let mut answer = Response::default();
    *answer.status_mut() = StatusCode::from_u16(NEXT).unwrap();
    answer
}

/// A server on this machine that gives every request the same answer.
fn auth_server() -> String {
    let body = json!({ "id": P, "email": "Admin@example.test" }).to_string();
    let size = body.len();
    let answer =
        format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}");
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
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// The settings of the recording; `other` ones win.
fn settings(auth: &str, other: BTreeMap<String, String>) -> Arc<Config> {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety,ios-hide-visa"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("ITINERARY_THREADS_ENABLED", "true"),
        ("TRIP_DESK_OWNER_EMAIL", "trip@example.test"),
        ("VISA_SHOP_OWNER_EMAIL", "visa@example.test"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let mut settings = BTreeMap::from(settings);
    settings.extend(other);
    Arc::new(Config::new(settings))
}

fn cx(database: &str, auth: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: settings(auth, BTreeMap::new()),
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str, email: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({
        "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub, "email": email
    }));
    format!("{head}.{claims}.c2ln")
}

fn cookie(sub: &str, email: &str) -> String {
    let session = json!({
        "access_token": token(sub, email), "refresh_token": "r", "expires_at": 4_102_444_800_u64,
        "token_type": "bearer", "user": { "id": sub }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    format!("sb-127-auth-token=base64-{session}")
}

async fn send(
    threads: &Arc<Threads>,
    cx: &Cx,
    method: Method,
    path: &str,
    headers: Vec<(&str, Vec<u8>)>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let request = request.body(Body::empty()).unwrap();
    let service = any_service(mount(threads.clone(), to_next).with_state(cx.clone()));
    let answer = Handler::call(service, request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 22).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, &auth_server());
    let threads = Arc::default();
    for method in [Method::POST, Method::PUT, Method::PATCH] {
        let (status, _, body) = send(&threads, &cx, method, THREAD, vec![]).await;
        assert_eq!((status, &*body), (405, ""));
    }
    let (status, head, _) = send(&threads, &cx, Method::OPTIONS, THREAD, vec![]).await;
    assert_eq!(status, 204);
    assert_eq!(head[header::ALLOW], "DELETE, GET, HEAD, OPTIONS");
    let own = || {
        (
            "authorization",
            format!("Bearer {}", token(P, NOBODY)).into_bytes(),
        )
    };
    let acting = |id: &str| ("x-eno-acting-account", id.as_bytes().to_vec());
    let failed = (500, r#"{"error":"internal_error"}"#);
    let changed = (409, r#"{"error":"account_changed"}"#);
    let unknown = (404, r#"{"error":"not_found"}"#);
    // TypeScript asks the database and fails.
    let nul = "/api/conversations/k%001";
    for (method, path, headers, expected) in [
        (Method::GET, THREAD, vec![], (401, SIGNED_OUT)),
        (Method::DELETE, THREAD, vec![acting(Q)], (401, SIGNED_OUT)),
        (Method::GET, THREAD, vec![own(), acting(Q)], failed),
        (Method::DELETE, THREAD, vec![own(), acting(Q)], changed),
        (Method::DELETE, THREAD, vec![own(), acting(P)], failed),
        (Method::DELETE, THREAD, vec![own()], failed),
        (Method::GET, nul, vec![], (401, SIGNED_OUT)),
        (Method::GET, nul, vec![own()], unknown),
        (Method::DELETE, nul, vec![own(), acting(Q)], changed),
        (Method::DELETE, nul, vec![own()], unknown),
    ] {
        let (status, _, body) = send(&threads, &cx, method.clone(), path, headers).await;
        assert_eq!((status, &*body), expected, "{method} {path}");
    }
}

#[test]
fn a_peek_is_never_an_open() {
    for (peek, opened, clears) in [
        (false, false, false),
        (false, true, true),
        (true, false, false),
        (true, true, false),
    ] {
        assert_eq!(ReadFlags::new(peek, opened).opened, clears);
    }
}

#[test]
fn the_desks_without_a_listing() {
    for (id, desk) in [
        ("eno-rental-desk", Some(Desk::Rental)),
        ("eno-rental-desk-forum", Some(Desk::Rental)),
        ("eno-jobs-desk", Some(Desk::Jobs)),
        ("eno-support-desk", None),
        ("", None),
    ] {
        assert_eq!(desk_of(id), desk, "{id}");
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: String,
    steps: Vec<Step>,
    /// A table that is not there.
    away: Option<String>,
    /// The year a shop began depends on the day of the test.
    #[serde(default)]
    young: bool,
    /// Settings other than the usual ones.
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// Status, body, pushes of the badge, rows after it.
    answers: Vec<(u16, String, usize, String)>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// Not there: P. `null`: nobody.
    #[serde(default = "buyer")]
    who: Option<String>,
    #[serde(default)]
    qs: String,
    method: Option<String>,
    ua: Option<String>,
    acting: Option<String>,
    #[serde(default)]
    admin: bool,
    id: Option<String>,
}

fn buyer() -> Option<String> {
    Some(P.to_owned())
}

/// The tests with a database share one.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const BASE: &str = include_str!("../../tests/fixtures/conversations-id-base.sql");
macro_rules! fixture {
    ($($name:literal)*) => {
        concat!($(include_str!(concat!("../../tests/fixtures/conversations-id-", $name))),*)
    };
}
const READY: &str =
    fixture!("1.jsonl" "2.jsonl" "3.jsonl" "4.jsonl" "5.jsonl" "6.jsonl" "7.jsonl" "8.jsonl");
const MORE: &str = fixture!("more-1.jsonl" "more-2.jsonl");
/// Long pieces of the cases: `‹3›` stands for the fourth.
const WORDS: &str = fixture!("words.json");
const STATE: &str = r#"SELECT concat_ws(' ', (SELECT concat_ws(' ', "buyerUnread", "sellerUnread", "buyerDeletedAt" IS NOT NULL,
    "sellerDeletedAt" IS NOT NULL) FROM "Conversation" WHERE id = 'k1'),
    (SELECT string_agg(id, ',' ORDER BY id COLLATE "C") FROM "Notification" WHERE read))"#;

/// Whether the thread is one that Next answers for one of its two, and one that it answers for staff.
const FOR_NEXT: &str = r#"SELECT c."visaApplicationId" IS NOT NULL OR c."sellerId" = 'eno-jobs-desk' OR coalesce(l."listingType" = 'teacher', false),
    c."sellerId" = 'eno-support-desk' FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = $1"#;

/// `@@-1000@@` is one second before `start`.
fn moments(text: &str, start: i64, end: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split("@@").enumerate() {
        match part.parse::<i64>() {
            Ok(ms) if i % 2 == 1 => {
                let at = DbTime::from_millis(start + ms).unwrap().to_string();
                out += at.trim_end_matches('Z');
                out += end;
            }
            _ => out += part,
        }
    }
    out
}

fn whole(text: &str, words: &[String]) -> String {
    let words = words.iter().enumerate();
    words.fold(text.to_owned(), |text, (i, word)| {
        text.replace(&format!("‹{i}›"), word)
    })
}

/// The value of a key whose value holds no quote or comma, taken out.
fn without(text: &str, key: &str, until: char) -> (String, String) {
    let Some(from) = text.find(key).map(|at| at + key.len()) else {
        return (text.to_owned(), String::new());
    };
    let to = from + text[from..].find(until).unwrap();
    (
        format!("{}{}", &text[..from], &text[to..]),
        text[from..to].to_owned(),
    )
}

/// `CONVERSATIONS_ID_DB` is `W/bin/fleetdb shared-app_api_conversations_id_-1`; it is emptied.
async fn compare(text: &str) -> usize {
    let url = std::env::var("CONVERSATIONS_ID_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let _alone = ONE_AT_A_TIME.lock().await;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let run = async |owner: &mut PgConnection, sql: String| {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql));
        sql.execute(owner).await.unwrap();
    };
    let auth = auth_server();
    let usual = cx(&url, &auth);
    let words: Vec<String> = serde_json::from_str(WORDS).unwrap();
    let (mut steps, mut handed_on, mut wrong) = (0, 0, Vec::new());
    for line in text.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let cx = Cx {
            config: settings(&auth, case.env.clone()),
            ..usual.clone()
        };
        let start = DbTime::now().millis();
        run(
            &mut owner,
            format!(
                "{BASE};{}{SESSIONS}",
                moments(&whole(&case.sql, &words), start, "")
            ),
        )
        .await;
        if let Some(table) = &case.away {
            let sql = format!(r#"ALTER TABLE "{table}" RENAME TO away"#);
            run(&mut owner, sql).await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        for (step, (status, body, badges, state)) in case.steps.iter().zip(&case.answers) {
            // New each time: the emoji are kept for an hour.
            let threads = Arc::<Threads>::default();
            let mut headers = Vec::new();
            if let Some(who) = &step.who {
                headers.push(if step.admin {
                    ("cookie", cookie(who, ADMIN).into_bytes())
                } else {
                    (
                        "authorization",
                        format!("Bearer {}", token(who, NOBODY)).into_bytes(),
                    )
                });
            }
            if let Some(acting) = &step.acting {
                headers.push(("x-eno-acting-account", acting.clone().into_bytes()));
            }
            if let Some(ua) = &step.ua {
                headers.push(("user-agent", ua.clone().into_bytes()));
            }
            let method = step.method.as_deref().unwrap_or("GET").parse().unwrap();
            let id = step.id.as_deref().unwrap_or("k1");
            let path = format!("/api/conversations/{id}?{}", step.qs);
            let before = DbTime::now().to_string();
            let untouched: String = if case.away.as_deref() == Some("Notification") {
                String::new()
            } else {
                sqlx::query_scalar(STATE)
                    .fetch_one(&mut owner)
                    .await
                    .unwrap()
            };
            let (got, head, answer) = send(&threads, &cx, method, &path, headers).await;
            if got == NEXT {
                let (theirs, desk): (bool, bool) = sqlx::query_as(FOR_NEXT)
                    .bind(id)
                    .fetch_one(&mut owner)
                    .await
                    .unwrap();
                assert!(theirs || (desk && step.admin), "{}: {step:?}", case.name);
                if case.away.as_deref() != Some("Notification") {
                    let left: String = sqlx::query_scalar(STATE)
                        .fetch_one(&mut owner)
                        .await
                        .unwrap();
                    assert_eq!(left, untouched);
                }
                handed_on += 1;
                // The next step was recorded after what TypeScript did here.
                break;
            }
            let (answer, seen) = without(&answer, r#""seenAsOf":""#, '"');
            if !seen.is_empty() {
                assert!(before <= seen && seen <= DbTime::now().to_string());
            }
            // Decision 24: half an emoji is U+FFFD here.
            let body = whole(body, &words).replace(r"\ud83d", "\u{fffd}");
            let (expected, _) = without(&moments(&body, start, "Z"), r#""seenAsOf":""#, '"');
            let year = r#""memberSinceYear":"#;
            let (answer, expected) = if case.young {
                (
                    without(&answer, year, ',').0,
                    without(&expected, year, ',').0,
                )
            } else {
                (answer, expected)
            };
            let what = format!("{} {:?}: {step:?}", case.name, case.env);
            // A HEAD has no body here; axum's router takes it away as Next's server does.
            let head_only = step.method.as_deref() == Some("HEAD");
            let expected = if head_only { "" } else { &*expected };
            let pushes = threads.badges.load(Ordering::Relaxed);
            if (got, &*answer, pushes) != (*status, expected, *badges) {
                wrong.push(format!(
                    "{what}\n  {got} {pushes} {answer}\n  {status} {badges} {expected}"
                ));
            }
            if got == 200 {
                assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE, "{what}");
            }
            if case.away.as_deref() != Some("Notification") {
                let left: String = sqlx::query_scalar(STATE)
                    .fetch_one(&mut owner)
                    .await
                    .unwrap();
                if &left != state {
                    wrong.push(format!("{what}\n  {left}\n  {state}"));
                }
            }
            steps += 1;
        }
        if let Some(table) = &case.away {
            let sql = format!(r#"ALTER TABLE away RENAME TO "{table}""#);
            run(&mut owner, sql).await;
        }
    }
    println!("{steps} answers, {handed_on} for Next");
    let first = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        first.join("\n")
    );
    steps
}

/// `CONVERSATIONS_ID_FULL` may name the unpacked `oracle/full`.
fn recorded(kept: &str) -> String {
    let full = std::env::var("CONVERSATIONS_ID_FULL").ok();
    full.map_or_else(
        || kept.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    )
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let cases = recorded(&[READY, MORE].concat());
    assert!(compare(&cases).await > 390);
}

/// The allowed shops, the visa threads, the review gates and the trips switched the other way, and a writer who is a firm.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn other_settings_as_typescript() {
    assert!(compare(fixture!("settings.jsonl")).await > 15);
}

/// ⛔ A token whose session has ended reads nothing and marks nothing.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_ended_session_reads_nothing() {
    let url = std::env::var("CONVERSATIONS_ID_DB").unwrap();
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"));
    let _alone = ONE_AT_A_TIME.lock().await;
    let cx = cx(&url, &auth_server());
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let sql = format!(
        r#"{BASE}; INSERT INTO "Profile"(id, "unsubscribeToken", "updatedAt") VALUES ('{P}', 'p', now()), ('{Q}', 'q', now());
        INSERT INTO "Conversation"(id, "buyerProfileId", "sellerId", "buyerUnread") VALUES ('k1', '{P}', 'eno-support-desk', 2);
        INSERT INTO "Notification"(id, "recipientId", type, title, "conversationId") VALUES ('n', '{P}', 'message', 'T', 'k1'){SESSIONS}"#
    );
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(&mut owner)
        .await
        .unwrap();
    let threads = Threads::default();
    let read = async |me: &str, session: Option<&str>, peek| {
        let reader = Reader {
            me: me.parse().unwrap(),
            session: session.map(|id| id.parse().unwrap()),
            staff: false,
        };
        let flags = ReadFlags::new(peek, true);
        threads.read(&cx, &reader, "k1", flags, None).await
    };
    for session in [None, Some(Q)] {
        let refused = read(P, session, false).await;
        assert!(matches!(refused, Err(Refusal::SignedOut)));
    }
    let other = read(Q, Some(Q), false).await;
    assert!(matches!(other, Err(Refusal::Forbidden)));
    let peeked = read(P, Some(P), true).await.unwrap();
    assert!(!peeked.open_cleared && peeked.notifications_cleared == 0);
    let mut state = async || -> String {
        let state = sqlx::query_scalar(STATE).fetch_one(&mut owner);
        state.await.unwrap()
    };
    assert_eq!(state().await, "2 0 f f");
    assert_eq!(threads.badges.load(Ordering::Relaxed), 0);
    let opened = read(P, Some(P), false).await.unwrap();
    assert!(opened.open_cleared && opened.notifications_cleared == 1);
    assert_eq!(state().await, "0 0 f f n");
}
