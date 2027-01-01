//! `oracle/db.ts`: the real TypeScript routes on the same rows, their answers and the rows left. The caller was mocked there; here the token
//! carries the id, and a stand-in auth server accepts it.
//!
//! `AREA_CLASSROOM_2_DB="$(fleetdb area-classroom-2)"`: it is emptied. One test at a time: `--test-threads=1`.
//! `AREA_CLASSROOM_2_ROLE` (`name:password`): the login of the service, which `oracle/role.sh` makes.
//! `AREA_CLASSROOM_2_FULL`: a folder with the whole recording (`oracle/full`, unpacked) instead of the fixtures.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::HashMap,
    io::{Read, Write as _},
    net::TcpListener,
    sync::Arc,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, Bytes, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, header},
    response::IntoResponse,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use eno_guard::ClientIp;
use js_compat::{base64, url::encode_component};
use regress::Regex;
use serde_json::Map;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio_util::sync::CancellationToken;

use super::super::{
    me::conflict, sessions, sessions_id_stt_token, sessions_id_token, sessions_id_turns, tutors,
    tutors_id, voices_id_sample,
};
use super::*;
use crate::{
    azure_speech::{SpeechError, Stage},
    config::reset_classroom_config_cache,
    guards::require_default_tutor,
    pace::VoiceStyle,
    session_voice::{Engines, SessionVoice},
    soniox_tts::VoiceStream,
    spatius::SpatiusConfig,
    speech_local::{LocalSpeechConfig, SynthOpts},
    voices::{Voice, voice_by_id},
};

#[path = "classroom_2_whole_tests.rs"]
mod whole;

fn person(n: u64) -> String {
    format!("0000000{n}-0000-4000-8000-00000000abcd")
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub }));
    format!("Bearer {head}.{claims}.c2ln")
}

/// Answers every request with a status and a body, from its head in small letters and its body.
fn server(answer: impl Fn(&str, &str) -> (u16, String) + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut one) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                head.push(one[0]);
            }
            let head = String::from_utf8(head).unwrap().to_lowercase();
            let size = value_of(&head, "content-length").map_or(0, |n| n.parse().unwrap());
            let mut body = vec![0; size];
            stream.read_exact(&mut body).unwrap();
            let (status, body) = answer(&head, &String::from_utf8(body).unwrap());
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

fn value_of<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = head.lines().filter_map(|line| line.split_once(": "));
    lines.find(|(key, _)| *key == name).map(|(_, value)| value)
}

/// The auth server: a token of [`bearer`] is its person's.
fn auth() -> String {
    let known: HashMap<String, String> = (1..=5)
        .map(|n| (bearer(&person(n)).to_lowercase(), person(n)))
        .collect();
    server(move |head, _| {
        let id = &known[value_of(head, "authorization").unwrap()];
        (200, json!({ "id": id }).to_string())
    })
}

/// Spatius, as the recording had it.
fn spatius(answer: &str) -> String {
    let (status, body) = match answer {
        "ok" => (200, r#"{"sessionToken":"tok"}"#),
        "402" => (402, "no"),
        "empty" => (200, r#"{"sessionToken":""}"#),
        other => panic!("{other}"),
    };
    server(move |head, asked| {
        assert!(head.starts_with("post /v1/console/session-tokens "));
        assert_eq!(value_of(head, "x-api-key"), Some("k"));
        let asked: Value = serde_json::from_str(asked).unwrap();
        let left = asked["expireAt"].as_i64().unwrap() - DbTime::now().millis() / 1000;
        assert!((1..24 * 3600).contains(&left), "{left}");
        (status, body.to_owned())
    })
}

/// A Soniox that says one line, or nothing.
struct Mouth(Option<&'static str>);

impl Engines for Mouth {
    fn voice(&self, id: &str) -> &'static Voice {
        voice_by_id(id).unwrap()
    }
    fn soniox_set_up(&self) -> bool {
        true
    }
    fn box_config(&self) -> Option<LocalSpeechConfig> {
        None
    }
    fn soniox_stream<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: Option<Duration>,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("a sample is a whole line")
    }
    fn soniox_line<'a>(
        &'a self,
        text: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: Duration,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        assert_eq!(text, crate::voices::VOICE_SAMPLE_LINE);
        let line = self.0.map(Bytes::from);
        Box::pin(async move { line.ok_or_else(silent) })
    }
    fn box_stream<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: CancellationToken,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<VoiceStream, SpeechError>> {
        panic!("there is no box")
    }
    fn box_line<'a>(
        &'a self,
        _: &'a LocalSpeechConfig,
        _: &'a str,
        _: &'a str,
        _: &'a VoiceStyle,
        _: SynthOpts,
    ) -> BoxFuture<'a, Result<Bytes, SpeechError>> {
        panic!("there is no box")
    }
}

fn silent() -> SpeechError {
    SpeechError {
        status: 503,
        stage: Stage::Tts,
    }
}

/// The routes of the unit.
struct Site {
    db: Db,
    auth: String,
}

impl Site {
    fn new(database: &str) -> Self {
        let config = match (
            std::env::var("AREA_CLASSROOM_2_ROLE"),
            database.split_once('@'),
        ) {
            (Ok(login), Some((_, server))) => {
                DbConfig::new(&format!("postgresql://{login}@{server}")).unwrap()
            }
            _ => DbConfig::new(database).unwrap().role_check(RoleCheck::Off),
        };
        Self {
            db: Db::open(&config).unwrap(),
            auth: auth(),
        }
    }

    fn cx(&self, spatius: bool, inside: &str) -> Cx {
        let mut settings = vec![
            ("NEXT_PUBLIC_SUPABASE_URL", self.auth.as_str()),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ];
        if spatius {
            settings.extend([("SPATIUS_API_KEY", "k"), ("SPATIUS_APP_ID", "app_1")]);
        }
        let settings = settings.into_iter();
        let settings = settings.map(|(name, v)| (name.to_owned(), v.to_owned()));
        Cx {
            db: self.db.clone(),
            fetch: Fetch::inside(HangUp::Fails, &[inside]).unwrap(),
            bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings)),
        }
    }

    /// A mint that Spatius answers: its real address is not one of this machine, so the work of the route is called with another one.
    async fn mint(&self, case: &Value) -> Response {
        let console: &'static str = spatius(case["spatius"].as_str().unwrap()).leak();
        let account = SpatiusConfig {
            api_key: "k".to_owned(),
            app_id: "app_1".to_owned(),
            region: "ap-northeast",
            console,
        };
        let me = person(case["as"].as_u64().unwrap()).parse().unwrap();
        let cx = self.cx(true, console);
        let id = case["id"].as_str().unwrap();
        match sessions_id_token::token(&cx, Some(account), id, me).await {
            Ok(answer) => answer,
            Err(Refusal::Code(error)) => error.into_response(),
            Err(other) => panic!("{other:?}"),
        }
    }

    async fn send(&self, case: &Value) -> (u16, HeaderMap, String) {
        let answered = matches!(case["spatius"].as_str(), Some("ok" | "402" | "empty"));
        let answer = if answered && case["as"] != 0 {
            self.mint(case).await
        } else {
            self.ask(case).await
        };
        let (head, body) = answer.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        (head.status.as_u16(), head.headers, body)
    }

    async fn ask(&self, case: &Value) -> Response {
        let voice = match case["voice"].as_str() {
            None => None,
            Some("sound") => Some("sound"),
            Some(other) => panic!("{other}"),
        };
        let voice = SessionVoice::with(Arc::new(Mouth(voice)));
        let routes = routes()
            .merge(sessions::routes(voice.clone()))
            .merge(sessions_id_stt_token::routes())
            .merge(sessions_id_token::routes())
            .merge(sessions_id_turns::routes(voice.clone()))
            .merge(tutors::routes())
            .merge(tutors_id::routes())
            .merge(voices_id_sample::routes(voice))
            .with_state(self.cx(case["spatius"] != "unset", "http://127.0.0.1:1"));
        let id = encode_component(case["id"].as_str().unwrap_or_default());
        let path = case["route"].as_str().unwrap().replace("{id}", &id);
        let mut request = Request::builder()
            .method(case["method"].as_str().unwrap())
            .uri(format!("/api/classroom/{path}"));
        if case["as"] != 0 {
            let who = bearer(&person(case["as"].as_u64().unwrap()));
            request = request.header(header::AUTHORIZATION, who);
        }
        for (name, value) in case["headers"].as_object().into_iter().flatten() {
            request = request.header(name, value.as_str().unwrap());
        }
        let body = case["body"].as_str().unwrap_or_default().to_owned();
        let mut request = request.body(Body::from(body)).unwrap();
        let visitor = ClientIp("203.0.113.9".into());
        request.extensions_mut().insert(visitor);
        Handler::call(any_service(routes), request, ()).await
    }
}

// ── Without a database ──

#[test]
fn the_limits_are_those_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    for (route, bucket, max) in [
        ("sessions", "classroom-start", 30),
        ("sessions/[id]", "classroom-note", 300),
        ("sessions/[id]/stt-token", "classroom-stt-token", 60),
        ("sessions/[id]/stt-token", "classroom-stt-check", 120),
        ("sessions/[id]/token", "classroom-token", 30),
        ("sessions/[id]/turns", "classroom-turn", 240),
        ("tutors", "classroom-avatar", 60),
        ("tutors/[id]", "classroom-avatar", 60),
        ("voices/[id]/sample", "classroom-voice-sample", 60),
    ] {
        let file_name = format!("src/app/api/classroom/{route}/route.ts");
        let found = file["sites"].as_array().unwrap().iter().any(|site| {
            site["file"] == file_name
                && site["bucket"] == bucket
                && site["limit"] == max
                && site["window"] == "1 h"
                && site["strict"] == false
        });
        assert!(found, "{file_name} {bucket}");
    }
    let ours = [
        (LIMIT, "classroom-note", 300),
        (tutors::LIMIT, "classroom-avatar", 60),
    ];
    for (limit, bucket, max) in ours {
        assert_eq!(
            (limit.bucket, limit.max, limit.window_sec),
            (bucket, max, 3600)
        );
    }
}

/// The methods of every file, asked with one that Next does not know either.
#[tokio::test]
async fn the_methods_of_each_address() {
    let site = Site::new("postgresql://postgres@127.0.0.1:1/none");
    for (route, allow) in [
        ("sessions", "OPTIONS, POST"),
        ("sessions/{id}", "GET, HEAD, OPTIONS, PATCH"),
        ("sessions/{id}/stt-token", "GET, HEAD, OPTIONS, POST"),
        ("sessions/{id}/token", "OPTIONS, POST"),
        ("sessions/{id}/turns", "OPTIONS, POST"),
        ("tutors", "GET, HEAD, OPTIONS, POST"),
        ("tutors/{id}", "DELETE, GET, HEAD, OPTIONS, PUT"),
        ("voices/{id}/sample", "GET, HEAD, OPTIONS"),
    ] {
        let ask = |method: &str| json!({ "route": route, "id": "x", "as": 0, "method": method });
        let (status, head, _) = site.send(&ask("OPTIONS")).await;
        assert_eq!(status, 204);
        assert_eq!(head[header::ALLOW], allow, "{route}");
        // Nobody is asked who has no token.
        let method = allow.rsplit(", ").next().unwrap().replace("OPTIONS", "GET");
        let (status, _, text) = site.send(&ask(&method)).await;
        let refused = r#"{"error":"auth_required"}"#;
        assert_eq!((status, &*text), (401, refused), "{route}");
    }
}

// ── With one ──

const TABLES: [&str; 11] = [
    "ClassroomTurn",
    "ClassroomFeedback",
    "ClassroomSession",
    "ClassroomEnrollment",
    "ClassroomLearner",
    "ClassroomBackground",
    "ClassroomVoice",
    "ClassroomAvatar",
    "classroom_config",
    "TeacherProfile",
    "Profile",
];

/// The throwaway database of `AREA_CLASSROOM_2_DB`, and no other.
fn database() -> String {
    let url = std::env::var("AREA_CLASSROOM_2_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn raw(sql: &mut PgConnection, statement: String) {
    let statement = AssertSqlSafe(statement);
    sqlx::raw_sql(statement).execute(sql).await.unwrap();
}

/// How many years ago this was recorded, by the calendar of Vietnam: a child stays as old as it was then.
fn years_since() -> i64 {
    let year = (DbTime::now().as_utc() + time::Duration::hours(7)).year();
    i64::from(year) - 2026
}

/// `@<ms>` is a time that far from now.
fn settle(row: &mut Value) {
    if let Some(born) = row["birthYear"].as_i64() {
        row["birthYear"] = (born + years_since()).into();
    }
    for value in row.as_object_mut().unwrap().values_mut() {
        let far = value.as_str().and_then(|text| text.strip_prefix('@'));
        if let Some(far) = far.and_then(|far| far.parse::<i64>().ok()) {
            let time = DbTime::from_millis(DbTime::now().millis() + far).unwrap();
            *value = time.to_string().replace('Z', "").into();
        }
    }
}

async fn fill(sql: &mut PgConnection, rows: &Value, table: &[Value]) {
    raw(sql, "SET session_replication_role = replica".to_owned()).await;
    let clear = TABLES.map(|name| format!("DELETE FROM \"{name}\";"));
    raw(sql, clear.concat()).await;
    for (name, list) in rows.as_object().unwrap() {
        for at in list.as_array().unwrap() {
            let mut row = table[usize::try_from(at.as_u64().unwrap()).unwrap()].clone();
            settle(&mut row);
            if name == "Profile" {
                // Only the caller's own reading asks for it, which the recording did without.
                row["unsubscribeToken"] = row["id"].clone();
            }
            let columns = row.as_object().unwrap().keys();
            let columns: Vec<String> = columns.map(|c| format!("\"{c}\"")).collect();
            let columns = columns.join(", ");
            let insert = format!(
                "INSERT INTO \"{name}\" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::\"{name}\", $1::jsonb)"
            );
            let insert = sqlx::query(AssertSqlSafe(insert)).bind(row);
            insert.execute(&mut *sql).await.unwrap();
        }
    }
    raw(sql, "SET session_replication_role = origin".to_owned()).await;
}

/// The rows the routes may change. The order is that of the recording.
async fn left(sql: &mut PgConnection) -> Value {
    let mut left = json!({});
    for name in ["ClassroomAvatar", "ClassroomFeedback", "ClassroomSession"] {
        let rows = format!(
            "SELECT coalesce(jsonb_agg(r ORDER BY r->>'createdAt', r->>'name', r->>'id', r->>'sessionId'), '[]') FROM (SELECT to_jsonb(a) AS r FROM \"{name}\" a) a"
        );
        let rows = sqlx::query_scalar(AssertSqlSafe(rows));
        left[name] = rows.fetch_one(&mut *sql).await.unwrap();
    }
    serde_json::from_str(&norm(&left.to_string())).unwrap()
}

/// A time of the last or next hour is "now", a new id has one name.
fn norm(text: &str) -> String {
    let pattern = r#""(\d{4})-(\d\d)-(\d\d)[T ](\d\d):(\d\d):(\d\d)(?:\.\d+)?(?:Z|\+00:00)?"|"c[a-z0-9]{24}""#;
    let (mut out, mut from) = (String::new(), 0);
    for found in Regex::new(pattern).unwrap().find_iter(text) {
        out.push_str(&text[from..found.start()]);
        let whole = &text[found.range()];
        let part = |n| found.group(n).map(|at| text[at].parse::<i64>().unwrap());
        out.push_str(match part(1) {
            None => "\"<id>\"",
            Some(year) if is_near(year, part(2), part(3), [part(4), part(5), part(6)]) => {
                "\"<now>\""
            }
            Some(_) => whole,
        });
        from = found.end();
    }
    out.push_str(&text[from..]);
    out
}

fn is_near(year: i64, month: Option<i64>, day: Option<i64>, clock: [Option<i64>; 3]) -> bool {
    let (month, day) = (month.unwrap(), day.unwrap());
    // Days since 1970, by Howard Hinnant's rule.
    let y = year - i64::from(month <= 2);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + doy - 719_468;
    let [h, m, s] = clock.map(Option::unwrap);
    let millis = (((days * 24 + h) * 60 + m) * 60 + s) * 1000;
    (millis - DbTime::now().millis()).abs() < 3_600_000
}

struct Recording {
    table: Vec<Value>,
    cases: Vec<Value>,
}

impl Recording {
    fn read(group: &str, files: &[&str]) -> Self {
        let full = std::env::var("AREA_CLASSROOM_2_FULL").map(|folder| {
            std::fs::read_to_string(format!("{folder}/db-{group}-full.jsonl")).unwrap()
        });
        let text = full.unwrap_or_else(|_| files.concat());
        let (mut table, mut cases) = (Vec::new(), Vec::new());
        for line in text.lines() {
            let mut line: Value = serde_json::from_str(line).unwrap();
            if line.get("row").is_some() {
                table.push(line["is"].take());
            } else {
                cases.push(line);
            }
        }
        Self { table, cases }
    }

    /// Every case, one after another.
    async fn replay(self) -> usize {
        let url = database();
        let site = Site::new(&url);
        let mut sql = PgConnection::connect(&url).await.unwrap();
        // The row of an account is read for a session that is still on.
        for n in 1..=5 {
            let id = person(n);
            let sign_in = format!(
                "INSERT INTO auth.users (id) VALUES ('{id}') ON CONFLICT DO NOTHING;
                 INSERT INTO auth.sessions (id, user_id) VALUES ('{id}', '{id}') ON CONFLICT DO NOTHING"
            );
            raw(&mut sql, sign_in).await;
        }
        // The limits of the routes would count the cases.
        raw(&mut sql, "TRUNCATE rl_window".to_owned()).await;
        let mut wrong = Vec::new();
        for (n, case) in self.cases.iter().enumerate() {
            if n % 25 == 0 {
                raw(&mut sql, "TRUNCATE rl_window".to_owned()).await;
            }
            fill(&mut sql, &case["rows"], &self.table).await;
            reset_classroom_config_cache();
            let before = left(&mut sql).await;
            let (status, head, text) = site.send(case).await;
            let of = |name| {
                head.get(name)
                    .map(|value| value.to_str().unwrap().to_owned())
            };
            let after = left(&mut sql).await;
            let ours = json!({
                "status": status, "text": norm(&text), "cache": of(header::CACHE_CONTROL), "type": of(header::CONTENT_TYPE),
                "left": if after == before { Value::Null } else { after },
            });
            let row =
                |at: &Value| self.table[usize::try_from(at.as_u64().unwrap()).unwrap()].clone();
            let rows = |list: &Value| list.as_array().unwrap().iter().map(row).collect::<Value>();
            let theirs = case["left"].as_object();
            let theirs = theirs.map(|all| {
                let all = all.iter().map(|(name, list)| (name.clone(), rows(list)));
                all.collect::<Map<String, Value>>()
            });
            let theirs = json!({
                "status": case["status"], "text": case["text"], "cache": case["cache"], "type": case["type"], "left": theirs,
            });
            if ours != theirs {
                let about = [
                    &case["method"],
                    &case["route"],
                    &case["as"],
                    &case["id"],
                    &case["body"],
                    &case["spatius"],
                ];
                wrong.push(format!("{n} {about:?}\n  ours   {ours}\n  theirs {theirs}"));
            }
        }
        let (count, seen) = (wrong.len(), self.cases.len());
        wrong.truncate(4);
        assert!(wrong.is_empty(), "{count} of {seen}:\n{}", wrong.join("\n"));
        seen
    }
}

macro_rules! recorded {
    ($group:literal, $($file:literal),+) => {
        Recording::read($group, &[$(include_str!(concat!("../../tests/fixtures/area-classroom-2-db-", $file, ".jsonl"))),+])
    };
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn tutors_as_in_typescript() {
    let all = recorded!("tutors", "tutors-1", "tutors-2", "tutors-3");
    let seen = all.replay().await;
    assert!(seen > 50, "{seen}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn samples_as_in_typescript() {
    let seen = recorded!("voice", "voice").replay().await;
    assert!(seen > 25, "{seen}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn reports_and_notes_as_in_typescript() {
    let all = recorded!("sessions", "sessions-1", "sessions-2", "sessions-3");
    let seen = all.replay().await;
    assert!(seen > 60, "{seen}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn tokens_as_in_typescript() {
    let all = recorded!("token", "token-1", "token-2");
    let seen = all.replay().await;
    assert!(seen > 50, "{seen}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn hearing_as_in_typescript() {
    let seen = recorded!("stt", "stt").replay().await;
    assert!(seen > 30, "{seen}");
}

/// A start and a turn, whose work is done in other units, as far as they go without a voice and a brain.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn starts_and_turns_as_in_typescript() {
    let seen = recorded!("doors", "doors").replay().await;
    assert!(seen > 30, "{seen}");
}

/// 409, where the first of the teacher's tutors is asked for and there is none.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_class_needs_a_tutor() {
    let url = database();
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let avatar = json!({
        "id": "a1", "teacherProfileId": "t1", "name": "T", "voice": "Harper", "updatedAt": "@0", "archivedAt": null,
    });
    let site = Site::new(&url);
    fill(&mut sql, &json!({ "ClassroomAvatar": [0] }), &[avatar]).await;
    let found = require_default_tutor(&site.db, "t1").await.unwrap();
    assert_eq!(found.id, "a1");
    let none = require_default_tutor(&site.db, "t2").await.unwrap_err();
    assert_eq!(none, conflict(code!("avatar_required")));
}
