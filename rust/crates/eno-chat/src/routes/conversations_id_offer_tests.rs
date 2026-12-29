//! Answers and rows recorded from TypeScript by `oracle/route.ts`. There the caller was mocked; here a token names the same person and a
//! stand-in auth server accepts it.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const OFFER: &str = "/api/conversations/k1/offer";
const Q: &str = "00000000-0000-4000-8000-000000000002";
const X: &str = "00000000-0000-4000-8000-000000000005";
const YES: &str = r#"{"messageId":"m-1","action":"accept"}"#;

/// A server on this machine that knows everybody.
fn auth_server() -> String {
    let body = json!({ "id": Q, "email": "q@example.test" }).to_string();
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

fn cx(database: &str, auth: &str, gates: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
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

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub }));
    format!("{head}.{claims}.c2ln")
}

async fn send(
    cx: &Cx,
    method: Method,
    path: &str,
    who: Option<&str>,
    acting: &[String],
    body: impl Into<Body>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(who) = who {
        request = request.header("authorization", format!("Bearer {}", token(who)));
    }
    for id in acting {
        request = request.header("x-eno-acting-account", id.trim());
    }
    let request = request.body(body.into()).unwrap();
    let service = any_service(routes().with_state(cx.clone()));
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, &auth_server(), "");
    for method in [Method::GET, Method::PUT, Method::PATCH, Method::DELETE] {
        let (status, _, body) = send(&cx, method, OFFER, Some(Q), &[], "").await;
        assert_eq!((status, &*body), (405, ""));
    }
    let (status, head, _) = send(&cx, Method::OPTIONS, OFFER, None, &[], "").await;
    assert_eq!(
        (status, &head[header::ALLOW]),
        (204, &"OPTIONS, POST".parse().unwrap())
    );
    let other = [X.to_owned()];
    for (who, acting, expected) in [
        (None, &other[..], (401, r#"{"error":"auth_required"}"#)),
        // The limiter lets a person pass when it fails.
        (Some(Q), &other[..], (409, r#"{"error":"account_changed"}"#)),
        (Some(Q), &[], (500, r#"{"error":"internal_error"}"#)),
        (Some("nobody"), &[], (500, r#"{"error":"internal_error"}"#)),
    ] {
        let (status, _, body) = send(&cx, Method::POST, OFFER, who, acting, "{").await;
        assert_eq!((status, &*body), expected, "{who:?}");
    }
    let agent = AgentActor {
        profile_id: Q.parse().unwrap(),
        key_id: "key".to_owned(),
    };
    let refused = by_agent(&cx, agent, "k1", &Value::Null).await.unwrap_err();
    assert_eq!(ApiError::from(refused), ApiError::rate_limited(60));
}

#[derive(Deserialize)]
struct Case {
    name: String,
    /// What differs from the ordinary thread of the base.
    #[serde(default)]
    sql: String,
    #[serde(default)]
    gates: String,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    /// Where this service answers otherwise on purpose (decisions 21 and 27).
    #[serde(default)]
    own: Vec<Option<(u16, String)>>,
    answers: Vec<Recorded>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// Not there: Q, who sells. `null`: nobody.
    #[serde(default = "seller")]
    who: Option<String>,
    #[serde(default)]
    agent: bool,
    id: Option<String>,
    #[serde(default)]
    acting: Vec<String>,
    body: String,
    both: Option<String>,
}

#[derive(Deserialize)]
struct Recorded {
    got: Vec<(u16, String)>,
    state: String,
}

fn seller() -> Option<String> {
    Some(Q.to_owned())
}

/// The seconds are the clock's, but where the limiter failed.
fn timeless(status: u16, retry: Option<&str>, body: String, broken: bool) -> (u16, String) {
    if status != 429 {
        assert_eq!(retry, None);
        return (status, body);
    }
    let said: Value = serde_json::from_str(&body).unwrap();
    let seconds = said["retryAfterSeconds"].as_i64().unwrap();
    assert!((1..=60).contains(&seconds));
    assert_eq!(retry, Some(&*seconds.to_string()));
    let shown = if broken {
        seconds.to_string()
    } else {
        "N".to_owned()
    };
    (429, body.replace(&seconds.to_string(), &shown))
}

async fn ask(cx: &Cx, step: &Step, body: &str, broken: bool) -> (u16, String) {
    let id = step.id.as_deref().unwrap_or("k1");
    if step.agent {
        let agent = AgentActor {
            profile_id: step.who.as_deref().unwrap().parse().unwrap(),
            key_id: "key".to_owned(),
        };
        let body = serde_json::from_str(body).unwrap();
        let answer = match by_agent(cx, agent, id, &body).await {
            Ok(()) => return (200, r#"{"ok":true}"#.to_owned()),
            Err(refusal) => ApiError::from(refusal).into_response(),
        };
        let (head, body) = answer.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        let retry = head
            .headers
            .get(header::RETRY_AFTER)
            .map(|n| n.to_str().unwrap());
        let body = String::from_utf8(body.to_vec()).unwrap();
        return timeless(head.status.as_u16(), retry, body, broken);
    }
    let id: String = id.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let path = format!("/api/conversations/{id}/offer");
    let who = step.who.as_deref();
    let (status, head, body) =
        send(cx, Method::POST, &path, who, &step.acting, body.to_owned()).await;
    let kind = head[header::CONTENT_TYPE].to_str().unwrap();
    assert!(kind.starts_with("application/json"));
    let retry = head.get(header::RETRY_AFTER).map(|n| n.to_str().unwrap());
    timeless(status, retry, body, broken)
}

const BASE: &str = include_str!("../../tests/fixtures/conversations-id-offer.sql");
const STATE: &str = include_str!("../../tests/fixtures/conversations-id-offer-state.sql");
const CASES: &str = concat!(
    include_str!("../../tests/fixtures/conversations-id-offer-1.jsonl"),
    include_str!("../../tests/fixtures/conversations-id-offer-2.jsonl"),
);

/// `CONVERSATIONS_ID_OFFER_DB` is `W/bin/fleetdb shared-app_api_conversations_id_offer-1`; it is emptied.
async fn database() -> (String, PgConnection) {
    let url = std::env::var("CONVERSATIONS_ID_OFFER_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let owner = PgConnection::connect(&url).await.unwrap();
    (url, owner)
}

async fn run(owner: &mut PgConnection, sql: String) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(owner).await.unwrap();
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let (url, mut owner) = database().await;
    let auth = auth_server();
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in CASES.lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let cx = cx(&url, &auth, &case.gates);
        run(&mut owner, format!("{BASE}{}", case.sql)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (i, (step, recorded)) in case.steps.iter().zip(&case.answers).enumerate() {
            let what = format!("{}: {step:?}", case.name);
            let broken = case.away.is_some();
            if let Some([away, _]) = &case.away {
                run(&mut owner, away.clone()).await;
            }
            let got = if let Some(both) = &step.both {
                let (one, two) = tokio::join!(
                    ask(&cx, step, &step.body, broken),
                    ask(&cx, step, both, broken)
                );
                let mut got = vec![one, two];
                got.sort();
                got
            } else {
                vec![ask(&cx, step, &step.body, broken).await]
            };
            if let Some([_, back]) = &case.away {
                run(&mut owner, back.clone()).await;
            }
            let own = case.own.get(i).cloned().flatten();
            // There the offer was answered, here it is still open.
            let still_open = own.is_some() && recorded.got[0].0 == 200;
            let expected = own.map_or_else(|| recorded.got.clone(), |own| vec![own]);
            if got != expected {
                wrong.push(format!("{what}: {got:?}, not {expected:?}"));
            }
            let state: String = sqlx::query_scalar(AssertSqlSafe(STATE))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            let same = if still_open {
                state.starts_with("m-1|offer|pending|")
            } else if step.both.is_some() {
                // Which of two at once wins is chance: only how many rows of each kind there are.
                let count = |text: &str| {
                    let has = |word: &str| text.matches(word).count();
                    [
                        has("|accepted|"),
                        has("|declined|"),
                        has("new|text|"),
                        has("bell|"),
                    ]
                };
                count(&state) == count(&recorded.state)
            } else {
                state == recorded.state
            };
            if !same {
                wrong.push(format!("{what}:\n{state}\nnot\n{}", recorded.state));
            }
            steps += 1;
        }
    }
    println!("{steps} answers");
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(steps > 150);
}

/// The largest body, and one byte more.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_long_body() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server(), "");
    run(&mut owner, BASE.to_owned()).await;
    let body = |spaces: usize| format!("{}{YES}", " ".repeat(spaces));
    for (spaces, expected) in [
        (JSON_BODY_CAP - YES.len(), (403, r#"{"error":"forbidden"}"#)),
        (JSON_BODY_CAP, (413, r#"{"error":"payload_too_large"}"#)),
    ] {
        let (status, _, answer) = send(&cx, Method::POST, OFFER, Some(X), &[], body(spaces)).await;
        assert_eq!((status, &*answer), expected);
    }
}
