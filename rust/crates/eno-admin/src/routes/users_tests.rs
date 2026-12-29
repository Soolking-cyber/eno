//! `oracle/route.ts`: the answers of TypeScript and the rows it left, for both files of the console. The session was mocked there; here a
//! stand-in auth server knows each person by the token, and is the storage and GoTrue as well. The database:
//! `USERS1_DB="$(fleetdb area-admin-users-1)"`; its tables are emptied.

use std::collections::BTreeMap;

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use serde::Deserialize;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const PERSON: &str = "00000000-0000-4000-8000-000000000002";

#[derive(Deserialize)]
struct World {
    world: Vec<String>,
    /// Reads every row a case can touch, in a form that is the same an hour later.
    show: String,
    untouched: Rows,
}

type Rows = BTreeMap<String, Vec<Value>>;

#[derive(Deserialize)]
struct Case {
    method: String,
    path: String,
    query: Option<String>,
    /// One character for each byte.
    body: Option<String>,
    #[serde(default)]
    guest: bool,
    #[serde(default)]
    before: Vec<String>,
    #[serde(default)]
    undo: Vec<String>,
    /// So many at once; their answers are sorted.
    times: Option<usize>,
    /// What Rust answers instead of a 500, on purpose (DECISIONS-2 21, 24 and 27).
    differs: Option<(u16, String)>,
    /// A long one as its SHA-1.
    answers: Vec<(u16, String)>,
    /// How many rows of a table are gone or another now, and those that are new or another now.
    changed: BTreeMap<String, (usize, Vec<Value>)>,
}

impl Case {
    fn name(&self) -> String {
        let query = self.query.as_deref().unwrap_or_default();
        let body = self.body.as_deref().unwrap_or_default();
        let body: String = body.chars().take(150).collect();
        format!("{} {}?{query} {body}", self.method, self.path)
    }

    fn request(&self) -> Request {
        let who = if self.guest { "member" } else { "boss" };
        let query = self.query.as_ref().map(|query| format!("?{query}"));
        let uri = format!("{PATH}{}{}", self.path, query.unwrap_or_default());
        let body = self.body.as_deref().unwrap_or_default();
        let body: Vec<u8> = body.chars().map(|c| u8::try_from(c).unwrap()).collect();
        request(&self.method, &uri, Some(who), body)
    }
}

fn request(method: &str, uri: &str, who: Option<&str>, body: Vec<u8>) -> Request {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(who) = who {
        let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
        let session =
            format!(r#"{{"access_token":"{who}","refresh_token":"r","expires_at":{at}}}"#);
        request = request.header("cookie", format!("sb-127-auth-token={session}"));
    }
    request.body(Body::from(body)).unwrap()
}

fn world() -> World {
    serde_json::from_str(include_str!(
        "../../tests/fixtures/area-admin-users-1-world.json"
    ))
    .unwrap()
}

fn cases(lines: &str) -> Vec<Case> {
    let cases = lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    cases.collect()
}

const READS: &str = include_str!("../../tests/fixtures/area-admin-users-1-read.jsonl");
const WRITES: &str = include_str!("../../tests/fixtures/area-admin-users-1-write.jsonl");

/// The auth server, where the token is the address before `@eno.vn`, an empty storage, GoTrue and Next.
async fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut got = Vec::new();
                while !got.ends_with(b"\r\n\r\n") {
                    let Ok(byte) = stream.read_u8().await else {
                        return;
                    };
                    got.push(byte);
                }
                let head = String::from_utf8_lossy(&got).to_lowercase();
                let value = |name: &str| head.lines().find_map(|line| line.strip_prefix(name));
                let size = value("content-length: ").map_or(0, |size| size.parse().unwrap());
                stream.read_exact(&mut vec![0; size]).await.unwrap();
                let body = if head.starts_with("get /auth/v1/user ") {
                    let who = value("authorization: bearer ").unwrap();
                    format!(r#"{{"id":"{PERSON}","email":"{who}@ENO.vn"}}"#)
                } else if head.contains(" /storage/v1/object/list/") {
                    "[]".to_owned()
                } else {
                    "{}".to_owned()
                };
                let size = body.len();
                let answer = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            });
        }
    });
    base
}

async fn both(database: &str, signed_in: bool) -> Router {
    let host = server().await;
    let mut settings = vec![
        ("ADMIN_EMAILS", "Boss@eno.vn,second@eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("SUPABASE_SECRET_KEY", "login"),
    ];
    if signed_in {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL", &host));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    }
    let settings = settings
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&host]).unwrap(),
        bridge: Bridge::new(&host, &"s".repeat(64)).unwrap(),
        storage: Some(Storage::new(&host, Some(&host), "login").unwrap()),
        config: Arc::new(Config::new(settings)),
    };
    let one = super::super::users_id::routes();
    routes().merge(one).with_state(cx)
}

async fn send(routes: &Router, request: Request) -> (u16, String, HeaderMap) {
    let answer = routes.clone().oneshot(request).await.unwrap();
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap(), headers)
}

fn short(text: &str) -> String {
    // The recording counts UTF-16 units.
    if js_compat::text::utf16_len(text) <= 1500 {
        return text.to_owned();
    }
    let hash = Sha1::digest(text);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha1 {hash}")
}

struct Desk {
    routes: Router,
    admin: PgConnection,
    world: World,
    wrong: Vec<String>,
}

impl Desk {
    async fn open() -> Self {
        let url = std::env::var("USERS1_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let mut desk = Self {
            routes: both(&url, true).await,
            admin: PgConnection::connect(&url).await.unwrap(),
            world: world(),
            wrong: Vec::new(),
        };
        desk.reset().await;
        assert_eq!(desk.show().await, desk.world.untouched);
        desk
    }

    async fn run(&mut self, statements: &[String]) {
        for sql in statements {
            let done = sqlx::query(AssertSqlSafe(sql.clone())).execute(&mut self.admin);
            done.await.unwrap();
        }
    }

    async fn reset(&mut self) {
        let world = self.world.world.clone();
        self.run(&world).await;
    }

    async fn show(&mut self) -> Rows {
        let show = sqlx::query_scalar(AssertSqlSafe(self.world.show.clone()));
        let rows: String = show.fetch_one(&mut self.admin).await.unwrap();
        serde_json::from_str(&rows).unwrap()
    }

    /// Whether the case left rows.
    async fn replay(&mut self, case: &Case) -> bool {
        let name = case.name();
        self.run(&case.before).await;
        let mut calls = tokio::task::JoinSet::new();
        for _ in 0..case.times.unwrap_or(1) {
            let (routes, request) = (self.routes.clone(), case.request());
            calls.spawn(async move { send(&routes, request).await });
        }
        let mut answers = calls.join_all().await;
        answers.sort_by_key(|answer| answer.0);
        self.run(&case.undo).await;
        for (_, text, headers) in &answers {
            let kind = headers["content-type"].to_str().unwrap();
            assert!(kind.starts_with("application/json"), "{name} {text}");
            assert!(!headers.contains_key("set-cookie"), "{name}");
        }
        let got = answers
            .iter()
            .map(|(status, text, _)| (*status, short(text)));
        let got: Vec<(u16, String)> = got.collect();
        let now = self.show().await;
        let mut changed = BTreeMap::new();
        for (table, rows) in &now {
            let old = &self.world.untouched[table];
            if rows != old {
                let gone = old.iter().filter(|row| !rows.contains(row)).count();
                let fresh = rows.iter().filter(|row| !old.contains(row)).cloned();
                changed.insert(table.clone(), (gone, fresh.collect::<Vec<_>>()));
            }
        }
        if let Some(differs) = &case.differs {
            assert_eq!(got, std::slice::from_ref(differs), "{name}");
            assert!(matches!(case.answers[0].0, 400 | 500), "{name}");
            assert_eq!(
                changed.is_empty(),
                differs.0 == 400 || case.method == "GET",
                "{name}"
            );
            if let Some((_, audit)) = changed.get("audit") {
                let reason = audit[0][6]["reason"].as_str().unwrap();
                assert!(reason.ends_with('\u{fffd}'), "{name} {reason}");
            }
        } else {
            if got != case.answers {
                let (want, all) = (&case.answers, &answers[0].1);
                self.wrong
                    .push(format!("{name}\n {got:?}\n {want:?}\n {all}"));
            }
            let (got, want) = (json!(changed), json!(case.changed));
            if got != want {
                self.wrong.push(format!("{name}\n {got}\n {want}"));
            }
        }
        !changed.is_empty()
    }
}

#[test]
fn the_recording_is_whole() {
    let count = |status: u16, cases: &[Case]| {
        let answers = cases.iter().flat_map(|case| &case.answers);
        answers.filter(|answer| answer.0 == status).count()
    };
    let (reads, writes) = (cases(READS), cases(WRITES));
    assert!(reads.len() > 200 && writes.len() > 100);
    assert!(count(200, &reads) > 170 && count(404, &reads) > 8);
    for status in [200, 400, 403, 404, 409, 500] {
        assert!(count(status, &writes) > 1, "{status}");
    }
}

/// Everything decided before the database, and a 500 where a row is needed.
#[tokio::test]
async fn refusals_as_typescript_without_a_database() {
    let routes = both(NOWHERE, true).await;
    let (mut refused, mut failed) = (0, 0);
    for case in cases(READS).iter().chain(&cases(WRITES)) {
        let (status, text, _) = send(&routes, case.request()).await;
        if status == 500 {
            assert_eq!(text, r#"{"error":"internal_error"}"#, "{}", case.name());
            failed += 1;
        } else {
            let known = case.differs.as_ref().unwrap_or(&case.answers[0]);
            assert_eq!((status, &text), (known.0, &known.1), "{}", case.name());
            refused += 1;
        }
    }
    assert!(refused > 40 && failed > 200, "{refused} {failed}");
}

#[tokio::test]
async fn only_an_admins_session_opens_it() {
    let routes = both(NOWHERE, true).await;
    let one = format!("{PATH}/{PERSON}");
    let forbidden = r#"{"error":"Forbidden"}"#;
    for (method, uri) in [("GET", PATH), ("GET", &*one), ("POST", &*one)] {
        for who in [None, Some("member")] {
            let (status, text, _) = send(&routes, request(method, uri, who, vec![])).await;
            assert_eq!((status, &*text), (403, forbidden), "{method} {uri}");
        }
        // A token alone is no session.
        let mut asked = request(method, uri, None, vec![]);
        let token = "Bearer boss".parse().unwrap();
        asked.headers_mut().insert("authorization", token);
        assert_eq!(send(&routes, asked).await.0, 403, "{method} {uri}");
    }
    for (method, uri, status) in [
        ("HEAD", PATH, 500),
        ("HEAD", &*one, 500),
        ("OPTIONS", PATH, 204),
        ("POST", PATH, 405),
        ("DELETE", &*one, 405),
        // A broken escape, and one that is whole.
        ("GET", "/api/admin/users/%zz", 404),
        ("GET", &*one.replace('-', "%2D"), 500),
    ] {
        let method = Method::from_bytes(method.as_bytes()).unwrap();
        let (got, ..) = send(&routes, request(method.as_str(), uri, Some("boss"), vec![])).await;
        assert_eq!(got, status, "{method} {uri}");
    }
    let closed = both(NOWHERE, false).await;
    let (status, text, _) = send(&closed, request("GET", PATH, Some("boss"), vec![])).await;
    assert_eq!((status, &*text), (500, r#"{"error":"internal_error"}"#));
    let long = vec![b' '; 10 * 1024 * 1024 + 1];
    let (status, text, _) = send(&routes, request("POST", &one, Some("boss"), long)).await;
    assert_eq!((status, &*text), (400, r#"{"error":"invalid_body"}"#));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_in_typescript() {
    let mut desk = Desk::open().await;
    for case in cases(READS) {
        assert!(!desk.replay(&case).await, "{}", case.name());
    }
    let mut wrote = 0;
    for case in cases(WRITES) {
        if desk.replay(&case).await {
            wrote += 1;
            desk.reset().await;
        }
    }
    assert!(desk.wrong.is_empty(), "{}", desk.wrong.join("\n"));
    assert!(wrote > 30, "{wrote}");
}
