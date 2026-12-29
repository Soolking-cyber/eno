//! Answers and rows of both routes, recorded from TypeScript by `oracle/route.ts`. There the caller was mocked (its unit is
//! `shared:lib#3`); here the token carries the id, and a stand-in auth server accepts it. `AREA_SAVED_SEARCHES_1_FULL` names the unpacked
//! `oracle/full/route.jsonl.gz`.

use std::{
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
use js_compat::{base64, url::encode_component};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use uuid::Uuid;

use super::{super::saved_searches_id, *};

const CASES: [&str; 4] = [
    include_str!("../../tests/fixtures/area-saved-searches-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-saved-searches-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-saved-searches-1-3.jsonl"),
    include_str!("../../tests/fixtures/area-saved-searches-1-4.jsonl"),
];
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const Q: &str = "00000000-0000-4000-8000-00000000abce";
/// Where a request goes that Next answers.
fn handed_on() -> Response {
    StatusCode::MISDIRECTED_REQUEST.into_response()
}

const EMPTY: &str = r#"SET session_replication_role = replica; TRUNCATE "Profile", "SavedSearch" CASCADE;
    SET session_replication_role = origin; DROP TRIGGER IF EXISTS dup ON "SavedSearch";
    INSERT INTO auth.users (id) VALUES ('00000000-0000-4000-8000-00000000abcd'), ('00000000-0000-4000-8000-00000000abce') ON CONFLICT DO NOTHING;
    INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM auth.users WHERE id::text LIKE '00000000-0000-4000-8000-00000000abc_' ON CONFLICT DO NOTHING"#;

/// A server on this machine that gives every request the same answer.
fn server(status: &str, body: &str) -> String {
    let size = body.len();
    let answer =
        format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}");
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

fn auth_server(id: &str) -> String {
    server("200 OK", &json!({ "id": id }).to_string())
}

/// One that knows no token.
fn refusing_server() -> String {
    server("401 Unauthorized", r#"{"code":"bad_jwt"}"#)
}

fn cx(database: &str, auth: Option<&str>, next: &str) -> Cx {
    let mut settings = vec![("NEXT_PUBLIC_ENO_EDITION", "marketplace")];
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
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub }));
    format!("Bearer {head}.{claims}.c2ln")
}

async fn send(
    cx: &Cx,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<Vec<u8>>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(path);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, token);
    }
    let body = body.map_or_else(Body::empty, Body::from);
    let mut request = request.body(body).unwrap();
    let visitor = ClientIp("203.0.113.9".into());
    request.extensions_mut().insert(visitor);
    let both = routes(handed_on).merge(saved_searches_id::routes(handed_on));
    let service = any_service(both.with_state(cx.clone()));
    let answer = Handler::call(service, request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

const HANDLERS: [(&str, &str); 4] = [
    ("GET", PATH),
    ("POST", PATH),
    ("DELETE", "/api/saved-searches/a"),
    ("PATCH", "/api/saved-searches/a"),
];

#[tokio::test]
async fn a_guest_is_a_401_before_the_body_is_looked_at() {
    let auth = auth_server(P);
    let signed_out = cx(NOWHERE, Some(&auth), CLOSED);
    let refusing = cx(NOWHERE, Some(&refusing_server()), CLOSED);
    for (method, path) in HANDLERS {
        for (cx, token) in [(&signed_out, None), (&refusing, Some("Bearer nonsense"))] {
            let (status, head, body) = send(cx, method, path, token, Some(b"{".to_vec())).await;
            assert_eq!(
                (status, &*body),
                (401, r#"{"error":"auth_required"}"#),
                "{method}"
            );
            assert_eq!(head[header::CONTENT_TYPE], JSON_CONTENT_TYPE);
            assert!(!head.contains_key(header::SET_COOKIE));
        }
    }
}

#[tokio::test]
async fn without_sign_in_settings_or_a_database_it_is_an_internal_error() {
    let auth = auth_server(P);
    let token = bearer(P);
    for cx in [cx(NOWHERE, None, CLOSED), cx(NOWHERE, Some(&auth), CLOSED)] {
        for (method, path) in HANDLERS {
            let (status, _, body) = send(&cx, method, path, Some(&token), None).await;
            assert_eq!(
                (status, &*body),
                (500, r#"{"error":"internal_error"}"#),
                "{method}"
            );
        }
    }
}

#[tokio::test]
async fn each_route_has_the_methods_of_its_file() {
    let cx = cx(NOWHERE, None, CLOSED);
    let one = "/api/saved-searches/a";
    for (method, path) in [
        ("PUT", PATH),
        ("DELETE", PATH),
        ("PATCH", PATH),
        ("GET", one),
        ("HEAD", one),
        ("POST", one),
        ("PUT", one),
    ] {
        let (status, _, body) = send(&cx, method, path, None, None).await;
        assert_eq!((status, &*body), (405, ""), "{method} {path}");
    }
    for (path, allow) in [
        (PATH, "GET, HEAD, OPTIONS, POST"),
        (one, "DELETE, OPTIONS, PATCH"),
    ] {
        let (status, head, _) = send(&cx, "OPTIONS", path, None, None).await;
        assert_eq!(status, 204);
        assert_eq!(head[header::ALLOW], allow);
    }
}

#[derive(Deserialize)]
struct Step {
    m: String,
    id: Option<String>,
    b: Option<String>,
    pad: Option<usize>,
    /// Absent: the first person; `null`: a guest.
    #[serde(default, deserialize_with = "given")]
    u: Option<Option<String>>,
    race: Option<String>,
    /// Our answer where a decision differs from TypeScript.
    decided: Option<(u16, String)>,
    /// The label is made of a price, which needs `group_vnd`.
    #[serde(default)]
    vnd: bool,
}

fn given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(d).map(Some)
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: Vec<String>,
    steps: Vec<Step>,
    #[serde(default)]
    away: bool,
    answers: Vec<(u16, Option<String>, String)>,
    left: Vec<Vec<Value>>,
}

/// The throwaway database of `AREA_SAVED_SEARCHES_1_DB`, and no other.
fn database() -> String {
    let url = std::env::var("AREA_SAVED_SEARCHES_1_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn run(sql: &mut PgConnection, statement: &str) {
    sqlx::raw_sql(AssertSqlSafe(statement.to_owned()))
        .execute(sql)
        .await
        .unwrap();
}

/// New ids get the name of their turn, and the time of a new row in the list is left out.
fn settled(mut body: String, made: &[String]) -> String {
    for (i, id) in made.iter().enumerate() {
        body = body.replace(&format!("\"{id}\""), &format!("\"new{i}\""));
    }
    let mut parts = body.split("{\"id\":\"");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str("{\"id\":\"");
        match part.split_once("\"createdAt\":\"") {
            Some((before, after)) if part.starts_with("new") => {
                let (_, rest) = after.split_once('"').unwrap();
                out.push_str(&format!("{before}\"createdAt\":\"NEW\"{rest}"));
            }
            _ => out.push_str(part),
        }
    }
    out
}

/// Half an emoji, which TypeScript keeps where a cut leaves it, is U+FFFD here (decision 24).
fn whole(text: &str) -> String {
    text.replace("\\ud83d", "\u{fffd}")
}

async fn replay(sql: &mut PgConnection, cxs: &[Cx; 2], case: &Case) {
    let name = &case.name;
    run(sql, EMPTY).await;
    for statement in &case.sql {
        run(sql, statement).await;
    }
    if case.away {
        run(sql, r#"ALTER TABLE "SavedSearch" RENAME TO away"#).await;
    }
    let ids = "SELECT id FROM \"SavedSearch\" ORDER BY \"createdAt\", id";
    let mut known: Vec<String> = Vec::new();
    if !case.away {
        known = sqlx::query_scalar(ids).fetch_all(&mut *sql).await.unwrap();
    }
    let mut made: Vec<String> = Vec::new();
    for (n, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
        let who = match &step.u {
            None => Some(P),
            Some(u) => u.as_deref(),
        };
        // `throw`: a profile that cannot be read, here a `sub` the auth server does not confirm as a row.
        let (cx, token) = match who {
            Some("throw") => (cx(NOWHERE, Some(&auth_server(P)), CLOSED), Some(bearer(P))),
            Some(id) if id == Q => (cxs[1].clone(), Some(bearer(Q))),
            Some(_) => (cxs[0].clone(), Some(bearer(P))),
            None => (cxs[0].clone(), None),
        };
        let path = match &step.id {
            None => PATH.to_owned(),
            Some(id) => format!("{PATH}/{}", encode_component(id)),
        };
        // axum gives an empty segment no route; nginx sends it to Next.
        if step.id.as_deref() == Some("") {
            continue;
        }
        let body = match step.pad {
            Some(pad) => Some(format!(r#"{{"label":"x","pad":"{}"}}"#, "a".repeat(pad))),
            None => step.b.clone(),
        };
        let body = body.map(String::into_bytes);
        // Another connection holds an uncommitted row with the same filters: the insert waits for it.
        let other = match &step.race {
            Some(params) => {
                let mut side = PgConnection::connect(&database()).await.unwrap();
                run(&mut side, "BEGIN").await;
                sqlx::query(r#"INSERT INTO "SavedSearch" (id, "profileId", label, params, notify, "lastNotifiedAt", "createdAt") VALUES ('won', $1, 'Won', $2, true, '2026-10-01T02:03:04.005', '2026-10-01T02:03:04.005')"#)
                    .bind(Uuid::parse_str(P).unwrap())
                    .bind(params)
                    .execute(&mut side)
                    .await
                    .unwrap();
                known.push("won".to_owned());
                Some(tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                    run(&mut side, "COMMIT").await;
                }))
            }
            None => None,
        };
        let (status, head, got) = send(&cx, &step.m, &path, token.as_deref(), body).await;
        if let Some(other) = other {
            other.await.unwrap();
        }
        if !case.away {
            let now: Vec<String> = sqlx::query_scalar(ids).fetch_all(&mut *sql).await.unwrap();
            for id in now {
                if !known.contains(&id) {
                    known.push(id.clone());
                    made.push(id);
                }
            }
        }
        let kind = head
            .get(header::CONTENT_TYPE)
            .map(|v| v.to_str().unwrap().to_owned());
        // TypeScript's bare `Response` spells the type without the charset in places; the body and status are its wire.
        assert_eq!(kind.as_deref(), Some(JSON_CONTENT_TYPE), "{name} #{n}");
        let expected = match &step.decided {
            Some((status, body)) => (*status, body.clone()),
            None => (expected.0, whole(&expected.2)),
        };
        assert_eq!((status, settled(got, &made)), expected, "{name} #{n}");
    }
    if case.away {
        run(sql, r#"ALTER TABLE away RENAME TO "SavedSearch""#).await;
    }
    let rows: Vec<(String, Uuid, String, String, bool, bool, String)> = sqlx::query_as(
        r#"SELECT id, "profileId", label, params, notify, "lastNotifiedAt" = "createdAt", to_char("createdAt", 'YYYY-MM-DD HH24:MI:SS.FF3')
        FROM "SavedSearch" ORDER BY "createdAt", id COLLATE "C""#,
    )
    .fetch_all(&mut *sql)
    .await
    .unwrap();
    let left: Vec<Vec<Value>> = rows
        .into_iter()
        .map(|(id, profile, label, params, notify, same, at)| {
            let turn = made.iter().position(|m| *m == id);
            let (id, last) = match turn {
                Some(i) => (format!("new{i}"), Value::from(same)),
                // Postgres prints a timestamp without trailing zeros.
                None => (
                    id,
                    Value::from(at.trim_end_matches('0').trim_end_matches('.')),
                ),
            };
            let profile = profile.to_string();
            vec![
                id.into(),
                profile.into(),
                label.into(),
                params.into(),
                notify.into(),
                last,
            ]
        })
        .collect();
    let expected: Vec<Vec<Value>> = case
        .left
        .iter()
        .map(|row| {
            let mut row = row.clone();
            row[3] = whole(row[3].as_str().unwrap()).into();
            row
        })
        .collect();
    assert_eq!(left, expected, "{name}: rows");
}

/// The cases that need a label made of a price, or the ones that do not.
async fn as_typescript(priced: bool) -> usize {
    let url = database();
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let auth = [auth_server(P), auth_server(Q)];
    let cxs = [
        cx(&url, Some(&auth[0]), CLOSED),
        cx(&url, Some(&auth[1]), CLOSED),
    ];
    let full = std::env::var("AREA_SAVED_SEARCHES_1_FULL")
        .ok()
        .map(|path| std::fs::read_to_string(path).unwrap());
    let texts: Vec<&str> = match &full {
        Some(full) => vec![full.as_str()],
        None => CASES.to_vec(),
    };
    let mut run_cases = 0;
    for line in texts.iter().flat_map(|text| text.lines()) {
        let case: Case = serde_json::from_str(&whole_line(line)).unwrap();
        if case.steps.iter().any(|step| step.vnd) == priced {
            replay(&mut sql, &cxs, &case).await;
            run_cases += 1;
        }
    }
    run(&mut sql, EMPTY).await;
    run_cases
}

/// A lone half of a surrogate pair in the recording itself, which no Rust text holds.
fn whole_line(line: &str) -> String {
    js_compat::json::stringify(&js_compat::json::parse(line).unwrap()).unwrap()
}

/// Both tests use one database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    assert!(as_typescript(false).await > 100);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn labels_made_of_a_price_as_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    assert!(as_typescript(true).await > 0);
}

/// The list in TypeScript sorts by the time alone; rows of one moment come by id here.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_of_one_moment_are_listed_by_id_and_a_saved_row_alerts_from_now() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let url = database();
    let mut sql = PgConnection::connect(&url).await.unwrap();
    run(&mut sql, EMPTY).await;
    let auth = auth_server(P);
    let cx = cx(&url, Some(&auth), CLOSED);
    run(&mut sql, &format!(r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") VALUES ('{P}', 'a@example.test', 'u', now())"#)).await;
    run(&mut sql, &format!(r#"INSERT INTO "SavedSearch" (id, "profileId", label, params, "createdAt") VALUES ('a', '{P}', 'a', '{{}}', '2026-01-01'), ('b', '{P}', 'b', 'x', '2026-01-01')"#)).await;
    let token = bearer(P);
    let (_, _, body) = send(&cx, "GET", PATH, Some(&token), None).await;
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["searches"][0]["id"], "b");
    assert_eq!(body["searches"][1]["id"], "a");
    let before = DbTime::now().millis();
    let params = br#"{"params":{"q":"sofa"}}"#.to_vec();
    let (status, _, _) = send(&cx, "POST", PATH, Some(&token), Some(params)).await;
    assert_eq!(status, 201);
    let (made, last): (DbTime, DbTime) = sqlx::query_as(
        r#"SELECT "createdAt", "lastNotifiedAt" FROM "SavedSearch" WHERE label = '"sofa"'"#,
    )
    .fetch_one(&mut sql)
    .await
    .unwrap();
    assert!(made == last && made.millis() >= before && made.millis() <= DbTime::now().millis());
    run(&mut sql, EMPTY).await;
}
