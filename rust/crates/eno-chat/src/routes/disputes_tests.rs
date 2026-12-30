//! The five files of `/api/disputes` against what TypeScript answered, asked of the storage and left in the tables (`oracle/route.ts`). There
//! the caller was mocked; here a token names the same person and a stand-in auth server accepts it.
#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_base::image_hash::Grey;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, storage::Storage};
use eno_guard::JSON_BODY_CAP;
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Pixels, Region};
use js_compat::base64;
use regress::Regex;
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use uuid::Uuid;

use super::*;
use crate::routes::{
    disputes_id, disputes_id_evidence, disputes_id_messages, disputes_id_withdraw,
};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-000000000001";

/// A photo becomes `W:` and its bytes.
struct Fake;

impl Grey for Fake {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("not asked".to_owned()))
    }
}

impl Pixels for Fake {
    async fn on_white(&self, _: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        Err(PhotoError::Refused("not asked".to_owned()))
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("not asked".to_owned()))
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("not asked".to_owned()))
    }
    async fn small_webp(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> Result<Vec<u8>, PhotoError> {
        assert_eq!((edge, quality), (2000, 85));
        if photo == b"GONE" {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        if photo == b"BROKEN" {
            return Err(PhotoError::Refused("broken".to_owned()));
        }
        Ok([b"W:", photo].concat())
    }
}

// ── A server on this machine: the storage, and the auth server ──

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Fail {
    /// Which uploads are refused.
    upload: Vec<usize>,
    sign: String,
}

#[derive(Default)]
struct World {
    fail: Fail,
    uploads: usize,
    asks: Vec<Value>,
}

type Shared = Arc<Mutex<World>>;

/// Method, path, headers and body.
type Asked = (String, HashMap<String, String>, Vec<u8>);

fn read_request(stream: &mut impl Read) -> Option<Asked> {
    let (mut head, mut one) = (Vec::new(), [0]);
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut one).ok()? == 0 {
            return None;
        }
        head.push(one[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let mut lines = head.lines();
    let path = lines.next()?.split(' ').nth(1)?.to_owned();
    let headers: HashMap<_, _> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
        .collect();
    let size = headers.get("content-length");
    let mut body = vec![0; size.map_or(0, |size| size.parse().unwrap())];
    stream.read_exact(&mut body).ok()?;
    Some((path, headers, body))
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// As `Bun.serve` in `oracle/route.ts`.
fn answer(world: &mut World, (path, headers, body): &Asked) -> (u16, Value) {
    if path.starts_with("/auth/v1/") {
        let token = headers["authorization"].split('.').nth(1).unwrap();
        let claims: Value = serde_json::from_slice(&base64::decode_lenient(token)).unwrap();
        return (200, json!({ "id": claims["sub"] }));
    }
    let said = |name: &str| headers.get(name).map(String::as_str);
    let key = said("apikey") == Some("k") && said("authorization") == Some("Bearer k");
    if path.contains("/object/sign/") {
        let asked: Value = serde_json::from_slice(body).unwrap();
        let (seconds, paths) = (&asked["expiresIn"], &asked["paths"]);
        world.asks.push(json!(["sign", path, key, seconds, paths]));
        if world.fail.sign == "error" {
            return (500, json!({ "statusCode": "500", "message": "no" }));
        }
        let missing = world.fail.sign == "missing";
        let link = |(i, path): (usize, &Value)| {
            let to = format!("/object/sign/evidence/{}?token=t", path.as_str().unwrap());
            json!({ "path": path, "signedURL": (!missing || i > 0).then_some(to) })
        };
        let links = paths.as_array().unwrap().iter().enumerate().map(link);
        return (200, links.collect());
    }
    let shown = if body.len() > 200 {
        format!("#{}", body.len())
    } else {
        latin1(body)
    };
    let how = ["content-type", "cache-control", "x-upsert"].map(said);
    let [kind, cache, upsert] = how;
    world
        .asks
        .push(json!(["upload", path, key, kind, cache, upsert, shown]));
    world.uploads += 1;
    if world.fail.upload.contains(&(world.uploads - 1)) {
        return (400, json!({ "statusCode": "400", "message": "no" }));
    }
    (200, json!({ "Key": "x", "Id": "y" }))
}

fn server(world: Shared) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let Some(asked) = read_request(&mut stream) else {
                continue;
            };
            let (status, body) = answer(&mut world.lock().unwrap(), &asked);
            let body = body.to_string();
            let size = body.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {size}\r\n\r\n"
            );
            stream.write_all((head + &body).as_bytes()).unwrap();
        }
    });
    base
}

fn cx(database: &str, base: &str, stored: bool) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_SUPABASE_URL", base),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: stored.then(|| Storage::new(base, Some(base), "k").unwrap()),
        config: Arc::new(Config::new(settings)),
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub }));
    format!("{head}.{claims}.{}", part(json!("s")))
}

fn handed_on() -> Response {
    StatusCode::MISDIRECTED_REQUEST.into_response()
}

async fn send(cx: &Cx, request: Request) -> (u16, HeaderMap, String) {
    let all = routes(handed_on)
        .merge(disputes_id::routes(handed_on))
        .merge(disputes_id_messages::routes(handed_on))
        .merge(disputes_id_evidence::routes(Fake, handed_on))
        .merge(disputes_id_withdraw::routes(handed_on));
    let answer = Handler::call(any_service(all.with_state(cx.clone())), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn other_methods_answer_as_next_does() {
    let cx = cx(NOWHERE, "http://127.0.0.1:1", false);
    for (path, allow) in [
        ("/api/disputes", "GET, HEAD, OPTIONS"),
        ("/api/disputes/r1", "GET, HEAD, OPTIONS"),
        ("/api/disputes/r1/messages", "OPTIONS, POST"),
        ("/api/disputes/r1/evidence", "OPTIONS, POST"),
        ("/api/disputes/r1/withdraw", "OPTIONS, POST"),
    ] {
        for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
            let request = Request::builder().method(method).uri(path);
            let request = request.body(Body::empty()).unwrap();
            let (status, head, body) = send(&cx, request).await;
            let what = format!("{method} {path}");
            if method == "OPTIONS" {
                assert_eq!((status, &*body), (204, ""), "{what}");
                assert_eq!(head[header::ALLOW], allow);
            } else if allow.contains(method) {
                assert_eq!(status, 401, "{what}");
            } else {
                assert_eq!((status, &*body), (405, ""), "{what}");
            }
        }
    }
}

#[test]
fn the_limits_are_those_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    let sites = file["sites"].as_array().unwrap().iter();
    let ours = |site: &&Value| {
        let file = site["file"].as_str().unwrap();
        file.starts_with("src/app/api/disputes/")
    };
    let mut sites: Vec<_> = sites
        .filter(ours)
        .map(|site| {
            assert_eq!(site["window"], "1 h");
            json!([site["bucket"], site["limit"], site["strict"]]).to_string()
        })
        .collect();
    sites.sort();
    let ours = [
        disputes_id_evidence::PER_PERSON,
        disputes_id_messages::PER_PERSON,
    ];
    let ours = ours.map(|limit| {
        assert_eq!(limit.window_sec, 3600);
        json!([limit.bucket, limit.max, limit.strict]).to_string()
    });
    assert_eq!(sites, ours);
}

// ── The recording ──

#[derive(Deserialize)]
struct Case {
    name: String,
    /// What differs from the ordinary case of the base.
    #[serde(default)]
    sql: String,
    #[serde(default)]
    nostore: bool,
    #[serde(default)]
    fail: Fail,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    answers: Vec<Recorded>,
}

#[derive(Deserialize)]
struct Step {
    r: String,
    /// Not there: P, who reported. `null`: nobody.
    #[serde(default = "reporter")]
    who: Option<String>,
    id: Option<String>,
    body: Option<String>,
    ct: Option<String>,
    len: Option<String>,
    both: Option<Both>,
    /// Where this service answers otherwise on purpose: decision 27, and a session that names no account.
    own: Option<(u16, String)>,
}

#[derive(Deserialize)]
struct Both {
    who: Option<String>,
    body: String,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Recorded {
    got: Vec<(u16, String)>,
    asks: Vec<Value>,
    state: Vec<String>,
}

fn reporter() -> Option<String> {
    Some(P.to_owned())
}

/// `§n§` stands for n letters; each other character is one byte.
fn bytes(text: &str) -> Vec<u8> {
    let plain =
        |text: &str| -> Vec<u8> { text.chars().map(|c| u8::try_from(c).unwrap()).collect() };
    let mut parts = text.split('§');
    let mut out = plain(parts.next().unwrap());
    while let (Some(n), Some(rest)) = (parts.next(), parts.next()) {
        out.resize(out.len() + n.parse::<usize>().unwrap(), b'x');
        out.extend(plain(rest));
    }
    out
}

impl Step {
    fn request(&self, who: Option<&str>, body: Option<&str>) -> Request {
        let id = self.id.as_deref().unwrap_or("r1").bytes();
        let id: String = id.map(|byte| format!("%{byte:02X}")).collect();
        let (method, path) = match &*self.r {
            "list" => (Method::GET, "/api/disputes".to_owned()),
            "room" => (Method::GET, format!("/api/disputes/{id}")),
            "write" => (Method::POST, format!("/api/disputes/{id}/messages")),
            other => (Method::POST, format!("/api/disputes/{id}/{other}")),
        };
        let mut request = Request::builder().method(method).uri(path);
        if let Some(who) = who {
            request = request.header(header::AUTHORIZATION, format!("Bearer {}", token(who)));
        }
        for (name, value) in [
            (header::CONTENT_TYPE, &self.ct),
            (header::CONTENT_LENGTH, &self.len),
        ] {
            if let Some(value) = value {
                request = request.header(name, value);
            }
        }
        let body = bytes(body.unwrap_or_default());
        request.body(body.into()).unwrap()
    }
}

/// What is new in each run gets a name, by the order in which it was seen.
struct Names {
    base: String,
    file: Regex,
    time: Regex,
    id: Regex,
    files: Vec<String>,
}

impl Names {
    fn new(base: &str) -> Self {
        let regex = |text| Regex::new(text).unwrap();
        Self {
            base: base.to_owned(),
            file: regex(r"\b(?!1700000000000)\d{13}-[a-z0-9]{1,8}(?=\.webp)"),
            time: regex(r#""202[67]-[^"]*Z""#),
            id: regex(r#""id":"c[a-z0-9]{20,}""#),
            files: Vec::new(),
        }
    }

    fn plain(&mut self, text: &str) -> String {
        let mut text = text.replace(&self.base, "ORIGIN");
        for found in self.file.find_iter(&text) {
            let name = &text[found.range()];
            if !self.files.iter().any(|known| known == name) {
                self.files.push(name.to_owned());
            }
        }
        for (i, name) in self.files.iter().enumerate() {
            text = text.replace(name, &format!("<p{i}>"));
        }
        let text = self.time.replace_all(&text, r#""<now>""#);
        self.id.replace_all(&text, r#""id":"<id>""#)
    }
}

const BASE: &str = include_str!("../../tests/fixtures/disputes.sql");
const STATE: &str = include_str!("../../tests/fixtures/disputes-state.sql");
const CASES: [&str; 6] = [
    include_str!("../../tests/fixtures/disputes-1.jsonl"),
    include_str!("../../tests/fixtures/disputes-2.jsonl"),
    include_str!("../../tests/fixtures/disputes-3.jsonl"),
    include_str!("../../tests/fixtures/disputes-4.jsonl"),
    include_str!("../../tests/fixtures/disputes-5.jsonl"),
    include_str!("../../tests/fixtures/disputes-6.jsonl"),
];

/// `DISPUTES_DB` is `W/bin/fleetdb area-disputes-1`; it is emptied. One test at a time: the lock goes with the connection.
async fn database() -> (String, PgConnection) {
    let url = std::env::var("DISPUTES_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    run(&mut owner, "SELECT pg_advisory_lock(1)".to_owned()).await;
    (url, owner)
}

/// A session with the id of its person, as [`token`] names it.
fn signs_in(who: Uuid) -> String {
    format!(
        "INSERT INTO auth.users (id) VALUES ('{who}') ON CONFLICT DO NOTHING;
         INSERT INTO auth.sessions (id, user_id) VALUES ('{who}', '{who}') ON CONFLICT DO NOTHING"
    )
}

async fn run(owner: &mut PgConnection, sql: String) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(owner).await.unwrap();
}

/// Keeps every statement from being written until two requests have passed the checks before it. Without it, on a busy computer, the first
/// is done before the second asks, and that one is then stopped earlier.
struct Gate(Option<PgConnection>);

impl Gate {
    async fn shut(database: Option<&str>) -> Self {
        let Some(url) = database else {
            return Self(None);
        };
        let mut other = PgConnection::connect(url).await.unwrap();
        let lock = r#"BEGIN; LOCK TABLE "DisputeMessage" IN SHARE MODE"#;
        run(&mut other, lock.to_owned()).await;
        Self(Some(other))
    }

    async fn open(self) {
        let Some(mut other) = self.0 else {
            return;
        };
        for _ in 0..1000 {
            let counted = sqlx::query_scalar("SELECT coalesce(sum(count), 0)::int8 FROM rl_window");
            let counted: i64 = counted.fetch_one(&mut other).await.unwrap();
            if counted >= 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        run(&mut other, "COMMIT".to_owned()).await;
    }
}

async fn ask(cx: &Cx, step: &Step, who: Option<&str>, body: Option<&str>) -> (u16, String) {
    let (status, head, text) = send(cx, step.request(who, body)).await;
    if status == 421 {
        return (status, text);
    }
    let kind = head[header::CONTENT_TYPE].to_str().unwrap();
    assert!(kind.starts_with("application/json"));
    assert!(!head.contains_key(header::RETRY_AFTER));
    (status, text)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_calls_and_rows_as_typescript() {
    let (url, mut owner) = database().await;
    let world = Shared::default();
    let base = server(world.clone());
    let mut names = Names::new(&base);
    let with = cx(&url, &base, true);
    let without = cx(&url, &base, false);
    let (mut steps, mut handed, mut wrong) = (0, 0, Vec::new());
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let case: Case = serde_json::from_str(line).unwrap();
        // The statement and its pictures' leaving that list are one step in the database here: without the list nothing is stored.
        if case.name == "write: no clean-up list" {
            continue;
        }
        let cx = if case.nostore { &without } else { &with };
        run(&mut owner, format!("{BASE}{}", case.sql)).await;
        names.files.clear();
        *world.lock().unwrap() = World {
            fail: case.fail.clone(),
            ..World::default()
        };
        assert_eq!(case.steps.len(), case.answers.len());
        for (i, (step, recorded)) in case.steps.iter().zip(case.answers).enumerate() {
            for who in [Some(&step.who), step.both.as_ref().map(|both| &both.who)] {
                let Some(who) = who.and_then(|who| Uuid::try_parse(who.as_deref()?).ok()) else {
                    continue;
                };
                run(&mut owner, signs_in(who)).await;
            }
            if let Some([away, _]) = &case.away {
                run(&mut owner, away.clone()).await;
            }
            let (who, body) = (step.who.as_deref(), step.body.as_deref());
            let mut got = if let Some(both) = &step.both {
                let other = both.who.as_deref().or(who);
                let hold = (step.r == "write").then_some(&*url);
                let gate = Gate::shut(hold).await;
                let (one, two, ()) = tokio::join!(
                    ask(cx, step, who, body),
                    ask(cx, step, other, Some(&both.body)),
                    gate.open()
                );
                vec![one, two]
            } else {
                vec![ask(cx, step, who, body).await]
            };
            if let Some([_, back]) = &case.away {
                run(&mut owner, back.clone()).await;
            }
            got.sort_by_key(|(status, _)| *status);
            for (_, text) in &mut got {
                *text = names.plain(text);
            }
            let asks = std::mem::take(&mut world.lock().unwrap().asks);
            let asks = names.plain(&Value::Array(asks).to_string());
            let state: Vec<String> = sqlx::query_scalar(AssertSqlSafe(STATE))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            let mut state: Vec<_> = state.iter().map(|row| names.plain(row)).collect();
            // As JavaScript sorts, by UTF-16 units.
            state.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            let mut ours = Recorded {
                got,
                asks: serde_json::from_str(&asks).unwrap(),
                state,
            };
            let mut theirs = recorded;
            if let Some(own) = &step.own {
                theirs.got = vec![own.clone()];
            }
            if ours.got[0].0 == 421 {
                // Only for a private picture. Next reads the room then, and asks the storage for the links.
                assert!(
                    step.r == "room" && ours.state.iter().any(|row| row.contains(r#""disputes/"#))
                );
                assert!(ours.got[0].1.is_empty() && ours.asks.is_empty());
                theirs.got.clone_from(&ours.got);
                theirs.asks.clear();
                handed += 1;
            }
            if step.both.is_some() {
                // Which of two at once is first is chance.
                for side in [&mut ours, &mut theirs] {
                    side.asks.sort_by_key(|ask| ask[0].to_string());
                    let words = Regex::new(r"<p\d+>|p\d(?=\D)").unwrap();
                    let same = |text: &str| words.replace_all(text, "_");
                    side.got = side.got.iter().map(|(n, t)| (*n, same(t))).collect();
                    side.state = side.state.iter().map(|row| same(row)).collect();
                    let asks = side.asks.iter().map(|ask| same(&ask.to_string()).into());
                    side.asks = asks.collect();
                    side.asks.sort_by_key(Value::to_string);
                }
            }
            if ours != theirs {
                wrong.push(format!(
                    "{} {i} {}:\n{ours:?}\nnot\n{theirs:?}",
                    case.name, step.r
                ));
            }
            steps += 1;
        }
    }
    println!("{steps} answers, {handed} of them handed on");
    let first = wrong.iter().take(8).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{}\n\n{}",
        wrong.len(),
        first.join("\n\n")
    );
    assert!(steps > 350 && handed > 0);
}

/// TypeScript names no limit for a statement; here it is that of every other body. For pictures it is their own (decision 26).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_long_body() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &server(Shared::default()), true);
    run(
        &mut owner,
        BASE.to_owned() + ";" + &signs_in(P.parse().unwrap()),
    )
    .await;
    let step = |r: &str| -> Step {
        let kind = "multipart/form-data; boundary=B";
        serde_json::from_value(json!({ "r": r, "ct": kind })).unwrap()
    };
    for (r, size, status, text) in [
        ("write", JSON_BODY_CAP, 400, r#"{"error":"empty"}"#),
        (
            "write",
            JSON_BODY_CAP + 1,
            400,
            r#"{"error":"invalid_body"}"#,
        ),
        ("evidence", 76_546_048, 400, r#"{"error":"invalid_body"}"#),
        (
            "evidence",
            76_546_049,
            413,
            r#"{"error":"payload_too_large"}"#,
        ),
    ] {
        let mut request = step(r).request(Some(P), None);
        let body = [b"{}", &vec![b' '; size - 2][..]].concat();
        *request.body_mut() = Body::from(body);
        let (got, _, answer) = send(&cx, request).await;
        assert_eq!((got, &*answer), (status, text), "{r} {size}");
    }
}

/// The photo process fails at the second picture: our error, and the first is on the list of files to delete, since nobody learns its name.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_picture_without_the_photo_process() {
    let (url, mut owner) = database().await;
    let world = Shared::default();
    let cx = cx(&url, &server(world.clone()), true);
    run(
        &mut owner,
        BASE.to_owned() + ";" + &signs_in(P.parse().unwrap()),
    )
    .await;
    let step: Step =
        serde_json::from_value(json!({ "r": "evidence", "ct": "multipart/form-data; boundary=B" }))
            .unwrap();
    let part = |bytes: &str| {
        format!(
            "--B\r\ncontent-disposition: form-data; name=\"files\"; filename=\"1\"\r\ncontent-type: image/png\r\n\r\n{bytes}\r\n"
        )
    };
    let body = part("good") + &part("GONE") + "--B--\r\n";
    let (status, _, text) = send(&cx, step.request(Some(P), Some(&body))).await;
    assert_eq!((status, &*text), (500, r#"{"error":"internal_error"}"#));
    let count = |table: &str| AssertSqlSafe(format!(r#"SELECT count(*) FROM "{table}""#));
    let stones: i64 = sqlx::query_scalar(count("StorageTombstone"))
        .fetch_one(&mut owner)
        .await
        .unwrap();
    assert_eq!((stones, world.lock().unwrap().uploads), (1, 1));
}

/// The visitor leaves while the statement waits for a lock; it is kept all the same, and the other side is told.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &server(Shared::default()), true);
    run(
        &mut owner,
        BASE.to_owned() + ";" + &signs_in(P.parse().unwrap()),
    )
    .await;
    let mut other = PgConnection::connect(&url).await.unwrap();
    run(
        &mut other,
        r#"BEGIN; LOCK TABLE "DisputeMessage" IN SHARE MODE"#.to_owned(),
    )
    .await;
    let step: Step = serde_json::from_value(json!({ "r": "write" })).unwrap();
    let gone = send(&cx, step.request(Some(P), Some(r#"{"body":"x"}"#)));
    let gone = tokio::time::timeout(std::time::Duration::from_millis(700), gone).await;
    assert!(gone.is_err());
    run(&mut other, "COMMIT".to_owned()).await;
    let mut told = 0_i64;
    for _ in 0..200 {
        told = sqlx::query_scalar(r#"SELECT count(*) FROM "Notification""#)
            .fetch_one(&mut owner)
            .await
            .unwrap();
        if told > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(told, 1);
}
