//! The four route files of the unit, `search_visibility.rs` and the consent record against what TypeScript answered and left in the
//! tables (`oracle/db.ts`). There the caller was a stand-in; here a token carries the same account and an auth server on this machine
//! takes it.
//!
//! `AREA_TEACHERS_3_DB="$(fleetdb area-teachers-3)"`: a throwaway database with the site's tables. `AREA_TEACHERS_3_FULL`: the folder with
//! the whole recordings, unpacked.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderMap, Method},
    routing::any_service,
};
use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_bridge::Bridge;
use eno_core::{cx::Config, tiktok_consent_record::consent_record_names_tiktok};
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::{Fetch, storage::Storage};
use js_compat::{base64, json::mend_surrogates};
use serde::Deserialize;
use serde_json::json;

use super::*;
use crate::routes::{video_request, video_share, zalo};
use crate::search_visibility::set_teacher_search_hidden;
use crate::test_people::{all_signed_in, own};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const IDS: &str = "00000000-0000-4000-8000-0000000000";
const ALL: [(&str, &str); 4] = [
    ("video-request", "OPTIONS, POST"),
    ("video-share", "GET, HEAD, OPTIONS, POST"),
    ("video", "GET, HEAD, OPTIONS"),
    ("zalo", "GET, HEAD, OPTIONS, POST"),
];

fn uid(n: u8) -> Uuid {
    Uuid::parse_str(&format!("{IDS}{n:02}")).unwrap()
}

/// Sign-in, the storage and Next's page refresh on this machine. `purged` gets what Next is asked to refresh.
fn neighbours(purged: Arc<Mutex<Vec<String>>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, mut got) = (stream.unwrap(), Vec::new());
            let (head, body) = loop {
                let mut some = [0; 4096];
                let n = stream.read(&mut some).unwrap();
                got.extend_from_slice(&some[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                let whole = text.split_once("\r\n\r\n").filter(|(head, body)| {
                    let head = head.to_lowercase();
                    let size = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "));
                    body.len() >= size.map_or(0, |size| size.parse().unwrap())
                });
                if let Some((head, body)) = whole {
                    break (head.to_owned(), body.to_owned());
                }
                assert!(n > 0, "{text}");
            };
            let path = head.split(' ').nth(1).unwrap();
            let (status, answer) = if path.starts_with("/auth/v1/user") {
                let token = head.lines().find_map(|line| {
                    let (name, value) = line.split_once(": ")?;
                    let name = name.eq_ignore_ascii_case("authorization");
                    name.then(|| value.strip_prefix("Bearer "))?
                });
                let claims = token.unwrap().split('.').nth(1).unwrap();
                let claims = base64::decode_lenient(claims);
                let claims: Value = serde_json::from_slice(&claims).unwrap();
                (200, json!({ "id": claims["sub"] }))
            } else if path == "/api/internal/purge" {
                purged.lock().unwrap().push(body);
                (200, json!({}))
            } else if path.contains("broken") {
                (
                    500,
                    json!({ "statusCode": "500", "error": "Internal", "message": "x" }),
                )
            } else {
                let signed = path.replace("/storage/v1", "") + "?token=t";
                (200, json!({ "signedURL": signed }))
            };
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

fn cx(database: &str, base: &str, signs_in: bool) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let mut set = vec![
        ("IDENTITY_HASH_PEPPER", "test-pepper"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
    ];
    if signs_in {
        set.push(("NEXT_PUBLIC_SUPABASE_URL", base));
        set.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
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
    let all = routes()
        .merge(video_request::routes())
        .merge(video_share::routes())
        .merge(zalo::routes());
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
    let body = to_bytes(body, 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn only_what_typescript_exports() {
    let app = app(&cx(NOWHERE, "http://127.0.0.1:1", false));
    for (route, allowed) in ALL {
        let asked = request(Method::OPTIONS, route, None, Body::empty());
        let (status, head, _) = send(&app, asked).await;
        assert_eq!(
            (status, head[header::ALLOW].to_str().unwrap()),
            (204, allowed)
        );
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
                (true, "zalo") => (401, r#"{"error":"auth_required"}"#),
                (true, _) => (500, r#"{"error":"internal_error"}"#),
            };
            assert_eq!((status, body.as_str()), expected, "{method} {route}");
        }
    }
}

/// The log goes to the process's own stderr, so the two tests beside this one run again in a process of their own.
#[test]
fn a_500_is_logged_as_the_typescript_logs_it() {
    let mut log = String::new();
    for name in ["only_what_typescript_exports", "without_a_database"] {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                &format!("routes::video::tests::{name}"),
                "--exact",
                "--nocapture",
            ])
            .output()
            .unwrap();
        assert!(child.status.success());
        log += &String::from_utf8(child.stderr).unwrap();
    }
    let mut got: Vec<_> = log
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["op"] == "route.unhandled")
        .map(|line| {
            assert_eq!(line["severity"], "ERROR");
            let kind = line["@type"].as_str().unwrap();
            assert!(kind.ends_with(".ReportedErrorEvent"));
            let part = |name: &str| line[name].as_str().unwrap().to_owned();
            let path = part("path").replace("/api/teachers/", "");
            format!("{} {path}: {}", part("method"), part("message"))
        })
        .collect();
    got.sort();
    // Without sign-in settings `getCurrentProfileId()` only answers null: no line for zalo.
    assert_eq!(
        got,
        [
            "GET video-share: no sign-in with these settings",
            "GET video: database error: Connection",
            "GET video: no sign-in with these settings",
            "GET zalo: database error: Connection",
            "POST video-request: no sign-in with these settings",
            "POST video-share: no sign-in with these settings",
        ]
    );
}

/// The strict limits refuse when nobody can count, before anything is read. The others pass, and the question then fails.
#[tokio::test]
async fn without_a_database() {
    let base = neighbours(Arc::default());
    let app = app(&cx(NOWHERE, &base, true));
    let me = uid(1).to_string();
    let failed = r#"{"error":"internal_error"}"#;
    for (method, target, status, text) in [
        (Method::GET, "video?conversationId=c1", 500, failed),
        (
            Method::POST,
            "zalo",
            429,
            r#"{"error":"rate_limited","retryAfterSeconds":3600}"#,
        ),
        (Method::GET, "zalo?listingId=l1", 500, failed),
        (Method::GET, "zalo", 400, r#"{"error":"bad_request"}"#),
        // The second `?` belongs to the name.
        (
            Method::GET,
            "zalo??listingId=l1",
            400,
            r#"{"error":"bad_request"}"#,
        ),
    ] {
        let (got, head, body) = send(&app, request(method, target, Some(&me), "x")).await;
        assert_eq!((got, body.as_str()), (status, text), "{target}");
        assert_eq!(head.contains_key(header::RETRY_AFTER), status == 429);
        assert!(!head.contains_key(header::CACHE_CONTROL));
    }
    // The auth server gives every account a UUID; a session with anything else is none.
    for sub in ["user-1", ""] {
        let nobody = request(Method::GET, "zalo?listingId=l1", Some(sub), "");
        assert_eq!(send(&app, nobody).await.0, 401);
    }
}

// ---- With a database

#[derive(Deserialize)]
struct Head {
    state: String,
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
    ip: Option<String>,
    cookie: Option<String>,
    got: Got,
}

#[derive(Deserialize)]
struct Got {
    #[serde(default)]
    status: u16,
    #[serde(default)]
    text: String,
    cache: Option<String>,
    #[serde(default)]
    retry: bool,
    #[serde(default)]
    answer: Value,
    #[serde(default)]
    purged: Vec<String>,
    /// Left out where the step changed nothing.
    state: Option<Value>,
}

const RECORDED: [&str; 5] = [
    include_str!("../../tests/fixtures/area-teachers-3-db-ask.jsonl"),
    include_str!("../../tests/fixtures/area-teachers-3-db-share.jsonl"),
    include_str!("../../tests/fixtures/area-teachers-3-db-watch.jsonl"),
    include_str!("../../tests/fixtures/area-teachers-3-db-zalo.jsonl"),
    include_str!("../../tests/fixtures/area-teachers-3-db-other.jsonl"),
];

/// The tests with the database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn database() -> String {
    let url = std::env::var("AREA_TEACHERS_3_DB").unwrap();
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

/// The tables as `state` of the oracle writes them.
async fn rows(admin: &mut PgConnection, state: &str) -> Value {
    let text: String = sqlx::query_scalar(AssertSqlSafe(state.to_owned()))
        .fetch_one(admin)
        .await
        .unwrap();
    let mut value: Value = serde_json::from_str(&text.replace(IDS, "#")).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .retain(|_, rows| !rows.is_null());
    value
}

/// The seconds of a refusal and the end of the day go on while this runs.
fn steady(text: &str, retry: bool, base: &str) -> String {
    let mut text = text.replace(base, "{HOST}");
    if retry {
        let (kept, _) = text.rsplit_once(':').unwrap();
        text = format!("{kept}:N}}");
    }
    if let Some((before, after)) = text.split_once(r#""resetAt":""#) {
        let (_, after) = after.split_once('"').unwrap();
        text = format!(r#"{before}"resetAt":"RESET"{after}"#);
    }
    text
}

struct World {
    cx: Cx,
    app: Router,
    base: String,
    purged: Arc<Mutex<Vec<String>>>,
    admin: PgConnection,
}

impl World {
    async fn new() -> Self {
        let url = database();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        all_signed_in(&mut admin).await;
        let purged = Arc::default();
        let base = neighbours(Arc::clone(&purged));
        let cx = cx(&url, &base, true);
        Self {
            app: app(&cx),
            cx,
            base,
            purged,
            admin,
        }
    }

    async fn call(&self, step: &Step) {
        let what = format!("{} {} {:?} {}", step.call, step.target, step.sub, step.body);
        let what: String = what.chars().take(300).collect();
        let Some((method, route)) = step.call.split_once(' ') else {
            return self.function(step).await;
        };
        // What follows a `#` never leaves a browser.
        let target = step.target.split('#').next().unwrap();
        let sub = step.sub.map(|n| uid(n).to_string());
        let method = method.parse().unwrap();
        let target = format!("{route}{target}");
        let mut request = request(method, &target, sub.as_deref(), step.body.clone());
        if let Some(ip) = &step.ip {
            request
                .extensions_mut()
                .insert(ClientIp(ip.as_str().into()));
        }
        let (status, head, text) = send(&self.app, request).await;
        let text = steady(&text, step.got.retry, &self.base);
        assert_eq!((status, &text), (step.got.status, &step.got.text), "{what}");
        let cache = head.get(header::CACHE_CONTROL).map(|v| v.to_str().unwrap());
        assert_eq!(cache, step.got.cache.as_deref(), "{what}");
        assert_eq!(head.contains_key(header::RETRY_AFTER), step.got.retry);
        assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
    }

    async fn function(&self, step: &Step) {
        if step.call == "consent" {
            let mut headers = HeaderMap::new();
            if let Some(cookie) = step.cookie.as_deref().filter(|c| !c.is_empty()) {
                let cookie = HeaderValue::from_bytes(cookie.as_bytes()).unwrap();
                headers.insert(header::COOKIE, cookie);
            }
            let got = consent_record_names_tiktok(&self.cx.db, &headers).await;
            assert_eq!(got.unwrap(), step.got.answer, "{:?}", step.cookie);
            return;
        }
        let (me, hidden) = (uid(step.sub.unwrap()), step.call == "hide");
        let got = set_teacher_search_hidden(&self.cx, me, hidden)
            .await
            .unwrap();
        let got = got.map_or(Value::Null, |hidden| json!({ "hidden": hidden }));
        assert_eq!(got, step.got.answer, "{}", step.call);
        let purged = std::mem::take(&mut *self.purged.lock().unwrap());
        let wanted = step.got.purged.iter();
        let wanted: Vec<String> = wanted
            .map(|path| json!({ "paths": [path], "patterns": [], "tags": [] }).to_string())
            .collect();
        assert_eq!(purged, wanted);
    }
}

async fn replay(world: &mut World, recorded: &str) -> usize {
    let seat = STORE_REVIEW_SEAT_EMAILS[2];
    let mut lines = recorded.lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (mut steps, mut state) = (0, json!({}));
    for line in lines {
        let step: Step = serde_json::from_str(&mend_surrogates(line)).unwrap();
        for sql in &step.sql {
            let sql = head.sql[*sql].replace("{SEAT!}", &seat.to_uppercase());
            run(&mut world.admin, &sql.replace("{SEAT}", seat)).await;
        }
        world.call(&step).await;
        if step.call != "consent" {
            state = step.got.state.unwrap_or(state);
            // The ring comes after the answer.
            let mut got = rows(&mut world.admin, &head.state).await;
            for _ in 0..60 {
                if got == state {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
                got = rows(&mut world.admin, &head.state).await;
            }
            assert_eq!(got, state, "{} {} {}", step.call, step.target, step.body);
        }
        steps += 1;
    }
    steps
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_the_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let steps = if let Ok(folder) = std::env::var("AREA_TEACHERS_3_FULL") {
        let whole = std::fs::read_to_string(format!("{folder}/db.jsonl")).unwrap();
        replay(&mut world, &whole).await
    } else {
        let mut steps = 0;
        for recorded in RECORDED {
            steps += replay(&mut world, recorded).await;
        }
        steps
    };
    assert!(steps > 400, "{steps}");
    println!("{steps} steps");
}

/// The rows of a thread in which the school may still ask, from the recording.
async fn seed(world: &mut World) {
    let head: Head = serde_json::from_str(RECORDED[0].lines().next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(RECORDED[0].lines().nth(1).unwrap()).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
}

/// Two messages that arrive between the first look and the guard: the guard refuses, and neither the line nor the request is written.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_guard_takes_the_request_back() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    seed(&mut world).await;
    let thread = teacher_thread(&world.cx.db, own(uid(2)), "c1")
        .await
        .unwrap()
        .unwrap();
    for id in ["m1", "m2"] {
        let sql = format!(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body) VALUES ('{id}', 'c1', '{}', 'b')"#,
            uid(1)
        );
        run(&mut world.admin, &sql).await;
    }
    assert!(!video_request::send(&world.cx, &thread.convo).await.unwrap());
    let count = r#"SELECT (SELECT count(*) FROM "Message") * 10 + (SELECT count(*) FROM "TeacherVideoShare")"#;
    let count: i64 = sqlx::query_scalar(count)
        .fetch_one(&mut world.admin)
        .await
        .unwrap();
    assert_eq!(count, 20);
}

/// A NUL, which Postgres takes in no text, is refused on purpose (DECISIONS-2 27).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_nul_names_nothing() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    seed(&mut world).await;
    let (me, not_found, bad) = (
        uid(1).to_string(),
        (404, r#"{"error":"not_found"}"#),
        (400, r#"{"error":"bad_request"}"#),
    );
    for (method, target, body, expected) in [
        (Method::GET, "video?conversationId=c1%00", "", not_found),
        (Method::GET, "video-share?conversationId=%00", "", not_found),
        (
            Method::POST,
            "video-request",
            r#"{"conversationId":"c1\u0000"}"#,
            not_found,
        ),
        (
            Method::POST,
            "video-share",
            r#"{"conversationId":"\u0000","share":true}"#,
            not_found,
        ),
        (Method::GET, "zalo?listingId=l1%00", "", bad),
        (Method::POST, "zalo", r#"{"listingId":"l\u00001"}"#, bad),
    ] {
        let asked = request(method, target, Some(&me), body);
        let (status, _, text) = send(&world.app, asked).await;
        assert_eq!((status, text.as_str()), expected, "{target}");
    }
}
