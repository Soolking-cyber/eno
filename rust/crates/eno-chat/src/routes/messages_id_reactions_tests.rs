//! Answers and rows recorded from TypeScript by `oracle/reactions.ts`. There the caller was mocked; here a token names the same person and
//! a stand-in auth server accepts it. The first half also serves the tests of `messages_translate.rs`.

use std::{
    io::{Read, Write},
    net::TcpListener,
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
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

pub(crate) const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
pub(crate) const P: &str = "00000000-0000-4000-8000-000000000001";
pub(crate) const Q: &str = "00000000-0000-4000-8000-000000000002";
const A: &str = "00000000-0000-4000-8000-000000000006";
pub(crate) const BASE: &str = include_str!("../../tests/fixtures/messages-base.sql");
const ME: &str = "/api/messages/m1/reactions";
const HEART: &str = r#"{"emoji":"❤️"}"#;

/// A server on this machine that says of every token whom it names.
pub(crate) fn auth_server() -> String {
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
            let got = String::from_utf8(got).unwrap();
            let token = got.split("earer ").nth(1).unwrap();
            let claims = base64::decode_lenient(token.split('.').nth(1).unwrap());
            let claims: Value = serde_json::from_slice(&claims).unwrap();
            let body = json!({ "id": claims["sub"], "email": claims["email"] }).to_string();
            let size = body.len();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            )
            .unwrap();
        }
    });
    base
}

pub(crate) fn cx(database: &str, auth: &str, more: &[(&str, &str)]) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.iter().chain(more);
    let settings = settings.map(|&(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// Everybody's session has their own id, as in [`token`].
pub(crate) const SESSIONS: &str = r#";CREATE SCHEMA IF NOT EXISTS auth; CREATE TABLE IF NOT EXISTS auth.sessions (id uuid PRIMARY KEY, user_id uuid NOT NULL);
    INSERT INTO auth.sessions (id, user_id) SELECT p, p FROM (SELECT ('00000000-0000-4000-8000-' || lpad(n::text, 12, '0'))::uuid AS p FROM generate_series(1, 30) n UNION SELECT unnest('{abcdef00-0000-4000-8000-000000000001,26101f3e-bb4a-45bc-8bf1-d2f0720e41cc}'::uuid[])) people ON CONFLICT DO NOTHING;"#;

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let email = if sub == A {
        "Admin@example.test"
    } else {
        "somebody@example.test"
    };
    let head = part(json!({ "alg": "HS256" }));
    let claims =
        part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub, "email": email }));
    format!("{head}.{claims}.c2ln")
}

/// With the token of the app, or with the cookie of a browser.
pub(crate) fn signed_in(who: &str, cookie: bool) -> (&'static str, String) {
    if !cookie {
        return ("authorization", format!("Bearer {}", token(who)));
    }
    let session = json!({
        "access_token": token(who), "refresh_token": "r", "expires_at": 4_102_444_800_u64,
        "token_type": "bearer", "user": { "id": who }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    ("cookie", format!("sb-127-auth-token=base64-{session}"))
}

pub(crate) async fn send(
    routes: Router<Cx>,
    cx: &Cx,
    method: Method,
    path: &str,
    who: Option<(&'static str, String)>,
    body: impl Into<Body>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some((name, value)) = who {
        request = request.header(name, value);
    }
    let request = request.body(body.into()).unwrap();
    let service = any_service(routes.with_state(cx.clone()));
    let (head, body) = Handler::call(service, request, ()).await.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

/// `MESSAGES_DB` is `W/bin/fleetdb area-messages-1`; it is emptied. The tests that use it run one after another. The routes get the login
/// of `oracle/grants.toml` if `MESSAGES_LOGIN` names it (`oracle/role.sh`), and else the owner.
pub(crate) async fn database() -> (String, PgConnection) {
    let url = std::env::var("MESSAGES_DB").unwrap();
    let login = std::env::var("MESSAGES_LOGIN").unwrap_or_else(|_| url.clone());
    for url in [&url, &login] {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
    }
    let mut owner = PgConnection::connect(&url).await.unwrap();
    // Until this connection ends.
    run(&mut owner, "SELECT pg_advisory_lock(7)").await;
    (login, owner)
}

pub(crate) async fn run(owner: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(owner).await.unwrap();
}

pub(crate) async fn state(owner: &mut PgConnection, sql: &str) -> String {
    let state = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()));
    state.fetch_one(owner).await.unwrap()
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, &auth_server(), &[]);
    for method in [Method::GET, Method::PUT, Method::PATCH, Method::DELETE] {
        let (status, _, body) = send(routes(), &cx, method, ME, None, "").await;
        assert_eq!((status, &*body), (405, ""));
    }
    let (status, head, _) = send(routes(), &cx, Method::OPTIONS, ME, None, "").await;
    assert_eq!(status, 204);
    assert_eq!(head[header::ALLOW], "OPTIONS, POST");
    for (who, expected) in [
        (None, (401, r#"{"error":"auth_required"}"#)),
        // The person's row cannot be read.
        (
            Some(signed_in(P, false)),
            (500, r#"{"error":"internal_error"}"#),
        ),
    ] {
        let (status, _, body) = send(routes(), &cx, Method::POST, ME, who, HEART).await;
        assert_eq!((status, &*body), expected);
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: String,
    #[serde(default)]
    gates: String,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    /// Where this service answers otherwise on purpose (decisions 21 and 27).
    #[serde(default)]
    own: Vec<(u16, String)>,
    answers: Vec<Recorded>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// Not there: P, who buys. `null`: nobody.
    #[serde(default = "buyer")]
    who: Option<String>,
    id: Option<String>,
    body: String,
    /// This many before the body.
    #[serde(default)]
    spaces: usize,
    /// Sent at the same time.
    both: Option<(String, String)>,
}

#[derive(Deserialize)]
struct Recorded {
    got: Vec<(u16, String)>,
    state: String,
}

#[expect(clippy::unnecessary_wraps)]
pub(crate) fn buyer() -> Option<String> {
    Some(P.to_owned())
}

async fn tap(cx: &Cx, step: &Step, who: Option<&str>, body: &str) -> (u16, String) {
    let id = step.id.as_deref().unwrap_or("m1");
    let id: String = id.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let path = format!("/api/messages/{id}/reactions");
    let who = who.map(|who| signed_in(who, false));
    let body = " ".repeat(step.spaces) + body;
    let (status, head, body) = send(routes(), cx, Method::POST, &path, who, body).await;
    assert!(
        head[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("application/json")
    );
    let retry = head.get(header::RETRY_AFTER).map(|n| n.to_str().unwrap());
    if status != 429 {
        assert_eq!(retry, None);
        return (status, body);
    }
    let said: Value = serde_json::from_str(&body).unwrap();
    let seconds = said["retryAfterSeconds"].as_i64().unwrap();
    assert!((1..=3600).contains(&seconds));
    assert_eq!(retry, Some(&*seconds.to_string()));
    (429, body.replace(&seconds.to_string(), "N"))
}

const STATE: &str = include_str!("../../tests/fixtures/messages-reactions-state.sql");

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let (url, mut owner) = database().await;
    let auth = auth_server();
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in include_str!("../../tests/fixtures/messages-reactions.jsonl").lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let cx = cx(
            &url,
            &auth,
            &[("NEXT_PUBLIC_APP_REVIEW_GATES", &case.gates)],
        );
        run(&mut owner, &format!("{BASE}{}{SESSIONS}", case.sql)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (i, (step, recorded)) in case.steps.iter().zip(&case.answers).enumerate() {
            if let Some([away, _]) = &case.away {
                run(&mut owner, away).await;
            }
            let who = step.who.as_deref();
            let got = if let Some((other, body)) = &step.both {
                let (one, two) = tokio::join!(
                    tap(&cx, step, who, &step.body),
                    tap(&cx, step, Some(other), body)
                );
                [one, two]
                    .map(|(status, _)| (status, String::new()))
                    .to_vec()
            } else {
                vec![tap(&cx, step, who, &step.body).await]
            };
            if let Some([_, back]) = &case.away {
                run(&mut owner, back).await;
            }
            let own = case.own.get(i).cloned().map(|own| vec![own]);
            let differs = own.is_some();
            let expected = own.unwrap_or_else(|| recorded.got.clone());
            let what = format!("{}: {step:?}", case.name);
            if got != expected {
                wrong.push(format!("{what}: {got:?}, not {expected:?}"));
            }
            let state = state(&mut owner, STATE).await;
            if differs {
                assert!(!state.contains("|new|"), "{what}");
            } else if state != recorded.state {
                wrong.push(format!("{what}:\n{state}\nnot\n{}", recorded.state));
            }
            steps += 1;
        }
    }
    println!("{steps} answers");
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(steps > 130);
}

/// The two races of the route, each held open by a second connection.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_message_taken_back_meanwhile_and_the_same_tap_from_elsewhere() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server(), &[]);
    let message = r#"INSERT INTO "Message"(id,"conversationId","senderProfileId",body) VALUES ('m1','k1','00000000-0000-4000-8000-000000000002','x');"#;
    let same = format!(
        r#"INSERT INTO "MessageReaction"(id,"messageId","profileId",emoji) VALUES ('r1','m1','{P}','❤️')"#
    );
    for (meanwhile, expected, rows) in [
        (
            r#"UPDATE "Message" SET "deletedAt" = now() WHERE id = 'm1'"#,
            (403, r#"{"error":"forbidden"}"#),
            0,
        ),
        (
            &*same,
            (
                200,
                r#"{"reactions":[{"emoji":"❤️","count":1,"mine":true}]}"#,
            ),
            1,
        ),
    ] {
        run(&mut owner, &format!("{BASE}{message}{SESSIONS}")).await;
        run(&mut owner, &format!("BEGIN; {meanwhile}")).await;
        let tap = send(
            routes(),
            &cx,
            Method::POST,
            ME,
            Some(signed_in(P, false)),
            HEART,
        );
        let commit = async {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let waiting = r#"SELECT count(*)::text FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND wait_event <> 'advisory'"#;
            assert_eq!(state(&mut owner, waiting).await, "1", "nobody waits");
            run(&mut owner, "COMMIT").await;
        };
        let ((status, _, body), ()) = tokio::join!(tap, commit);
        assert_eq!((status, &*body), expected);
        let left = state(
            &mut owner,
            r#"SELECT count(*)::text FROM "MessageReaction""#,
        )
        .await;
        assert_eq!(left, rows.to_string());
    }
}
