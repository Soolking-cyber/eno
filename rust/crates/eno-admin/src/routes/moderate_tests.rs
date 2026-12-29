//! `oracle/route.ts`: the answers of TypeScript, the rows it left and the pages it refreshed. The admin check was mocked there; here a
//! stand-in auth server knows each person by the token, and a stand-in for Next writes down the refreshed pages.

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method};
use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use serde_json::Map;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

/// Most of the cases by hand and twenty by chance, chosen by `oracle/pack.ts`.
const CASES: [&str; 9] = [
    include_str!("../../tests/fixtures/area-admin-moderate-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-3.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-4.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-5.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-6.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-7.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-8.jsonl"),
    include_str!("../../tests/fixtures/area-admin-moderate-1-9.jsonl"),
];
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

type Row = (String, Map<String, Value>);

#[derive(Deserialize)]
struct Head {
    /// The functions that put the rows of a case and read what is left, in a form that is the same an hour later.
    setup: Vec<String>,
    /// The columns a row does not name.
    common: Value,
    /// The people, shops, listings and texts of every case.
    base: Vec<Row>,
}

#[derive(Deserialize)]
struct Case {
    #[serde(default)]
    rows: Vec<Row>,
    /// What is different in the rows of every case.
    #[serde(default)]
    edit: Vec<Row>,
    /// The bodies, one character for each byte.
    calls: Vec<String>,
    #[serde(default)]
    guest: bool,
    /// The identity gate is on.
    #[serde(default)]
    gate: bool,
    /// What another writer holds until every call of the case waits for it: they come at once, and their answers are sorted.
    hold: Option<String>,
    before: Option<String>,
    after: Option<String>,
    /// What Rust answers instead, on purpose (DECISIONS-2 21 and 27); nothing is written then.
    differs: Option<(u16, String)>,
    answers: Vec<(u16, String)>,
    /// How many of the rows are gone or another now, and those that are new or another now.
    #[serde(default)]
    gone: usize,
    #[serde(default)]
    fresh: Vec<String>,
    #[serde(default)]
    purged: Vec<String>,
}

impl Case {
    fn all_rows(&self, head: &Head) -> String {
        let mut rows = head.base.clone();
        for (table, edit) in &self.edit {
            let row = rows
                .iter_mut()
                .find(|(t, row)| t == table && row.get("id") == edit.get("id"));
            row.unwrap().1.extend(edit.clone());
        }
        rows.extend(self.rows.clone());
        json!(rows)
            .to_string()
            .replace("%seat%", STORE_REVIEW_SEAT_EMAILS[0])
    }
}

fn parse(text: &str) -> (Head, Vec<Case>) {
    let mut lines = text.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
}

/// Reads whole requests and answers each by its head and body.
async fn server(answer: impl Fn(&str, &[u8]) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&got).to_lowercase();
            let size = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "));
            let mut body = vec![0; size.map_or(0, |size| size.parse().unwrap())];
            stream.read_exact(&mut body).await.unwrap();
            let answer = answer(&head, &body);
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply(body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

/// The token is the person: the address before `@eno.vn`.
async fn auth() -> String {
    server(|head, _| {
        let token = head
            .lines()
            .find_map(|line| line.strip_prefix("authorization: bearer "));
        let (id, who) = ("00000000-0000-4000-8000-000000000001", token.unwrap());
        reply(&format!(r#"{{"id":"{id}","email":"{who}@ENO.vn"}}"#))
    })
    .await
}

fn context(database: &str, auth: Option<&str>, next: &str, gate: bool) -> Cx {
    let mut settings = vec![
        ("ADMIN_EMAILS", "Boss@eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL", auth));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    }
    if gate {
        settings.push(("IDENTITY_GATE_ENFORCED", "1"));
    }
    let settings: Vec<(String, String)> = settings
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn cookie(token: &str) -> (&'static str, String) {
    let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
    let session = format!(r#"{{"access_token":"{token}","refresh_token":"r","expires_at":{at}}}"#);
    ("cookie", format!("sb-127-auth-token={session}"))
}

async fn send(
    routes: &Router,
    method: Method,
    header: Option<(&'static str, String)>,
    body: impl Into<Body>,
) -> (u16, String, HeaderMap) {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some((name, value)) = header {
        request = request.header(name, value);
    }
    let request = request.body(body.into()).unwrap();
    let answer = routes.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let headers = answer.headers().clone();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap(), headers)
}

async fn send_call(routes: &Router, call: &str, guest: bool) -> (u16, String) {
    let who = Some(cookie(if guest { "member" } else { "boss" }));
    let bytes: Vec<u8> = call.chars().map(|c| u8::try_from(c).unwrap()).collect();
    let (status, text, headers) = send(routes, Method::POST, who, bytes).await;
    assert_eq!(headers["content-type"], "application/json;charset=utf-8");
    for name in ["set-cookie", "cache-control"] {
        assert!(!headers.contains_key(name));
    }
    (status, text)
}

fn error(text: &str) -> String {
    json!({ "error": text }).to_string()
}

/// What is decided before the database.
#[tokio::test]
async fn refusals_as_typescript_and_a_500_without_a_database() {
    let auth = auth().await;
    let cx = context(NOWHERE, Some(&auth), "http://127.0.0.1:1", false);
    let routes = routes().with_state(cx);
    let early = ["Forbidden", "Invalid body", "Unknown action", "Missing id"];
    let mut seen = 0;
    for case in CASES.into_iter().flat_map(|text| parse(text).1) {
        for (call, (status, text)) in case.calls.iter().zip(&case.answers) {
            let differs = case.differs.as_ref();
            let (status, text) = differs.map_or((*status, text.clone()), |(s, e)| (*s, error(e)));
            let early = early.iter().chain(&["No ids", "empty"]);
            if early.clone().any(|e| text == error(e)) || differs.is_some() && status == 404 {
                let got = send_call(&routes, call, case.guest).await;
                assert_eq!(got, (status, text), "{call}");
                seen += 1;
            }
        }
    }
    assert!(seen > 40, "{seen}");
    for (action, status) in [("unpublish", 500), ("set-note", 200), ("bulk-dismiss", 500)] {
        let call = json!({ "action": action, "id": "a", "ids": ["a"] }).to_string();
        let text = match status {
            200 => r#"{"ok":true}"#.to_owned(),
            _ => error("internal_error"),
        };
        assert_eq!(send_call(&routes, &call, false).await, (status, text));
    }
}

#[tokio::test]
async fn only_the_cookies_of_an_admin_open_it() {
    let auth = auth().await;
    let cx = context(NOWHERE, Some(&auth), "http://127.0.0.1:1", false);
    let desk = routes().with_state(cx);
    let bearer = ("authorization", "Bearer boss".to_owned());
    for header in [None, Some(bearer), Some(cookie("member"))] {
        let got = send(&desk, Method::POST, header, "{").await;
        assert_eq!((got.0, got.1), (403, error("Forbidden")));
    }
    for (method, status) in [
        (Method::OPTIONS, 204),
        (Method::GET, 405),
        (Method::PUT, 405),
        (Method::DELETE, 405),
    ] {
        let got = send(&desk, method, None, "").await;
        assert_eq!((got.0, &*got.1), (status, ""));
    }
    let cx = context(NOWHERE, None, "http://127.0.0.1:1", false);
    let nobody = routes().with_state(cx);
    let got = send(&nobody, Method::POST, Some(cookie("boss")), "").await;
    assert_eq!((got.0, got.1), (500, error("internal_error")));
}

#[tokio::test]
async fn a_body_beyond_what_next_keeps_is_an_invalid_body() {
    let auth = auth().await;
    let cx = context(NOWHERE, Some(&auth), "http://127.0.0.1:1", false);
    let routes = routes().with_state(cx);
    for (pad, text) in [(70_000, "Missing id"), (MAX_BODY, "Invalid body")] {
        let body = format!("{{}}{}", " ".repeat(pad));
        let got = send(&routes, Method::POST, Some(cookie("boss")), body).await;
        assert_eq!((got.0, got.1), (400, error(text)), "{pad}");
    }
}

async fn run(conn: &mut PgConnection, sql: &str) {
    sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(conn)
        .await
        .unwrap();
}

async fn left(conn: &mut PgConnection) -> Vec<String> {
    sqlx::query_scalar("SELECT fleet_left()")
        .fetch_all(conn)
        .await
        .unwrap()
}

/// The end of a hold asks for a listing's page twice in TypeScript and once in Rust. The home page is counted: it goes with each takedown.
fn once(mut pages: Vec<String>) -> Vec<String> {
    pages.sort();
    pages.dedup_by(|a, b| a == b && a != "/");
    pages
}

async fn all_wait(conn: &mut PgConnection, calls: usize) {
    for _ in 0..200 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        if usize::try_from(waiting).unwrap() >= calls {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the calls do not wait for the lock");
}

/// `ADMIN_MODERATE_1_DB="$(fleetdb area-admin-moderate-1)"`: a throwaway database with the site's tables, twenty of which are emptied.
/// `ADMIN_MODERATE_1_CASES`: another recording, `oracle/full/route.jsonl`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_rows_and_pages_as_typescript() {
    let url = std::env::var("ADMIN_MODERATE_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let full = std::env::var("ADMIN_MODERATE_1_CASES");
    let texts = match full {
        Ok(path) => vec![std::fs::read_to_string(path).unwrap()],
        Err(_) => CASES.map(str::to_owned).to_vec(),
    };
    let auth = auth().await;
    let purged = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = purged.clone();
    let next = server(move |_, body| {
        let asked: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(
            (&asked["patterns"], &asked["tags"]),
            (&json!([]), &json!([]))
        );
        let paths: Vec<String> = serde_json::from_value(asked["paths"].clone()).unwrap();
        seen.lock().unwrap().extend(paths);
        reply("")
    })
    .await;
    let mut conn = PgConnection::connect(&url).await.unwrap();
    let mut wrong = Vec::new();
    let mut count = 0;
    for text in &texts {
        let (head, cases) = parse(text);
        for sql in &head.setup {
            run(&mut conn, sql).await;
        }
        for case in cases {
            count += 1;
            sqlx::query("SELECT fleet_put($1::text::jsonb, $2::text::jsonb)")
                .bind(case.all_rows(&head))
                .bind(head.common.to_string())
                .execute(&mut conn)
                .await
                .unwrap();
            let was = left(&mut conn).await;
            if let Some(sql) = &case.before {
                run(&mut conn, sql).await;
            }
            let cx = context(&url, Some(&auth), &next, case.gate);
            let db = cx.db.clone();
            let routes = routes().with_state(cx);
            let mut got = Vec::new();
            if let Some(hold) = &case.hold {
                let mut other = PgConnection::connect(&url).await.unwrap();
                run(&mut other, &format!("BEGIN;{hold}")).await;
                let calls = case.calls.iter().map(|call| {
                    let (routes, call, guest) = (routes.clone(), call.clone(), case.guest);
                    tokio::spawn(async move { send_call(&routes, &call, guest).await })
                });
                let calls: Vec<_> = calls.collect();
                all_wait(&mut conn, calls.len()).await;
                run(&mut other, "COMMIT").await;
                for call in calls {
                    got.push(call.await.unwrap());
                }
                got.sort();
            } else {
                for call in &case.calls {
                    got.push(send_call(&routes, call, case.guest).await);
                }
            }
            let mut answers = Vec::new();
            for (status, text) in got {
                let text: String = sqlx::query_scalar("SELECT fleet_norm($1)")
                    .bind(text)
                    .fetch_one(&mut conn)
                    .await
                    .unwrap();
                answers.push((status, text));
            }
            // Pages of a removal and pushes come after the answer.
            assert!(db.shutdown(Duration::from_secs(20)).await);
            if let Some(sql) = &case.after {
                run(&mut conn, sql).await;
            }
            let is = left(&mut conn).await;
            let gone = was.iter().filter(|row| !is.contains(row)).count();
            let fresh: Vec<&String> = is.iter().filter(|row| !was.contains(row)).collect();
            let pages = once(std::mem::take(&mut *purged.lock().unwrap()));
            let same = match &case.differs {
                Some((status, text)) => {
                    answers == [(*status, error(text))]
                        && gone == 0
                        && fresh.is_empty()
                        && pages.is_empty()
                }
                None => {
                    answers == case.answers
                        && gone == case.gone
                        && fresh == case.fresh.iter().collect::<Vec<_>>()
                        && pages == once(case.purged.clone())
                }
            };
            if !same {
                let calls: Vec<String> = case
                    .calls
                    .iter()
                    .map(|call| call.chars().take(150).collect())
                    .collect();
                let extra: Vec<_> = fresh
                    .iter()
                    .filter(|row| !case.fresh.contains(row))
                    .collect();
                let missing: Vec<_> = case.fresh.iter().filter(|r| !fresh.contains(r)).collect();
                wrong.push(format!(
                    "{calls:?} {:?} gate {}\n rust {answers:?} {gone} {pages:?} {extra:#?}\n ts {:?} {} {:?} {missing:#?}",
                    case.before, case.gate, case.answers, case.gone, case.purged
                ));
            }
        }
        let broken: i64 =
            sqlx::query_scalar("SELECT count(*) FROM compliance_audit_verify_chain()")
                .fetch_one(&mut conn)
                .await
                .unwrap();
        assert_eq!(broken, 0);
    }
    let shown: Vec<&str> = wrong.iter().take(12).map(String::as_str).collect();
    assert!(
        wrong.is_empty(),
        "{} of {count}\n{}",
        wrong.len(),
        shown.join("\n")
    );
}
