//! `oracle/route.ts`: the answers and rows of TypeScript. The admin check is another unit's and was mocked there; here a stand-in auth server
//! knows each person by the token.

use std::{sync::Arc, time::Duration};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use sqlx::{Connection, PgConnection};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-admin-message-1-route.jsonl");
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const VALID: &str =
    r#"{"recipientId":"00000000-0000-4000-8000-00000000abcd","macroKey":"need_detail"}"#;

#[derive(Deserialize)]
struct Head {
    seed: Vec<String>,
    texts: Vec<String>,
}

/// Recipient, index of the text, listing, conversation, url.
type Row = (
    String,
    usize,
    Option<String>,
    Option<String>,
    Option<String>,
);

#[derive(Deserialize)]
struct Case {
    admin: Option<bool>,
    /// One character for each byte.
    body: String,
    before: Option<String>,
    after: Option<String>,
    /// What Rust answers instead, on purpose (DECISIONS-2 21 and 27).
    differs: Option<String>,
    status: u16,
    error: Option<String>,
    row: Option<Row>,
}

impl Case {
    /// The status and the error of the answer.
    fn expected(&self) -> (u16, Option<&str>) {
        match self.differs.as_deref() {
            None => (self.status, self.error.as_deref()),
            Some("object") => (200, None),
            Some("recipient_unreachable") => (404, self.differs.as_deref()),
            Some(error) => (400, Some(error)),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let bytes = self.body.chars().map(|c| u8::try_from(c).unwrap());
        bytes.collect()
    }
}

fn parse(text: &str) -> (Head, Vec<Case>) {
    let mut lines = text.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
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
            let answer = answer(&String::from_utf8_lossy(&got));
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply(status: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

/// The token is the person: `ended` has no session any more, anything else is the address before `@eno.vn`.
async fn routes_on(database: &str) -> (Router, Db) {
    let auth = server(|head| {
        let token = head
            .lines()
            .find_map(|line| line.strip_prefix("authorization: Bearer "));
        match token.unwrap() {
            "ended" => reply("403 Forbidden", r#"{"error_code":"session_not_found"}"#),
            who => {
                let id = "00000000-0000-4000-8000-000000000001";
                reply(
                    "200 OK",
                    &format!(r#"{{"id":"{id}","email":"{who}@ENO.vn"}}"#),
                )
            }
        }
    })
    .await;
    routes_with(database, Some(&auth))
}

fn routes_with(database: &str, auth: Option<&str>) -> (Router, Db) {
    let mut settings = vec![("ADMIN_EMAILS".to_owned(), "Boss@eno.vn".to_owned())];
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL".into(), auth.into()));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), "k".into()));
    }
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    };
    (routes().with_state(cx), db)
}

/// The header of a session.
fn cookie(token: &str) -> Option<(&'static str, String)> {
    let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
    let session = format!(r#"{{"access_token":"{token}","refresh_token":"r","expires_at":{at}}}"#);
    Some(("cookie", format!("sb-127-auth-token={session}")))
}

fn request(
    method: Method,
    header: Option<(&'static str, String)>,
    body: impl Into<Body>,
) -> Request {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some((name, value)) = header {
        request = request.header(name, value);
    }
    request.body(body.into()).unwrap()
}

struct Got {
    status: u16,
    text: String,
    headers: HeaderMap,
}

async fn send(routes: &Router, request: Request) -> Got {
    let answer = routes.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let headers = answer.headers().clone();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    Got {
        status,
        text: String::from_utf8(body.to_vec()).unwrap(),
        headers,
    }
}

async fn send_case(routes: &Router, case: &Case) -> Got {
    let who = if case.admin == Some(false) {
        "member"
    } else {
        "boss"
    };
    send(routes, request(Method::POST, cookie(who), case.bytes())).await
}

fn check(case: &Case, got: &Got) {
    let (status, error) = case.expected();
    let text = error.map_or_else(
        || r#"{"ok":true}"#.to_owned(),
        |error| format!(r#"{{"error":"{error}"}}"#),
    );
    assert_eq!((got.status, &got.text), (status, &text), "{}", case.body);
    let kind = &got.headers["content-type"];
    assert_eq!(kind, "application/json;charset=utf-8", "{}", case.body);
    for name in ["set-cookie", "cache-control"] {
        assert!(!got.headers.contains_key(name), "{}", case.body);
    }
}

/// Everything decided before the database as TypeScript answers it, and a 500 for what needs a row.
#[tokio::test]
async fn refusals_as_typescript_and_a_500_without_a_database() {
    let (routes, _db) = routes_on(NOWHERE).await;
    let (mut refused, mut failed) = (0, 0);
    let early = [
        "Forbidden",
        "Invalid body",
        "Missing recipient or message",
        "recipient_unreachable",
    ];
    for case in parse(CASES).1 {
        let got = send_case(&routes, &case).await;
        let error = case.expected().1.unwrap_or_default();
        // An id with U+0000 is looked at after the person; of the unreachable, only one with U+0000 needs no database.
        let late = case.body.contains(r"\u0000") && error == "Invalid body"
            || case.differs.is_none() && error == "recipient_unreachable";
        if early.contains(&error) && !late {
            check(&case, &got);
            refused += 1;
        } else {
            let failure = r#"{"error":"internal_error"}"#;
            assert_eq!((got.status, &*got.text), (500, failure), "{}", case.body);
            failed += 1;
        }
    }
    assert!(refused > 50 && failed > 200, "{refused} {failed}");
}

#[tokio::test]
async fn only_the_cookies_of_an_admin_open_it() {
    let (routes, _db) = routes_on(NOWHERE).await;
    let bearer = |token: &str| Some(("authorization", format!("Bearer {token}")));
    // 500: through the gate, and there is no database.
    for (header, status) in [
        (cookie("boss"), 500),
        (cookie("member"), 403),
        (bearer("boss"), 403),
        (None, 403),
    ] {
        let got = send(&routes, request(Method::POST, header, VALID)).await;
        assert_eq!(got.status, status);
        assert!(!got.headers.contains_key("set-cookie"));
    }
    // The session has ended: the browser must forget it, on a refusal too.
    let got = send(&routes, request(Method::POST, cookie("ended"), VALID)).await;
    assert_eq!((got.status, &*got.text), (403, r#"{"error":"Forbidden"}"#));
    let gone = "sb-127-auth-token=; Path=/; Max-Age=0; Secure; SameSite=lax";
    assert_eq!(got.headers["set-cookie"], gone);
    for (method, status) in [
        (Method::OPTIONS, 204),
        (Method::GET, 405),
        (Method::HEAD, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let got = send(&routes, request(method.clone(), None, "")).await;
        assert_eq!((got.status, &*got.text), (status, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(got.headers["allow"], "OPTIONS, POST");
        }
    }
}

#[tokio::test]
async fn without_an_auth_server_nobody_gets_in() {
    let (routes, _db) = routes_with(NOWHERE, None);
    let got = send(&routes, request(Method::POST, cookie("boss"), VALID)).await;
    let failure = r#"{"error":"internal_error"}"#;
    assert_eq!((got.status, &*got.text), (500, failure));
}

#[tokio::test]
async fn a_body_beyond_what_next_keeps_is_an_invalid_body() {
    let (routes, _db) = routes_on(NOWHERE).await;
    // 500: read whole, and there is no database.
    for (pad, status) in [(70_000, 500), (MAX_BODY, 400)] {
        let body = format!("{VALID}{}", " ".repeat(pad));
        let got = send(&routes, request(Method::POST, cookie("boss"), body)).await;
        assert_eq!(got.status, status, "{pad}");
        if status == 400 {
            assert_eq!(got.text, r#"{"error":"Invalid body"}"#);
        }
    }
}

type Stored = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    bool,
    String,
    DbTime,
);

async fn stored(reader: &mut PgConnection) -> Vec<Stored> {
    sqlx::query_as(
        r#"SELECT "recipientId"::text, "body", "listingId", "conversationId", "url", "type", "title", "actorName", "read", "id", "createdAt"
        FROM "Notification""#,
    )
    .fetch_all(reader)
    .await
    .unwrap()
}

/// `ADMIN_MESSAGE_1_DB="$(fleetdb area-admin-message-1)"`: a throwaway database with the site's tables, three of which are emptied.
/// `ADMIN_MESSAGE_1_LOGIN`: the same database with the login of `oracle/grants.toml`, for the route alone.
/// `ADMIN_MESSAGE_1_CASES`: another recording, such as `oracle/full/route.jsonl`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let url = std::env::var("ADMIN_MESSAGE_1_DB").unwrap();
    let login = std::env::var("ADMIN_MESSAGE_1_LOGIN").unwrap_or_else(|_| url.clone());
    for url in [&url, &login] {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
    }
    let full = std::env::var("ADMIN_MESSAGE_1_CASES");
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let (head, cases) = parse(full.as_deref().unwrap_or(CASES));
    let (routes, db) = routes_on(&login).await;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut reader = PgConnection::connect(&url).await.unwrap();
    let mut run = async |sql: &str| {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&mut owner)
            .await
            .unwrap();
    };
    for sql in &head.seed {
        run(sql).await;
    }
    let mut written = 0;
    for case in &cases {
        run(r#"DELETE FROM "Notification""#).await;
        if let Some(sql) = &case.before {
            run(sql).await;
        }
        let start = DbTime::now();
        let got = send_case(&routes, case).await;
        if let Some(sql) = &case.after {
            run(sql).await;
        }
        check(case, &got);
        let rows = stored(&mut reader).await;
        if case.expected().0 != 200 {
            assert!(rows.is_empty(), "{}", case.body);
            continue;
        }
        let [row] = &*rows else {
            panic!("{} rows: {}", rows.len(), case.body)
        };
        written += 1;
        let (recipient, body, listing, conversation, link, kind, title, actor, read, id, at) = row;
        assert_eq!(
            (&**kind, &**title, &**actor, *read),
            ("system", "Message from eno.vn", "eno.vn moderation", false)
        );
        assert!(id.len() == 25 && id.starts_with('c'), "{id}");
        assert!((start..=DbTime::now()).contains(at), "{at}");
        let text = head.texts.iter().position(|text| text == body).unwrap();
        let row = (
            recipient.clone(),
            text,
            listing.clone(),
            conversation.clone(),
            link.clone(),
        );
        if case.differs.is_some() {
            // An object with a `toString` of its own: TypeScript fails, here it is a text as any other object is.
            let object = "[object Object]";
            assert_eq!(row.2.as_deref(), Some(object));
            assert_eq!(row.4, Some(format!("/reports/{object}")));
        } else {
            assert_eq!(Some(&row), case.row.as_ref(), "{}", case.body);
        }
    }
    println!("{} cases, {written} rows", cases.len());
    assert!(cases.len() >= 366 && written > 100);

    // Twice sent is sent twice.
    run(r#"DELETE FROM "Notification""#).await;
    for _ in 0..2 {
        let got = send(&routes, request(Method::POST, cookie("boss"), VALID)).await;
        assert_eq!(got.status, 200);
    }
    assert_eq!(stored(&mut reader).await.len(), 2);

    // The admin leaves while the database is held up: the notice is written all the same.
    run(r#"DELETE FROM "Notification"; BEGIN; LOCK TABLE "Profile" IN ACCESS EXCLUSIVE MODE"#)
        .await;
    let sending = routes
        .clone()
        .oneshot(request(Method::POST, cookie("boss"), VALID));
    let left = tokio::time::timeout(Duration::from_millis(700), sending).await;
    assert!(left.is_err());
    run("COMMIT").await;
    assert!(db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(stored(&mut reader).await.len(), 1);
}
