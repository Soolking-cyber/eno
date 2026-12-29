//! The ten route files of the unit against what TypeScript answered and left in the tables (`oracle/db.ts`). There the caller was a
//! stand-in; here a token carries the same account, and an auth server on this machine takes it. The storage and Claude are on it too.
//!
//! Not beside the code: there the saves of `publish.rs` run with stand-ins of its own tests.
//!
//! `AREA_TEACHERS_1_DB="$(fleetdb area-teachers-1)"`: a throwaway database with the site's tables.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{
    Db, DbConfig, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::{Fetch, storage::Storage};
use eno_guard::ClientIp;
use js_compat::{base64, json::mend_surrogates};
use regress::Regex;
use serde::Deserialize;
use serde_json::{Map, Value, json};

#[path = "../src/test_people.rs"]
mod test_people;

use eno_teachers::routes::{
    contact, cv, dm_quota, me_bio_rewrite, me_check_in, me_cover, me_cover_zalo, me_cv, me_draft,
    me_identity_mark,
};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const IDS: &str = "00000000-0000-4000-8000-0000000000";
const ALL: [(&str, &str); 10] = [
    ("contact", "GET, HEAD, OPTIONS"),
    ("cv", "GET, HEAD, OPTIONS"),
    ("dm-quota", "GET, HEAD, OPTIONS"),
    ("me/bio-rewrite", "OPTIONS, POST"),
    ("me/check-in", "GET, HEAD, OPTIONS, POST"),
    ("me/cover", "OPTIONS, PATCH"),
    ("me/cover-zalo", "GET, HEAD, OPTIONS, PUT"),
    ("me/cv", "DELETE, OPTIONS, POST"),
    ("me/draft", "DELETE, GET, HEAD, OPTIONS, PUT"),
    ("me/identity-mark", "OPTIONS, PUT"),
];

fn sub(n: u8) -> String {
    format!("{IDS}{n:02}")
}

/// What the servers next door are told to do and what they saw.
#[derive(Default)]
struct Neighbours {
    /// Claude's answers, the last one again and again.
    model: Vec<Value>,
    asked: usize,
    /// The storage fails.
    down: bool,
    files: Vec<String>,
    purged: Vec<String>,
}

type Shared = Arc<Mutex<Neighbours>>;

/// Sign-in, the storage, Claude and Next's page refresh on this machine.
fn neighbours(shared: Shared) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, mut got) = (stream.unwrap(), Vec::new());
            let (mut head, mut size) = (None, 0);
            let (head, body) = loop {
                let mut some = [0; 65536];
                let n = stream.read(&mut some).unwrap();
                got.extend_from_slice(&some[..n]);
                if head.is_none()
                    && let Some(at) = got.windows(4).position(|four| four == b"\r\n\r\n")
                {
                    let text = String::from_utf8_lossy(&got[..at]).into_owned();
                    size = named(&text, "content-length").map_or(0, |size| size.parse().unwrap());
                    head = Some((text, at + 4));
                }
                if let Some((text, at)) = &head
                    && got.len() >= at + size
                {
                    break (text.clone(), got.split_off(*at));
                }
                assert!(n > 0, "a cut request");
            };
            let (status, answer) = answer(&shared, &head, &body);
            let answer = answer.to_string();
            let size = answer.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n"
            );
            stream.write_all((head + &answer).as_bytes()).unwrap();
        }
    });
    base
}

fn named<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = head.lines().filter_map(|line| line.split_once(": "));
    lines
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map(|(_, value)| value)
}

fn answer(shared: &Shared, head: &str, body: &[u8]) -> (u16, Value) {
    let mut shared = shared.lock().unwrap();
    let mut words = head.split(' ');
    let (method, path) = (words.next().unwrap(), words.next().unwrap());
    if path.starts_with("/auth/v1/user") {
        let token = named(head, "authorization").unwrap();
        let claims = base64::decode_lenient(token.split('.').nth(1).unwrap());
        let claims: Value = serde_json::from_slice(&claims).unwrap();
        return (200, json!({ "id": claims["sub"] }));
    }
    if path == "/api/internal/purge" {
        let asked: Value = serde_json::from_slice(body).unwrap();
        let paths = asked["paths"].as_array().unwrap().iter();
        let paths = paths.map(|path| path.as_str().unwrap().to_owned());
        shared.purged.extend(paths);
        return (200, json!({}));
    }
    if path == "/v1/messages" {
        let last = shared.model.len().checked_sub(1);
        let say = last.map(|last| shared.model[shared.asked.min(last)].clone());
        shared.asked += 1;
        let say = say.unwrap_or(json!({ "status": 500 }));
        if let Some(status) = say["status"].as_u64() {
            let error =
                json!({ "type": "error", "error": { "type": "api_error", "message": "x" } });
            return (u16::try_from(status).unwrap(), error);
        }
        let text = say["raw"].as_str().map(str::to_owned);
        let text = text.unwrap_or_else(|| json!({ "bio": say["bio"] }).to_string());
        let stop = say["stop"].as_str().unwrap_or("end_turn");
        let message = json!({
            "id": "m", "type": "message", "role": "assistant", "model": "c", "content": [{ "type": "text", "text": text }],
            "stop_reason": stop, "stop_sequence": null, "usage": { "input_tokens": 1, "output_tokens": 1 },
        });
        return (200, message);
    }
    if shared.down || path.contains("broken") {
        let error = json!({ "statusCode": "500", "error": "Internal", "message": "x" });
        return (500, error);
    }
    if path.contains("/object/sign/") {
        let signed = path.replace("/storage/v1", "") + "?token=t";
        return (200, json!({ "signedURL": signed }));
    }
    let said = |name| named(head, name).unwrap_or("null");
    let file = format!(
        "{method} {path} {} {} {} {}",
        said("content-type"),
        said("cache-control"),
        said("x-upsert"),
        body.len()
    );
    shared.files.push(file);
    (200, json!({ "Key": path, "Id": "i" }))
}

fn cx(database: &str, base: &str, signs_in: bool) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let mut set = vec![
        ("IDENTITY_HASH_PEPPER", "test-pepper"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ];
    if signs_in {
        set.push(("NEXT_PUBLIC_SUPABASE_URL", base));
        set.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
        set.push(("ANTHROPIC_API_KEY", "test-key"));
        set.push(("ANTHROPIC_BASE_URL", base));
    }
    let set = set
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(base, &"s".repeat(32)).unwrap(),
        storage: Some(Storage::new(base, Some(base), "a-login-for-files").unwrap()),
        config: Arc::new(Config::new(set)),
    }
}

fn app(cx: &Cx) -> Router {
    let all = contact::routes()
        .merge(cv::routes())
        .merge(dm_quota::routes())
        .merge(me_bio_rewrite::routes())
        .merge(me_check_in::routes())
        .merge(me_cover::routes())
        .merge(me_cover_zalo::routes())
        .merge(me_cv::routes())
        .merge(me_draft::routes())
        .merge(me_identity_mark::routes());
    all.with_state(cx.clone())
}

/// Made here, so that no file holds text in the shape of a token.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub });
    let head = json!({ "alg": "HS256" });
    format!("{}.{}.{}", part(head), part(claims), part(json!("s")))
}

fn request(method: Method, target: &str, sub: Option<&str>, body: impl Into<Body>) -> Request {
    let request = Request::builder()
        .method(method)
        .uri(format!("/api/teachers/{target}"));
    let request = match sub {
        Some(sub) => request.header(header::AUTHORIZATION, format!("Bearer {}", token(sub))),
        None => request,
    };
    let mut request = request.body(body.into()).unwrap();
    let ip = ClientIp("203.0.113.7".into());
    request.extensions_mut().insert(ip);
    request
}

async fn send(app: &Router, request: Request) -> (u16, HeaderMap, String) {
    let answer = Handler::call(any_service(app.clone()), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn only_what_typescript_exports() {
    let app = app(&cx(NOWHERE, "http://127.0.0.1:1", false));
    for (route, allowed) in ALL {
        let asked = request(Method::OPTIONS, route, None, Body::empty());
        let (status, head, _) = send(&app, asked).await;
        let allow = head[header::ALLOW].to_str().unwrap();
        assert_eq!((status, allow), (204, allowed), "{route}");
        for method in [
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ] {
            let known = allowed.contains(method.as_str());
            let asked = request(method.clone(), route, None, Body::empty());
            let (status, _, body) = send(&app, asked).await;
            // Known ones: without sign-in settings `createSupabaseServer()` throws, and `getCurrentProfileId()` catches that.
            let expected = match (known, route) {
                (false, _) => (405, ""),
                (true, "dm-quota") => (401, r#"{"error":"auth_required"}"#),
                (true, _) => (500, r#"{"error":"internal_error"}"#),
            };
            assert_eq!((status, body.as_str()), expected, "{method} {route}");
        }
    }
}

// ---- With a database

#[derive(Deserialize)]
struct Recorded {
    state: String,
    /// A mark in a target or a body, and the question that says what stands there.
    hold: Vec<(String, String)>,
    sql: Vec<String>,
}

#[derive(Deserialize)]
struct Step {
    /// Places in the list of the head.
    sql: Vec<usize>,
    call: String,
    sub: Option<u8>,
    #[serde(default)]
    target: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    latin1: bool,
    ip: Option<String>,
    #[serde(default)]
    headers: Map<String, Value>,
    model: Option<Vec<Value>>,
    #[serde(default)]
    down: bool,
    got: Got,
}

#[derive(Deserialize)]
struct Got {
    status: u16,
    text: String,
    cache: Option<String>,
    retry: bool,
    location: Option<String>,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    purged: Vec<String>,
    asked: Option<usize>,
    /// The tables the step changed; null for one that is empty now.
    #[serde(default)]
    state: Map<String, Value>,
}

/// The tests with the database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn database() -> String {
    let url = std::env::var("AREA_TEACHERS_1_DB").unwrap();
    let mine = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(mine, "not a throwaway database");
    url
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let done = sqlx::query(AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await;
    done.unwrap();
}

/// As `steady` of the oracle: the ids made in a run are one word, and so is every instant after 2020.
fn steady(text: &str) -> String {
    let uuid = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
    let instant = r"20(2[1-9]|[3-9]\d)-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z";
    let text = text.replace(IDS, "#");
    let text = Regex::new(uuid).unwrap().replace_all(&text, "UUID");
    Regex::new(instant).unwrap().replace_all(&text, "NOW")
}

struct World {
    app: Router,
    base: String,
    shared: Shared,
    admin: PgConnection,
}

impl World {
    async fn new() -> Self {
        let url = database();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        test_people::all_signed_in(&mut admin).await;
        let shared = Shared::default();
        let base = neighbours(Arc::clone(&shared));
        Self {
            app: app(&cx(&url, &base, true)),
            base,
            shared,
            admin,
        }
    }

    async fn state(&mut self, state: &str) -> Map<String, Value> {
        let text: String = sqlx::query_scalar(AssertSqlSafe(state.to_owned()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        let rows: Map<String, Value> = serde_json::from_str(&steady(&text)).unwrap();
        rows.into_iter()
            .filter(|(_, rows)| !rows.is_null())
            .collect()
    }

    async fn fill(&mut self, hold: &[(String, String)], text: &str) -> String {
        let mut text = text.to_owned();
        for (mark, question) in hold {
            if text.contains(mark) {
                let held: Option<Option<String>> =
                    sqlx::query_scalar(AssertSqlSafe(question.clone()))
                        .fetch_optional(&mut self.admin)
                        .await
                        .unwrap();
                text = text.replace(mark, held.flatten().as_deref().unwrap_or("none"));
            }
        }
        while let Some((before, rest)) = text.split_once("{PAD:") {
            let (count, after) = rest.split_once('}').unwrap();
            let many = "y".repeat(count.parse().unwrap());
            text = format!("{before}{many}{after}");
        }
        text
    }

    /// The request of the step. The neighbours answer as it says.
    async fn asked(&mut self, hold: &[(String, String)], step: &Step) -> Request {
        let (method, route) = step.call.split_once(' ').unwrap();
        let target = self.fill(hold, &step.target).await;
        let body = self.fill(hold, &step.body).await;
        let body = if step.latin1 {
            let bytes = body.chars().map(|c| u8::try_from(c).unwrap());
            bytes.collect::<Vec<u8>>()
        } else {
            body.into_bytes()
        };
        *self.shared.lock().unwrap() = Neighbours {
            model: step.model.clone().unwrap_or_default(),
            down: step.down,
            ..Neighbours::default()
        };
        let sub = step.sub.map(sub);
        let target = format!("{route}{target}");
        let mut request = request(method.parse().unwrap(), &target, sub.as_deref(), body);
        for (name, value) in &step.headers {
            let name: header::HeaderName = name.parse().unwrap();
            let value = value.as_str().unwrap().parse().unwrap();
            request.headers_mut().insert(name, value);
        }
        if let Some(ip) = &step.ip {
            let ip = ClientIp(ip.as_str().into());
            request.extensions_mut().insert(ip);
        }
        request
    }

    async fn call(&mut self, hold: &[(String, String)], step: &Step) {
        let what = format!("{} {} {:?} {}", step.call, step.target, step.sub, step.body);
        let what: String = what.chars().take(400).collect();
        let request = self.asked(hold, step).await;
        let (status, head, text) = send(&self.app, request).await;
        let mut text = steady(&text).replace(&self.base, "{HOST}");
        if step.got.retry {
            let (kept, _) = text.rsplit_once(':').unwrap();
            text = format!("{kept}:N}}");
        }
        // A body over the limit of this service (`eno_guard`), which TypeScript reads and then refuses too.
        let large = step.body.contains("{PAD:") || step.headers.contains_key("content-length");
        if status == 413 && large && (400..500).contains(&step.got.status) {
            std::mem::take(&mut *self.shared.lock().unwrap());
            return;
        }
        assert_eq!((status, &text), (step.got.status, &step.got.text), "{what}");
        let said = |name| {
            let value = head
                .get(name)
                .map(|v: &header::HeaderValue| v.to_str().unwrap());
            value.map(|value| value.replace(&self.base, "{HOST}"))
        };
        assert_eq!(said(header::CACHE_CONTROL), step.got.cache, "{what}");
        assert_eq!(said(header::LOCATION), step.got.location, "{what}");
        assert_eq!(head.contains_key(header::RETRY_AFTER), step.got.retry);
        if status != 302 {
            assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
        }
        // The pages may be refreshed after the answer.
        for _ in 0..60 {
            if self.shared.lock().unwrap().purged.len() >= step.got.purged.len() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let seen = std::mem::take(&mut *self.shared.lock().unwrap());
        // Next is also shown the sessions of who signed in.
        let files = seen.files.iter().map(|file| steady(file));
        let files: Vec<String> = files
            .filter(|file| !file.contains(" /api/internal/session "))
            .collect();
        assert_eq!(files, step.got.files, "{what}");
        assert_eq!(seen.purged, step.got.purged, "{what}");
        assert_eq!(seen.asked, step.got.asked.unwrap_or(0), "{what}");
    }
}

async fn replay(world: &mut World, recorded: &str) -> usize {
    let seat = STORE_REVIEW_SEAT_EMAILS[2];
    let mut lines = recorded.lines();
    let head: Recorded = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (mut steps, mut state) = (0, Map::new());
    for line in lines {
        let step: Step = serde_json::from_str(&mend_surrogates(line)).unwrap();
        for sql in &step.sql {
            // New rows: what the recording says of the tables starts at nothing.
            if head.sql[*sql].starts_with("TRUNCATE \"Profile\"") {
                state.clear();
            }
            let sql = head.sql[*sql].replace("{SEAT!}", &seat.to_uppercase());
            run(&mut world.admin, &sql.replace("{SEAT}", seat)).await;
        }
        world.call(&head.hold, &step).await;
        for (table, rows) in &step.got.state {
            if rows.is_null() {
                state.remove(table);
            } else {
                state.insert(table.clone(), rows.clone());
            }
        }
        let got = world.state(&head.state).await;
        let what: String = step.body.chars().take(300).collect();
        assert_eq!(
            Value::Object(got),
            Value::Object(state.clone()),
            "{} {} {what}",
            step.call,
            step.target
        );
        steps += 1;
    }
    steps
}

macro_rules! recorded {
    ($($test:ident $file:literal $least:literal $why:literal,)*) => {$(
        #[tokio::test]
        #[ignore = $why]
        async fn $test() {
            let _turn = ONE_AT_A_TIME.lock().await;
            let file = include_str!(concat!("fixtures/area-teachers-1-db-", $file, ".jsonl"));
            let steps = replay(&mut World::new().await, file).await;
            assert!(steps >= $least, "{steps}");
        }
    )*};
}

recorded! {
    a_school_reads_contact_and_cv "read" 110 "needs a throwaway database",
    how_many_teachers_are_left "quota" 70 "needs a throwaway database",
    the_weekly_check_in "check-in" 38 "needs a throwaway database",
    zalo_for_urgent_cover "zalo" 60 "needs a throwaway database",
    the_own_cv "cv" 50 "needs a throwaway database",
    the_draft "draft" 55 "needs a throwaway database",
    improve_with_ai_part_1 "bio-1" 15 "needs a throwaway database",
    improve_with_ai_part_2 "bio-2" 14 "needs a throwaway database",
    improve_with_ai_part_3 "bio-3" 15 "needs a throwaway database",
    cover_and_the_mark "saves" 35 "needs a throwaway database",
}

/// A NUL, which Postgres takes in no text, names nothing (DECISIONS-2 27).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_nul_names_nothing() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let file = include_str!("fixtures/area-teachers-1-db-read.jsonl");
    let head: Recorded = serde_json::from_str(file.lines().next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(file.lines().nth(1).unwrap()).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    let (school, none) = (sub(1), r#"{"error":"not_found"}"#);
    for route in ["contact", "cv"] {
        let target = format!("{route}?conversationId=c1%00");
        let asked = request(Method::GET, &target, Some(&school), "");
        let (status, _, text) = send(&world.app, asked).await;
        assert_eq!((status, text.as_str()), (404, none));
    }
    let asked = request(Method::GET, "dm-quota?listingId=l1%00", Some(&school), "");
    let (status, _, text) = send(&world.app, asked).await;
    assert!(
        status == 200 && text.ends_with(r#""hasThread":false,"threadId":null}"#),
        "{text}"
    );
}

/// The visitor leaves while the storage is still writing: the file gets its row all the same, and its note goes.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_cv_is_kept_when_the_visitor_leaves() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let file = include_str!("fixtures/area-teachers-1-db-cv.jsonl");
    let head: Recorded = serde_json::from_str(file.lines().next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(file.lines().nth(1).unwrap()).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    let body = first.body.clone().into_bytes();
    let mut asked = request(Method::POST, "me/cv", Some(&sub(2)), body);
    let kind = "multipart/form-data; boundary=x".parse().unwrap();
    asked.headers_mut().insert(header::CONTENT_TYPE, kind);
    let noted = r#"SELECT count(*) FROM "StorageTombstone" WHERE reason = 'teacher_cv_pending'"#;
    let count = async |admin: &mut PgConnection, sql: &'static str| -> i64 {
        sqlx::query_scalar(sql).fetch_one(admin).await.unwrap()
    };
    let app = world.app.clone();
    let shared = Arc::clone(&world.shared);
    // The storage waits as long as this is held. The sign-in passes it too, so it is taken once the note is there.
    let visitor = tokio::spawn(async move { send(&app, asked).await });
    let held = loop {
        if count(&mut world.admin, noted).await > 0 {
            break shared.lock().unwrap();
        }
        assert!(!visitor.is_finished(), "too fast to leave");
    };
    visitor.abort();
    drop(held);
    let kept = r#"SELECT count(*) FROM "TeacherPrivate" WHERE "cvFileName" = 'cv.pdf'"#;
    for _ in 0..100 {
        if count(&mut world.admin, kept).await == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(count(&mut world.admin, kept).await, 1);
    assert_eq!(count(&mut world.admin, noted).await, 0);
}

/// The first step of the recording, asked for while somebody else writes the compliance log.
struct WhileTheLogIsHeld {
    world: World,
    head: Recorded,
    step: Step,
    other: PgConnection,
}

impl WhileTheLogIsHeld {
    async fn new() -> Self {
        let mut world = World::new().await;
        let file = include_str!("fixtures/area-teachers-1-db-bio-1.jsonl");
        let mut lines = file.lines();
        let head: Recorded = serde_json::from_str(lines.next().unwrap()).unwrap();
        let step: Step = serde_json::from_str(lines.next().unwrap()).unwrap();
        for sql in &step.sql {
            run(&mut world.admin, &head.sql[*sql]).await;
        }
        let mut other = PgConnection::connect(&database()).await.unwrap();
        run(&mut other, "BEGIN").await;
        let log = "SELECT pg_advisory_xact_lock(hashtext('compliance_audit'))";
        run(&mut other, log).await;
        Self {
            world,
            head,
            step,
            other,
        }
    }

    async fn asked(&mut self) -> Request {
        self.world.asked(&self.head.hold, &self.step).await
    }

    /// Until a request waits for the log.
    async fn waited_for(&mut self) {
        let waits = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'";
        let mut tries = 0..500;
        loop {
            let query = sqlx::query_scalar::<_, i64>(waits);
            if query.fetch_one(&mut self.world.admin).await.unwrap() > 0 {
                return;
            }
            assert!(tries.next().is_some(), "nobody waits for the log");
        }
    }

    /// The rows of one whole rewrite are there, and nothing else.
    async fn one_rewrite(mut self) {
        let mut got = Map::new();
        for _ in 0..100 {
            got = self.world.state(&self.head.state).await;
            if got == self.step.got.state {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(got, self.step.got.state);
        assert_eq!(self.world.shared.lock().unwrap().asked, 1);
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_rewrite_is_recorded_when_the_visitor_leaves() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut held = WhileTheLogIsHeld::new().await;
    let (app, request) = (held.world.app.clone(), held.asked().await);
    let visitor = tokio::spawn(async move { send(&app, request).await });
    held.waited_for().await;
    visitor.abort();
    assert!(visitor.await.unwrap_err().is_cancelled());
    run(&mut held.other, "COMMIT").await;
    held.one_rewrite().await;
}

/// The second one costs nothing.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn two_rewrites_at_once() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut held = WhileTheLogIsHeld::new().await;
    let (app, request) = (held.world.app.clone(), held.asked().await);
    let first = tokio::spawn(async move { send(&app, request).await });
    held.waited_for().await;
    let second = held.asked().await;
    let (status, _, text) = send(&held.world.app, second).await;
    assert_eq!(
        (status, text.as_str()),
        (429, r#"{"error":"rate_limited"}"#)
    );
    run(&mut held.other, "COMMIT").await;
    let (status, _, text) = first.await.unwrap();
    assert_eq!((status, &text), (200, &held.step.got.text));
    held.one_rewrite().await;
}

/// Without the record of the consent nothing leaves.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_log_is_waited_for_a_second() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut held = WhileTheLogIsHeld::new().await;
    let request = held.asked().await;
    let started = std::time::Instant::now();
    let (status, _, text) = send(&held.world.app, request).await;
    assert_eq!(
        (status, text.as_str()),
        (503, r#"{"error":"ai_unavailable"}"#)
    );
    let took = started.elapsed().as_millis();
    assert!((1000..5000).contains(&took), "{took}");
    assert_eq!(held.world.shared.lock().unwrap().asked, 0);
}
