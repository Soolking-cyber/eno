//! The 19 route files of the unit against what TypeScript answered and left in the tables (`oracle/db.ts`). There the caller, the picture
//! tools and the model were stand-ins; here a token carries the same account, and a server on this machine is the auth server and the model.
//!
//! `AREA_CLASSROOM_1_DB="$(fleetdb area-classroom-1)"`: a throwaway database with the site's tables. `AREA_CLASSROOM_1_FULL`: the whole
//! recording, unpacked. `AREA_CLASSROOM_1_APP_DB`: the login of the service, with `AREA_CLASSROOM_1_PARTS=8,9,…` for the files it has the
//! rights for.
#![allow(clippy::panic, clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    panic::AssertUnwindSafe,
    sync::Mutex,
    thread,
};

use axum::{
    body::{Body, Bytes, to_bytes},
    handler::Handler,
    http::{HeaderMap, Method},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::Fetch;
use eno_photos::PhotoError;
use futures_util::FutureExt;
use js_compat::{base64, json as js_json, json::mend_surrogates};
use serde::Deserialize;
use serde_json::json;

use super::*;
use crate::backgrounds_upload::{FULL, PhotoProcess, RoomPixels, Size};
use crate::persona::parse_traits;
use crate::routes::{
    avatar_persona_ai, avatar_photo, backgrounds, backgrounds_id, backgrounds_id_image, face,
    join_code, learners_id, own_voice, own_voice_recording, own_voice_sample, own_voice_tutors,
    plans, seats, seats_id, seats_id_detail, seats_id_qr, sessions_id_end,
};
use crate::session_voice::SessionVoice;

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const IDS: &str = "00000000-0000-4000-8000-0000000000";
const CODES: [&str; 2] = ["abcdefghjkmn", "pqrstuvwxyz2"];
const NO_SIGN_IN: &str = r#"{"error":"internal_error"}"#;

/// The file, its methods, its text.
const ALL: [(&str, &str, &str); 19] = [
    (
        "avatar/persona-ai",
        "OPTIONS, POST",
        include_str!("avatar_persona_ai.rs"),
    ),
    (
        "avatar/photo",
        "DELETE, OPTIONS, POST",
        include_str!("avatar_photo.rs"),
    ),
    (
        "backgrounds",
        "GET, HEAD, OPTIONS, POST",
        include_str!("backgrounds.rs"),
    ),
    (
        "backgrounds/[id]",
        "DELETE, OPTIONS",
        include_str!("backgrounds_id.rs"),
    ),
    (
        "backgrounds/[id]/image",
        "GET, HEAD, OPTIONS",
        include_str!("backgrounds_id_image.rs"),
    ),
    ("face", "GET, HEAD, OPTIONS", include_str!("face.rs")),
    (
        "join/[code]",
        "GET, HEAD, OPTIONS, POST",
        include_str!("join_code.rs"),
    ),
    (
        "learners/[id]",
        "DELETE, OPTIONS, PATCH",
        include_str!("learners_id.rs"),
    ),
    ("me", "GET, HEAD, OPTIONS", include_str!("me.rs")),
    (
        "own-voice",
        "DELETE, GET, HEAD, OPTIONS, POST",
        include_str!("own_voice.rs"),
    ),
    (
        "own-voice/recording",
        "OPTIONS, POST",
        include_str!("own_voice_recording.rs"),
    ),
    (
        "own-voice/sample",
        "GET, HEAD, OPTIONS",
        include_str!("own_voice_sample.rs"),
    ),
    (
        "own-voice/tutors",
        "OPTIONS, POST",
        include_str!("own_voice_tutors.rs"),
    ),
    ("plans", "OPTIONS, PUT", include_str!("plans.rs")),
    (
        "seats",
        "GET, HEAD, OPTIONS, POST",
        include_str!("seats.rs"),
    ),
    (
        "seats/[id]",
        "DELETE, OPTIONS, PATCH",
        include_str!("seats_id.rs"),
    ),
    (
        "seats/[id]/detail",
        "GET, HEAD, OPTIONS",
        include_str!("seats_id_detail.rs"),
    ),
    (
        "seats/[id]/qr",
        "GET, HEAD, OPTIONS",
        include_str!("seats_id_qr.rs"),
    ),
    (
        "sessions/[id]/end",
        "OPTIONS, POST",
        include_str!("sessions_id_end.rs"),
    ),
];

fn uid(n: u8) -> String {
    format!("{IDS}{n:02}")
}

/// What the model says next to the teacher's draft, and what it was asked.
#[derive(Default)]
struct Model {
    draft: Mutex<Value>,
    asked: Mutex<Vec<Value>>,
    /// The pictures of rooms it was shown.
    shown: Mutex<Vec<Vec<u8>>>,
}

/// The facts of a room, from the word in the picture.
fn seen_in(model: &Model, body: &Value) -> Option<(u16, String)> {
    let parts = body["messages"][0]["content"].as_array()?;
    let picture = parts.iter().find(|part| part["type"] == "image")?;
    let bytes = base64::decode_lenient(picture["source"]["data"].as_str()?);
    let word = String::from_utf8_lossy(&bytes).into_owned();
    model.shown.lock().unwrap().push(bytes);
    if word.ends_with("down") {
        return Some((400, String::new()));
    }
    let facts = json!({
        "anyPerson": word.ends_with("person"), "unsafe": word.ends_with("unsafe"),
        "personalDetails": word.ends_with("personal_details"),
    });
    Some((200, facts.to_string()))
}

fn answer_of(model: &Model, body: &Value) -> (u16, String) {
    if let Some(room) = seen_in(model, body) {
        return room;
    }
    let asked = body.to_string();
    // A report or an opening line may be asked for as well: nobody answers those.
    if !asked.contains("TEACHER PROFILE:") {
        return (400, String::new());
    }
    model.asked.lock().unwrap().push(body.clone());
    let draft = model.draft.lock().unwrap();
    match draft["failure"].as_str() {
        Some("model") => (400, String::new()),
        Some(_) => {
            let bad = format!("{} Call me on 0901234567.", persona());
            (
                200,
                json!({ "persona": bad, "greeting": "Hi!" }).to_string(),
            )
        }
        None => {
            let greeting = "Hi! What did you eat today?";
            (
                200,
                json!({ "persona": persona(), "greeting": greeting }).to_string(),
            )
        }
    }
}

fn persona() -> String {
    ["You are kind and calm."; 20].join(" ")
}

/// Claude's stream of events for one text.
fn events(text: &str) -> String {
    let usage = json!({ "input_tokens": 1, "output_tokens": 1 });
    let message = json!({ "id": "m", "type": "message", "role": "assistant", "content": [], "model": "m", "stop_reason": null, "usage": usage });
    let events = [
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn", "stop_sequence": null }, "usage": { "output_tokens": 9 } }),
        json!({ "type": "message_stop" }),
    ];
    let line = |event: &Value| {
        format!(
            "event: {}\ndata: {event}\n\n",
            event["type"].as_str().unwrap()
        )
    };
    events.iter().map(line).collect()
}

/// Sign-in and the model on this machine.
fn neighbours(model: Arc<Model>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, model) = (stream.unwrap(), model.clone());
            thread::spawn(move || {
                let mut got = Vec::new();
                let (head, body) = loop {
                    let mut some = [0; 4096];
                    let n = stream.read(&mut some).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&some[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let whole = text.split_once("\r\n\r\n").filter(|(head, body)| {
                        let head = head.to_lowercase();
                        let mut lines = head.lines();
                        let size = lines.find_map(|l| l.strip_prefix("content-length: "));
                        body.len() >= size.map_or(0, |size| size.parse().unwrap())
                    });
                    if let Some((head, body)) = whole {
                        break (head.to_owned(), body.to_owned());
                    }
                };
                let path = head.split(' ').nth(1).unwrap();
                let (mut status, mut kind) = (200, "application/json");
                let answer = if path.starts_with("/auth/v1/user") {
                    let token = head.lines().find_map(|line| {
                        let (name, value) = line.split_once(": ")?;
                        let name = name.eq_ignore_ascii_case("authorization");
                        name.then(|| value.strip_prefix("Bearer "))?
                    });
                    let claims = token.unwrap().split('.').nth(1).unwrap();
                    let claims = base64::decode_lenient(claims);
                    let claims: Value = serde_json::from_slice(&claims).unwrap();
                    json!({ "id": claims["sub"] }).to_string()
                } else if path == "/v1/messages" {
                    let body: Value = serde_json::from_str(&body).unwrap();
                    let (code, text) = answer_of(&model, &body);
                    status = code;
                    if status != 200 {
                        json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "no" } }).to_string()
                    } else if body["stream"] == true {
                        kind = "text/event-stream";
                        events(&text)
                    } else {
                        let usage = json!({ "input_tokens": 1, "output_tokens": 1 });
                        json!({ "content": [{ "type": "text", "text": text }], "stop_reason": "end_turn", "usage": usage }).to_string()
                    }
                } else {
                    status = 404;
                    "{}".to_owned()
                };
                let size = answer.len();
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n"
                );
                // A caller that has its answer already has hung up.
                let _ = stream.write_all((head + &answer).as_bytes());
            });
        }
    });
    base
}

/// Pictures are words here: `IMG …` is one, anything else is none.
struct Words;

type Drawn<'a> = futures_util::future::BoxFuture<'a, Result<Bytes, PhotoError>>;

fn drawn(bytes: Result<Bytes, PhotoError>) -> Drawn<'static> {
    Box::pin(async move { bytes })
}

impl RoomPixels for Words {
    fn crop(&self, photo: Bytes, _: Size) -> Drawn<'_> {
        let known = photo.starts_with(b"IMG");
        drawn(if known {
            Ok(photo)
        } else {
            Err(match &photo[..] {
                b"BUSY" => PhotoError::Unavailable("no free place".to_owned()),
                _ => PhotoError::refused("no image"),
            })
        })
    }

    fn webp(&self, crop: Bytes, size: Size, _: u8) -> Drawn<'_> {
        let name: &[u8] = if size == FULL { b"full:" } else { b"thumb:" };
        drawn(Ok([name, &crop[..]].concat().into()))
    }

    fn jpeg(&self, crop: Bytes, _: Size, _: u8) -> Drawn<'_> {
        drawn(Ok(crop))
    }
}

fn cx(database: &str, base: &str, signs_in: bool, ai: bool) -> Cx {
    cx_with(database, base, signs_in, ai, &[])
}

fn cx_with(database: &str, base: &str, signs_in: bool, ai: bool, more: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let mut set = vec![
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("ADMIN_EMAILS", "staff@example.test"),
        ("SPATIUS_API_KEY", "k"),
        ("SPATIUS_APP_ID", "app"),
        ("IDENTITY_HASH_PEPPER", "test-pepper"),
    ];
    if signs_in {
        set.push(("NEXT_PUBLIC_SUPABASE_URL", base));
        set.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    }
    if ai {
        set.push(("ANTHROPIC_API_KEY", "x"));
        set.push(("ANTHROPIC_BASE_URL", base));
    }
    set.extend_from_slice(more);
    let set = set.into_iter();
    let set = set.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(base, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(set)),
    }
}

fn app(cx: &Cx) -> Router {
    app_with(cx, Arc::new(Words))
}

fn app_with(cx: &Cx, photos: PhotoProcess) -> Router {
    let lines = SessionVoice::new(cx.clone());
    let all = [
        avatar_persona_ai::routes(),
        avatar_photo::routes(),
        backgrounds::routes(photos),
        backgrounds_id::routes(),
        backgrounds_id_image::routes(),
        face::routes(lines.clone()),
        join_code::routes(),
        learners_id::routes(),
        routes(),
        own_voice::routes(lines),
        own_voice_recording::routes(),
        own_voice_sample::routes(),
        own_voice_tutors::routes(),
        plans::routes(),
        seats::routes(),
        seats_id::routes(),
        seats_id_detail::routes(),
        seats_id_qr::routes(),
        sessions_id_end::routes(),
    ];
    let all = all.into_iter().fold(Router::new(), Router::merge);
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
    let uri = format!("/api/classroom/{target}");
    let request = Request::builder().method(method).uri(uri);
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
    let body = to_bytes(body, 1_000_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

/// A call without a body: the status and the text.
async fn ask(app: &Router, method: Method, target: &str, sub: Option<&str>) -> (u16, String) {
    let (status, _, text) = send(app, request(method, target, sub, Body::empty())).await;
    (status, text)
}

fn with_id(route: &str, id: &str) -> String {
    match (route.find('['), route.find(']')) {
        (Some(from), Some(to)) => format!("{}{id}{}", &route[..from], &route[to + 1..]),
        _ => route.to_owned(),
    }
}

// ---- Without a database

#[tokio::test]
async fn only_what_typescript_exports() {
    let app = app(&cx(NOWHERE, "http://127.0.0.1:1", false, false));
    for (route, allowed, _) in ALL {
        let target = with_id(route, "x");
        let asked = request(Method::OPTIONS, &target, None, Body::empty());
        let (status, head, _) = send(&app, asked).await;
        let allow = head[header::ALLOW].to_str().unwrap();
        assert_eq!((status, allow), (204, allowed), "{route}");
        for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
            let public = route == "join/[code]" && method == "GET";
            let expected = if !allowed.split(", ").any(|known| known == method) {
                (405, String::new())
            } else if public {
                // No shape of an invite: nobody is asked.
                (404, r#"{"error":"invite_invalid"}"#.to_owned())
            } else {
                // `createSupabaseServer()` throws without sign-in settings.
                (500, NO_SIGN_IN.to_owned())
            };
            let got = ask(&app, method.parse().unwrap(), &target, None).await;
            assert_eq!(got, expected, "{method} {route}");
        }
    }
}

#[tokio::test]
async fn nobody_gets_in_without_a_session() {
    let base = neighbours(Arc::default());
    let app = app(&cx(NOWHERE, &base, true, false));
    for (route, allowed, _) in ALL {
        for method in allowed.split(", ") {
            if ["HEAD", "OPTIONS"].contains(&method) || (route, method) == ("join/[code]", "GET") {
                continue;
            }
            // The auth server gives every account a UUID; a session with anything else is none.
            for sub in [None, Some("user-1"), Some("")] {
                let got = ask(&app, method.parse().unwrap(), &with_id(route, "x"), sub).await;
                let refused = (401, r#"{"error":"auth_required"}"#.to_owned());
                assert_eq!(got, refused, "{method} {route} {sub:?}");
            }
        }
    }
    // The account is there, its row cannot be read.
    let got = ask(&app, Method::GET, "me", Some(&uid(1))).await;
    assert_eq!(got, (500, NO_SIGN_IN.to_owned()));
}

/// The numbers of `contract/rate-limits.json`, each in the file that has it in TypeScript.
#[test]
fn the_limits_of_the_typescript() {
    #[derive(Deserialize)]
    struct Line {
        file: String,
        bucket: String,
        limit: i32,
        window: String,
        strict: bool,
    }
    let contract = include_str!("../../../../contract/rate-limits.json");
    let mut seen = 0;
    for line in contract.lines() {
        let line = line.trim().trim_end_matches(',');
        if !line.contains("src/app/api/classroom/") || !line.contains(r#""bucket""#) {
            continue;
        }
        let line: Line = serde_json::from_str(line).unwrap();
        let route = line.file.replace("src/app/api/classroom/", "");
        let Some((.., text)) = ALL.iter().find(|(r, ..)| route == format!("{r}/route.ts")) else {
            continue;
        };
        let kind = if line.strict { "strict" } else { "plain" };
        let window = match line.window.as_str() {
            "1 h" => "HOUR",
            "1 d" => "DAY",
            other => panic!("{other}"),
        };
        let want = format!(r#"{kind}("{}", {}, {window})"#, line.bucket, line.limit);
        assert!(text.contains(&want), "{want} in {route}");
        seen += 1;
    }
    assert_eq!(seen, 17);
    assert_eq!((HOUR, DAY), (3_600, 86_400));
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
    id: Option<String>,
    sub: Option<u8>,
    #[serde(default)]
    target: String,
    #[serde(default)]
    body: String,
    ai: Option<bool>,
    /// With a voice service.
    #[serde(default)]
    ears: bool,
    #[serde(default)]
    draft: Value,
    got: Got,
}

#[derive(Deserialize)]
struct Got {
    status: u16,
    text: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    cache: Option<String>,
    sniff: Option<String>,
    #[serde(default)]
    retry: bool,
    asked: Option<Value>,
    /// The parts the call changed; null is a part that is empty now.
    #[serde(default)]
    state: Map<String, Value>,
}

const RECORDED: [&str; 13] = [
    include_str!("../../tests/fixtures/area-classroom-1-me.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-seats.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-seat.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-drop.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-detail.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-plans.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-learners.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-join.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-rooms.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-face.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-photo.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-voice.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-1-persona.jsonl"),
];

/// The tests with the database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn database() -> String {
    let url = std::env::var("AREA_CLASSROOM_1_DB").unwrap();
    let mine = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(mine, "not a throwaway database");
    url
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let done = sqlx::query(AssertSqlSafe(sql.to_owned()));
    if let Err(error) = done.execute(admin).await {
        panic!("{error}: {sql}");
    }
}

/// `/\bc[a-z0-9]{24}\b/g` becomes `new`.
fn without_ids(text: &str) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::new();
    for part in text.split_inclusive(|c| !word(c)) {
        let own = part.trim_end_matches(|c| !word(c));
        let id = own.len() == 25 && own.starts_with('c');
        let id = id
            && own
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase());
        out.push_str(if id { "new" } else { own });
        out.push_str(&part[own.len()..]);
    }
    out
}

/// The tables as `state` of the oracle writes them, numbers as JavaScript has them.
async fn rows(admin: &mut PgConnection, state: &str) -> Map<String, Value> {
    let text = sqlx::query_scalar(AssertSqlSafe(state.to_owned()));
    let text: String = text.fetch_one(admin).await.unwrap();
    let text = without_ids(&text).replace(IDS, "#");
    let value: Value = serde_json::from_str(&text).unwrap();
    let value: Value = serde_json::from_str(&js_json::stringify(&value).unwrap()).unwrap();
    let Value::Object(mut value) = value else {
        unreachable!();
    };
    value.retain(|_, rows| !rows.is_null());
    value
}

/// The text after each `before`, up to its next quote, rewritten.
fn each_text(text: &str, before: &str, change: impl Fn(&str) -> Option<String>) -> String {
    let mut parts = text.split(before);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str(before);
        let (own, rest) = part.split_once('"').unwrap_or((part, ""));
        match change(own) {
            Some(changed) => out.push_str(&changed),
            None => out.push_str(own),
        }
        if part.len() > own.len() {
            out.push('"');
            out.push_str(rest);
        }
    }
    out
}

/// Times near now as `T` and whole hours, new ids and codes under one name, and the parts made by chance left out: as `steady` of the oracle.
fn steady(text: &str) -> String {
    let now = DbTime::now().as_utc();
    let text = each_text(&without_ids(text), ":\"", |own| {
        if own.len() != 24 || !own.starts_with("20") || !own.ends_with('Z') || own < "2022" {
            return None;
        }
        let format = &time::format_description::well_known::Rfc3339;
        let at = time::OffsetDateTime::parse(own, format).ok()?;
        let hours = (at - now).as_seconds_f64() / 3_600.0;
        Some(format!(
            "T{}",
            js_compat::number::to_string((hours + 0.5).floor() + 0.0)
        ))
    });
    let text = each_text(&text, r#""code":""#, |own| {
        (own.len() == 12 && !CODES.contains(&own)).then(|| "made".to_owned())
    });
    let mut text = text;
    if let Some((before, after)) = text.split_once(r#""retryAfterSeconds":"#) {
        let rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
        text = format!(r#"{before}"retryAfterSeconds":N{rest}"#);
    }
    if let Some((before, after)) = text.split_once(r#""sentences":["#) {
        let (_, rest) = after.split_once(']').unwrap();
        text = format!(r#"{before}"sentences":[]{rest}"#);
    }
    text
}

/// The test's year of birth, as the oracle wrote it: `"{YEAR-8}"`.
fn with_year(body: &str) -> String {
    let year = (DbTime::now().as_utc() + time::Duration::hours(7)).year();
    body.replace(r#""{YEAR-8}""#, &(year - 8).to_string())
}

/// An answer of the recording with its years of birth moved: the rows are so many years old, and it was made in 2026.
fn of_this_year(text: &str) -> String {
    let mut parts = text.split(r#""birthYear":"#);
    let mut out = parts.next().unwrap().to_owned();
    let years = (DbTime::now().as_utc() + time::Duration::hours(7)).year() - 2026;
    for part in parts {
        out.push_str(r#""birthYear":"#);
        match part.get(..4).and_then(|year| year.parse::<i32>().ok()) {
            Some(year) => out.push_str(&format!("{}{}", year + years, &part[4..])),
            None => out.push_str(part),
        }
    }
    out
}

/// `WAV <samples> <peak>` is a recording at 24 kHz, silent but for its first sample: `wavOf` of the oracle.
fn recording(body: String) -> Body {
    let Some((samples, peak)) = body.strip_prefix("WAV ").and_then(|b| b.split_once(' ')) else {
        return body.into();
    };
    let (samples, peak): (u32, i16) = (samples.parse().unwrap(), peak.parse().unwrap());
    let size = samples * 2;
    let mut wav = Vec::with_capacity(44 + size as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&[1, 0, 1, 0]);
    wav.extend_from_slice(&24_000_u32.to_le_bytes());
    wav.extend_from_slice(&48_000_u32.to_le_bytes());
    wav.extend_from_slice(&[2, 0, 16, 0]);
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.extend_from_slice(&peak.to_le_bytes());
    wav.resize(44 + size as usize, 0);
    wav.into()
}

/// The sessions that the tokens name: the row of an account is read for a session that is still on.
async fn sign_in(admin: &mut PgConnection) {
    for statement in [
        r#"INSERT INTO auth.users (id) SELECT format('00000000-0000-4000-8000-0000000000%s', lpad(n::text, 2, '0'))::uuid
           FROM generate_series(0, 99) n ON CONFLICT DO NOTHING"#,
        "INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM auth.users ON CONFLICT DO NOTHING",
    ] {
        run(admin, statement).await;
    }
}

struct World {
    app: Router,
    /// The same without any model.
    alone: Router,
    /// With a voice service. ⛔ Its address is Soniox's own: no recorded step may get as far as asking it.
    hearing: Router,
    model: Arc<Model>,
    admin: PgConnection,
}

impl World {
    async fn new() -> Self {
        Self::with(Arc::new(Words)).await
    }

    async fn with(photos: PhotoProcess) -> Self {
        let url = database();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        sign_in(&mut admin).await;
        let model = Arc::<Model>::default();
        let base = neighbours(model.clone());
        // `oracle/role.sh` sets the login of the service here.
        let own = std::env::var("AREA_CLASSROOM_1_APP_DB").unwrap_or_else(|_| url.clone());
        let hearing = cx_with(
            &own,
            &base,
            true,
            true,
            &[("SONIOX_API_KEY", &"k".repeat(20))],
        );
        Self {
            app: app_with(&cx(&own, &base, true, true), photos),
            alone: app(&cx(&own, &base, true, false)),
            hearing: app(&hearing),
            model,
            admin,
        }
    }

    async fn call(&self, step: &Step, what: &str) {
        let (method, route) = step.call.split_once(' ').unwrap();
        let route = with_id(route, step.id.as_deref().unwrap_or_default());
        let target = format!("{route}{}", step.target);
        let sub = step.sub.map(uid);
        let body = with_year(&step.body);
        let request = request(
            method.parse().unwrap(),
            &target,
            sub.as_deref(),
            recording(body),
        );
        *self.model.draft.lock().unwrap() = step.draft.clone();
        self.model.asked.lock().unwrap().clear();
        crate::config::reset_classroom_config_cache();
        let app = if step.ears {
            &self.hearing
        } else if step.ai == Some(false) {
            &self.alone
        } else {
            &self.app
        };
        let (status, head, text) = send(app, request).await;
        let want = &step.got;
        assert_eq!(
            (status, steady(&text)),
            (want.status, of_this_year(&want.text)),
            "{what}"
        );
        let part = |name| head.get(name).map(|v| v.to_str().unwrap());
        assert_eq!(part(header::CONTENT_TYPE), want.kind.as_deref(), "{what}");
        assert_eq!(part(header::CACHE_CONTROL), want.cache.as_deref(), "{what}");
        let sniff = part(header::X_CONTENT_TYPE_OPTIONS);
        assert_eq!(sniff, want.sniff.as_deref(), "{what}");
        assert_eq!(head.contains_key(header::RETRY_AFTER), want.retry, "{what}");
        let asked = self.model.asked.lock().unwrap();
        assert_eq!(asked.is_empty(), want.asked.is_none(), "{what}");
        if let Some(want) = &want.asked {
            same_question(&asked[0], want);
        }
    }
}

/// The model reads the facts, the chips and the own words that TypeScript handed to `draftPersona()`.
fn same_question(asked: &Value, want: &Value) {
    let parts = asked["messages"][0]["content"].as_array().unwrap();
    let text: Vec<&str> = parts
        .iter()
        .filter_map(|part| part["text"].as_str())
        .collect();
    let text = text.join("\n");
    let traits = parse_traits(&want["traits"]);
    let facts = want["facts"].as_array().unwrap().iter();
    let facts: Vec<String> = facts
        .map(|fact| format!("- {}", fact.as_str().unwrap()))
        .collect();
    let facts = if facts.is_empty() {
        "- (none)".to_owned()
    } else {
        facts.join("\n")
    };
    let or = |name: &str, empty: &str| match want[name].as_str().unwrap() {
        "" => empty.to_owned(),
        text => text.to_owned(),
    };
    for part in [
        format!("TEACHER PROFILE:\n{facts}\n\nCHOSEN CHIPS:"),
        format!("Avatar name: {}\n", or("avatarName", "(not set)")),
        format!(
            "Tone: {}\nPace: {}\n",
            traits.tone.label().en,
            traits.pace.label().en
        ),
        format!("THE TEACHER'S OWN NOTE:\n{}", or("ownText", "(empty)")),
    ] {
        assert!(text.contains(&part), "{part}\n--- in\n{text}");
    }
}

async fn replay(world: &mut World, recorded: &str, wrong: &mut Vec<String>) -> usize {
    let mut lines = recorded.lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (mut steps, mut state) = (0, Map::new());
    for line in lines {
        let step: Step = serde_json::from_str(&mend_surrogates(line)).unwrap();
        for sql in &step.sql {
            run(&mut world.admin, &head.sql[*sql]).await;
        }
        if !step.sql.is_empty() {
            state = rows(&mut world.admin, &head.state).await;
        }
        let id = step.id.as_deref().unwrap_or_default();
        let what = format!(
            "{} {id}{} {:?} {}",
            step.call, step.target, step.sub, step.body
        );
        let what: String = what.chars().take(300).collect();
        if AssertUnwindSafe(world.call(&step, &what))
            .catch_unwind()
            .await
            .is_err()
        {
            wrong.push(what.clone());
        }
        for (name, part) in step.got.state {
            if part.is_null() {
                state.remove(&name);
            } else {
                state.insert(name, part);
            }
        }
        let got = rows(&mut world.admin, &head.state).await;
        for name in got.keys().chain(state.keys()) {
            if got.get(name) != state.get(name) {
                let (ours, theirs) = (&got.get(name), &state.get(name));
                wrong.push(format!("{name} after {what}\n  {ours:?}\n  {theirs:?}"));
            }
        }
        state = got;
        steps += 1;
    }
    steps
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_the_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let (mut steps, mut wrong) = (0, Vec::new());
    if let Ok(whole) = std::env::var("AREA_CLASSROOM_1_FULL") {
        let whole = std::fs::read_to_string(whole).unwrap();
        steps = replay(&mut world, &whole, &mut wrong).await;
        assert!(steps > 700, "{steps}");
    } else {
        // Some of the files, by their number: a login that has the rights of these addresses only.
        let some = std::env::var("AREA_CLASSROOM_1_PARTS").ok();
        for (n, recorded) in RECORDED.iter().enumerate() {
            let named = |parts: &String| parts.split(',').any(|part| part == n.to_string());
            if some.as_ref().is_none_or(named) {
                steps += replay(&mut world, recorded, &mut wrong).await;
            }
        }
        assert!(some.is_some() || steps > 600, "{steps}");
    }
    assert!(
        wrong.is_empty(),
        "{} of {steps}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    println!("{steps} steps");
}

/// Nobody looked at the picture, so the teacher is not told that it is none. Next has the tools in its own process and cannot be there.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_busy_photo_process_is_no_bad_photo() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let mut lines = RECORDED[8].lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(&mend_surrogates(lines.next().unwrap())).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    crate::config::reset_classroom_config_cache();
    for (photo, status, code) in [
        ("BUSY", 503, "background_check_unavailable"),
        ("no picture", 400, "background_not_image"),
    ] {
        let upload = request(Method::POST, "backgrounds", Some(&uid(1)), photo);
        let (got, _, text) = send(&world.app, upload).await;
        assert_eq!((got, text), (status, format!(r#"{{"error":"{code}"}}"#)));
    }
}

/// The whole upload with the real photo process: what is stored, and what the models see, are the bytes sharp made of the same photo
/// (`photo-helper/compare/record.mjs`). `ENO_PHOTO_HELPER` and `ENO_PHOTO_CASES` as in `eno-photos/tests/as_sharp.rs`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_room_through_the_real_photo_process() {
    #[derive(Deserialize)]
    struct Case {
        picture: String,
        file: String,
        step: String,
        made: Option<String>,
    }
    let given = |name: &str| std::env::var_os(name).map(std::path::PathBuf::from);
    let (Some(program), Some(folder)) = (given("ENO_PHOTO_HELPER"), given("ENO_PHOTO_CASES"))
    else {
        eprintln!("no photo process given: nothing was tested");
        return;
    };
    let read = |file: &str| std::fs::read(folder.join(file)).unwrap();
    let cases: Vec<Case> = serde_json::from_slice(&read("cases.json")).unwrap();
    let made = |file: &str, step: &str| {
        let case = cases.iter().find(|c| c.file == file && c.step == step);
        case.and_then(|case| case.made.clone())
    };
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::with(Arc::new(eno_photos::Photos::at(program))).await;
    let mut lines = RECORDED[8].lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(&mend_surrogates(lines.next().unwrap())).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    crate::config::reset_classroom_config_cache();
    let empty = r#"DELETE FROM "ClassroomBackground""#;
    for name in [
        "jpeg-12mp.jpg",
        "jpeg-cmyk.jpg",
        "turned-6.jpg",
        "png-clear.png",
        "webp.webp",
        "avif.avif",
        "film.gif",
    ] {
        run(&mut world.admin, empty).await;
        world.model.shown.lock().unwrap().clear();
        let case = cases.iter().find(|c| c.picture == name).unwrap();
        let crop = made(&case.file, "cut_to").unwrap();
        let sharp = |step: &str| read(&made(&crop, step).unwrap());
        let upload = request(Method::POST, "backgrounds", Some(&uid(1)), read(&case.file));
        let (status, _, text) = send(&world.app, upload).await;
        assert_eq!(status, 201, "{name}: {text}");
        let rows = sqlx::query_as(r#"SELECT image, thumb FROM "ClassroomBackground""#);
        let rows: Vec<(Vec<u8>, Vec<u8>)> = rows.fetch_all(&mut world.admin).await.unwrap();
        let [(image, thumb)] = &rows[..] else {
            panic!("{name}: {} rooms", rows.len());
        };
        assert!(*image == sharp("webp_within"), "{name}: the picture");
        assert!(*thumb == sharp("webp_within_288"), "{name}: the small one");
        let shown = world.model.shown.lock().unwrap();
        assert_eq!(shown.len(), 2, "{name}: both models look");
        let seen = sharp("jpeg_within");
        assert!(shown.iter().all(|jpeg| *jpeg == seen), "{name}: the check");
    }
    run(&mut world.admin, empty).await;
    let none = request(Method::POST, "backgrounds", Some(&uid(1)), "no picture");
    let (status, _, text) = send(&world.app, none).await;
    let refused = r#"{"error":"background_not_image"}"#;
    assert_eq!((status, text.as_str()), (400, refused));
}

/// A NUL or a broken escape in an id is an unknown id; Next answers 500 or 400 there (DECISIONS-2 27).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_id_that_is_none() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let mut lines = RECORDED[2].lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(&mend_surrogates(lines.next().unwrap())).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    let teacher = uid(1);
    let unknown = |code: &str| (404, format!(r#"{{"error":"{code}"}}"#));
    for id in ["%00", "s1%00", "%FF"] {
        for (method, route, code) in [
            (Method::GET, "seats/[id]/detail", "seat_not_found"),
            (Method::GET, "seats/[id]/qr", "seat_not_found"),
            (Method::PATCH, "seats/[id]", "seat_not_found"),
            (Method::DELETE, "seats/[id]", "seat_not_found"),
            (Method::PATCH, "learners/[id]", "learner_not_found"),
            (Method::DELETE, "learners/[id]", "learner_not_found"),
            (Method::DELETE, "backgrounds/[id]", "background_not_found"),
            (
                Method::GET,
                "backgrounds/[id]/image",
                "background_not_found",
            ),
            (Method::POST, "sessions/[id]/end", "session_not_found"),
            (Method::GET, "join/[code]", "invite_invalid"),
        ] {
            let got = ask(&world.app, method, &with_id(route, id), Some(&teacher)).await;
            assert_eq!(got, unknown(code), "{route} {id}");
        }
    }
    let target = "face?test=1&tutorId=a%00";
    let got = ask(&world.app, Method::GET, target, Some(&teacher)).await;
    assert_eq!(got, (200, r#"{"face":null}"#.to_owned()));
}

/// The lock of the teacher: of many at once, no more seats than there are places.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn many_seats_at_once() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let mut lines = RECORDED[2].lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(&mend_surrogates(lines.next().unwrap())).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    let teacher = uid(1);
    // Three of the thirty places are taken.
    let calls = (0..40).map(|n| {
        let body = format!(r#"{{"seatName":"Seat {n}"}}"#);
        send(
            &world.app,
            request(Method::POST, "seats", Some(&teacher), body),
        )
    });
    let done = futures_util::future::join_all(calls).await;
    let made = done.iter().filter(|(status, ..)| *status == 201).count();
    let full = done
        .iter()
        .filter(|(status, _, text)| *status == 409 && text.contains("seat_limit"));
    assert_eq!((made, full.count()), (27, 13));
}

/// The page that sends the end is gone at once: it is waited for by nobody, not even while the account is still looked up.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_session_ends_although_the_page_has_gone() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut world = World::new().await;
    let mut lines = RECORDED[2].lines();
    let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let first: Step = serde_json::from_str(&mend_surrogates(lines.next().unwrap())).unwrap();
    for sql in &first.sql {
        run(&mut world.admin, &head.sql[*sql]).await;
    }
    let teacher = uid(1);
    let session = format!(
        r#"INSERT INTO "ClassroomSession" (id, "avatarId", "testerId", "endsAt", "reservedMinutes")
           VALUES ('gone', 'a1', '{teacher}', (now() AT TIME ZONE 'UTC') + interval '1 hour', 10)"#
    );
    run(&mut world.admin, &session).await;
    run(&mut world.admin, "BEGIN").await;
    let lock = r#"LOCK TABLE "Profile" IN ACCESS EXCLUSIVE MODE"#;
    run(&mut world.admin, lock).await;
    let end = request(Method::POST, "sessions/gone/end", Some(&teacher), "{}");
    let half_a_second = std::time::Duration::from_millis(500);
    let own = std::env::var("AREA_CLASSROOM_1_APP_DB").unwrap_or_else(|_| database());
    let cx = cx(&own, &neighbours(world.model.clone()), true, false);
    let answer = tokio::time::timeout(half_a_second, send(&app(&cx), end)).await;
    assert!(answer.is_err());
    run(&mut world.admin, "COMMIT").await;
    for wait in 0.. {
        let status = r#"SELECT status FROM "ClassroomSession" WHERE id = 'gone'"#;
        let status = sqlx::query_scalar::<_, String>(status);
        if status.fetch_one(&mut world.admin).await.unwrap() == "ended" {
            break;
        }
        assert!(wait < 40, "still live");
        tokio::time::sleep(half_a_second / 5).await;
    }
    // The report that follows would be in the way of the next test.
    assert!(cx.db.shutdown(half_a_second * 40).await);
}
