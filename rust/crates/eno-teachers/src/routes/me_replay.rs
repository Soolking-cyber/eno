//! Plays a recording of `oracle/db.ts` against the routes of the unit: `me_tests.rs` with stand-ins for the save and the senders, and
//! `tests/area_teachers_2.rs` with everything real. The caller of the recording was a stand-in; here a token carries the same account, and a
//! server on this machine is the auth server, the storage, the model and Next.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, HeaderValue, header},
    routing::any_service,
};
use eno_ai::{claude_first::AiEnv, gemini::GeminiClients};
use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{
    Db, DbConfig, DbTime, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::{Fetch, storage::Storage};
use eno_guard::ClientIp;
use js_compat::{base64, json::mend_surrogates};
use regress::Regex;
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub const IDS: &str = "00000000-0000-4000-8000-0000000000";

/// What the model says in a step, and what it was asked.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Model {
    count: Option<i64>,
    reads: Vec<Value>,
    stop: Option<String>,
    #[serde(skip)]
    asked: Vec<&'static str>,
}

fn heard(stream: &mut TcpStream) -> Option<(String, String)> {
    let mut got = Vec::new();
    loop {
        let mut some = [0; 65_536];
        let n = stream.read(&mut some).ok()?;
        got.extend_from_slice(&some[..n]);
        if let Some(at) = got.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&got[..at]).into_owned();
            let lines = head.to_lowercase();
            let size = lines
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "));
            let size: usize = size.map_or(0, |size| size.parse().unwrap());
            if got.len() >= at + 4 + size {
                let body = String::from_utf8_lossy(&got[at + 4..]).into_owned();
                return Some((head, body));
            }
        }
        if n == 0 {
            return None;
        }
    }
}

fn answer(model: &Mutex<Model>, head: &str) -> (u16, Value) {
    let broken = json!({ "statusCode": "500", "error": "Internal", "message": "x" });
    let wrong = json!({ "type": "error", "error": { "type": "api_error", "message": "x" } });
    let path = head.split(' ').nth(1).unwrap();
    if path.starts_with("/auth/v1/user") {
        let token = head.lines().find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            let name = name.eq_ignore_ascii_case("authorization");
            name.then(|| value.strip_prefix("Bearer "))?
        });
        let claims = base64::decode_lenient(token.unwrap().split('.').nth(1).unwrap());
        let claims: Value = serde_json::from_slice(&claims).unwrap();
        (200, json!({ "id": claims["sub"] }))
    } else if path == "/api/internal/purge" {
        (200, json!({}))
    } else if path.ends_with("/count_tokens") {
        let mut model = model.lock().unwrap();
        model.asked.push("count");
        let count = model.count;
        count.map_or((500, wrong), |n| (200, json!({ "input_tokens": n })))
    } else if path.ends_with("/messages") {
        let mut model = model.lock().unwrap();
        model.asked.push("read");
        let say = if model.reads.is_empty() {
            json!(500)
        } else {
            model.reads.remove(0)
        };
        let Some(text) = say.as_str() else {
            return (u16::try_from(say.as_u64().unwrap()).unwrap(), wrong);
        };
        let answer = json!({
            "id": "m", "type": "message", "role": "assistant", "model": "claude-test",
            "content": [{ "type": "text", "text": text }],
            "stop_reason": model.stop.as_deref().unwrap_or("end_turn"),
            "stop_sequence": null,
            "usage": { "input_tokens": 1, "output_tokens": 1 },
        });
        (200, answer)
    } else if path.contains("broken") || !path.contains("/object/sign/") {
        (500, broken)
    } else {
        let signed = path.replace("/storage/v1", "") + "?token=t";
        (200, json!({ "signedURL": signed }))
    }
}

fn neighbours(model: &Arc<Mutex<Model>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let model = Arc::clone(model);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, model) = (stream.unwrap(), Arc::clone(&model));
            thread::spawn(move || {
                let Some((head, _)) = heard(&mut stream) else {
                    return;
                };
                let (status, answer) = answer(&model, &head);
                let answer = answer.to_string();
                let size = answer.len();
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n"
                );
                let _ = stream.write_all((head + &answer).as_bytes());
            });
        }
    });
    base
}

fn is_new_id(text: &str) -> bool {
    text.len() == 25
        && text.starts_with('c')
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// The rows without the IDs a run makes up, which an audit row holds in its details and, of a listing, as its last two characters.
fn known(rows: &mut Value) {
    match rows {
        Value::String(text) if is_new_id(text) => *rows = "NEW".into(),
        Value::Object(map) => map.values_mut().for_each(known),
        Value::Array(list) => {
            if list.len() == 6 && list[3] == "listing" && list[4] != "l1" {
                list[4] = "NEW".into();
            }
            list.iter_mut().for_each(known);
        }
        _ => {}
    }
}

#[derive(Deserialize)]
struct Head {
    state: String,
    start: Map<String, Value>,
    sql: Vec<String>,
}

#[derive(Deserialize)]
struct Who {
    sub: u8,
    #[serde(default)]
    apple: bool,
    #[serde(default)]
    facebook: bool,
}

#[derive(Deserialize)]
struct Step {
    /// Places in the list of the head.
    sql: Vec<usize>,
    call: String,
    who: Option<Who>,
    #[serde(default)]
    target: String,
    /// One byte in each character. `\u{1}n:text\u{2}` is the text n times.
    #[serde(default)]
    body: String,
    #[serde(default)]
    head: Map<String, Value>,
    #[serde(default)]
    env: Map<String, Value>,
    #[serde(default)]
    ai: Model,
    got: Got,
}

#[derive(Deserialize)]
struct Got {
    status: u16,
    text: String,
    cache: Option<String>,
    #[serde(default)]
    retry: bool,
    #[serde(default)]
    asked: String,
    #[serde(default)]
    told: Value,
    /// What differs from the rows of the start; `null` where nothing is left.
    #[serde(default)]
    state: Map<String, Value>,
}

fn bytes(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let latin =
        |text: &str| -> Vec<u8> { text.chars().map(|c| u8::try_from(c).unwrap()).collect() };
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('\u{1}') {
        out.extend(latin(before));
        let repeated = after.split_once('\u{2}').and_then(|(repeated, after)| {
            let (times, what) = repeated.split_once(':')?;
            Some((latin(what).repeat(times.parse().ok()?), after))
        });
        // A picture has such a byte of its own.
        let (piece, after) = repeated.unwrap_or_else(|| (vec![1], after));
        out.extend(piece);
        rest = after;
    }
    out.extend(latin(rest));
    out
}

/// Made here, so that no file holds text in the shape of a token.
fn token(who: &Who) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let mut providers = vec!["email"];
    providers.extend(who.apple.then_some("apple"));
    providers.extend(who.facebook.then_some("facebook"));
    let claims = json!({
        "exp": 4_102_444_800_u64,
        "sub": format!("{IDS}{:02}", who.sub),
        "app_metadata": { "provider": "email", "providers": providers },
    });
    let head = json!({ "alg": "HS256" });
    format!("{}.{}.{}", part(head), part(claims), part(json!("s")))
}

/// The routes, for settings of their own.
pub type App = fn(&Cx, Arc<GeminiClients>) -> Router<Cx>;
/// What the stand-ins were told since the last call.
pub type Told = fn(host: &str) -> Vec<Value>;

pub struct World {
    app: App,
    told: Told,
    db: Db,
    base: String,
    model: Arc<Mutex<Model>>,
    admin: PgConnection,
    changing: [(Regex, &'static str); 3],
    wrong: Vec<String>,
}

impl World {
    pub async fn new(app: App, told: Told) -> Self {
        let url = std::env::var("AREA_TEACHERS_2_DB").unwrap();
        let mine = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
        assert!(mine, "not a throwaway database");
        let model = Arc::default();
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let changing = [
            (r#""c[a-z0-9]{24}""#, r#""NEW""#),
            (
                r#""20(2[6-9]|[3-9]\d)-(?!02-01T00:00:00\.000)[^"]*Z""#,
                r#""NOW""#,
            ),
            (r#""retryAfterSeconds":\d+"#, r#""retryAfterSeconds":N"#),
        ];
        Self {
            app,
            told,
            db: Db::open(&config).unwrap(),
            base: neighbours(&model),
            model,
            admin: PgConnection::connect(&url).await.unwrap(),
            changing: changing.map(|(what, name)| (Regex::new(what).unwrap(), name)),
            wrong: Vec::new(),
        }
    }

    pub fn cx(&self, env: &Map<String, Value>) -> Cx {
        let base = self.base.as_str();
        let mut set = vec![
            ("NODE_ENV", "production"),
            ("IDENTITY_HASH_PEPPER", "test-pepper"),
            ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
            ("NEXT_PUBLIC_APP_URL", "https://www.eno.vn"),
            ("NEXT_PUBLIC_SUPABASE_URL", base),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
            ("ANTHROPIC_BASE_URL", base),
        ];
        if !env.contains_key("NOAI") {
            set.push(("ANTHROPIC_API_KEY", "a-key"));
        }
        // The later one counts.
        set.extend(env.iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())));
        let set = set.into_iter().map(|(k, v)| (k.to_owned(), v.to_owned()));
        Cx {
            db: self.db.clone(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new(base, &"s".repeat(32)).unwrap(),
            storage: Some(Storage::new(base, Some(base), "a-login-for-files").unwrap()),
            config: Arc::new(Config::new(set)),
        }
    }

    fn steady(&self, text: &str) -> String {
        let mut text = text.replace(&self.base, "{HOST}");
        for (what, name) in &self.changing {
            text = what.replace_all(&text, name);
        }
        text
    }

    async fn rows(&mut self, state: &str) -> Map<String, Value> {
        let text: String = sqlx::query_scalar(AssertSqlSafe(state.to_owned()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        let text = text.replace(IDS, "#").replace(&self.base, "{HOST}");
        let mut rows: Map<String, Value> = serde_json::from_str(&text).unwrap();
        rows.retain(|_, rows| !rows.is_null());
        rows.values_mut().for_each(known);
        rows
    }

    fn same<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, want: T) {
        if got != want {
            let line = format!("{what}\n   got {got:?}\n  want {want:?}");
            self.wrong.push(line);
        }
    }

    /// The routes with the settings of the step, and its request.
    fn asked(&self, step: &Step) -> (Router, Request) {
        *self.model.lock().unwrap() = step.ai.clone();
        let (method, name) = step.call.split_once(' ').unwrap();
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/api/teachers/{name}{}", step.target))
            .body(Body::from(bytes(&step.body)))
            .unwrap();
        let headers: &mut HeaderMap = request.headers_mut();
        for (name, value) in &step.head {
            let value = HeaderValue::from_str(value.as_str().unwrap()).unwrap();
            headers.insert(header::HeaderName::try_from(name.as_str()).unwrap(), value);
        }
        if let Some(who) = &step.who {
            let token = format!("Bearer {}", token(who));
            headers.insert(header::AUTHORIZATION, token.parse().unwrap());
        }
        request
            .extensions_mut()
            .insert(ClientIp("203.0.113.7".into()));
        let cx = self.cx(&step.env);
        let clients = Arc::new(GeminiClients::new(AiEnv::new(Arc::clone(&cx.config))));
        ((self.app)(&cx, clients).with_state(cx), request)
    }

    async fn call(&mut self, step: &Step, what: &str) {
        let (app, request) = self.asked(step);
        let (head, body) = Handler::call(any_service(app), request, ())
            .await
            .into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        let text = self.steady(std::str::from_utf8(&body).unwrap());
        let status = head.status.as_u16();
        self.same(what, (status, &text), (step.got.status, &step.got.text));
        let cache = head.headers.get(header::CACHE_CONTROL);
        let cache = cache.map(|v| v.to_str().unwrap());
        self.same(what, cache, step.got.cache.as_deref());
        let retry = head.headers.contains_key(header::RETRY_AFTER);
        self.same(what, retry, step.got.retry);
        let kind = head.headers[header::CONTENT_TYPE].to_str().unwrap();
        self.same(what, kind, eno_guard::JSON_CONTENT_TYPE);
    }

    /// The visitor of the step is gone as soon as its work waits for what `lock` holds.
    async fn call_and_leave(&mut self, step: &Step, lock: &'static str) {
        let url = std::env::var("AREA_TEACHERS_2_DB").unwrap();
        let mut other = PgConnection::connect(&url).await.unwrap();
        for sql in ["BEGIN", lock] {
            sqlx::query(sql).execute(&mut other).await.unwrap();
        }
        let (app, request) = self.asked(step);
        let visitor = tokio::spawn(Handler::call(any_service(app), request, ()));
        let waits = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'";
        while sqlx::query_scalar::<_, i64>(waits)
            .fetch_one(&mut self.admin)
            .await
            .unwrap()
            == 0
        {
            assert!(!visitor.is_finished(), "it waited for nothing");
        }
        visitor.abort();
        assert!(visitor.await.unwrap_err().is_cancelled());
        sqlx::query("COMMIT").execute(&mut other).await.unwrap();
    }

    /// How many steps it had.
    pub async fn play(&mut self, recorded: &str) -> usize {
        self.steps(recorded, None).await
    }

    /// The head of a recording and one step of it, whose rows must be there although nobody waits for the answer.
    pub async fn leave(&mut self, recorded: &str, lock: &'static str) {
        assert_eq!(self.steps(recorded, Some(lock)).await, 1);
    }

    async fn steps(&mut self, recorded: &str, lock: Option<&'static str>) -> usize {
        // The consent of the recording was a minute old, and a consent ends.
        let now = DbTime::now().millis() / 1000 - 100;
        let time = DbTime::from_millis(now * 1000).unwrap().to_string();
        let recorded = recorded
            .replace("{SECONDS}", &now.to_string())
            .replace("{TIME}", time.trim_end_matches('Z'));
        let seat = STORE_REVIEW_SEAT_EMAILS[2];
        let mut lines = recorded.lines();
        let head: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
        let mut steps = 0;
        for line in lines {
            let step: Step = serde_json::from_str(&mend_surrogates(line)).unwrap();
            for sql in &step.sql {
                let sql = head.sql[*sql].replace("{SEAT!}", &seat.to_uppercase());
                let sql = sql.replace("{SEAT}", seat).replace("{HOST}", &self.base);
                let done = sqlx::query(AssertSqlSafe(sql.clone()));
                done.execute(&mut self.admin).await.expect(&sql);
            }
            let step = Step {
                body: step.body.replace("{HOST}", &self.base),
                ..step
            };
            let short: String = step.body.chars().take(400).collect();
            let who = step.who.as_ref().map(|who| who.sub);
            let what = format!("{} {}{} {who:?} {short}", steps + 2, step.call, step.target);
            match lock {
                None => self.call(&step, &what).await,
                Some(lock) => self.call_and_leave(&step, lock).await,
            }

            let mut wanted = head.start.clone();
            wanted.extend(step.got.state.clone());
            wanted.retain(|_, rows| !rows.is_null());
            wanted.values_mut().for_each(known);
            // Some work comes after the answer.
            let (mut got, mut told) = (Map::new(), Vec::new());
            let count = step.got.told.as_array().map_or(0, Vec::len);
            for _ in 0..60 {
                got = self.rows(&head.state).await;
                told.extend((self.told)(&self.base));
                if got == wanted && told.len() >= count {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            for (name, rows) in &wanted {
                self.same(&format!("{name}: {what}"), got.get(name), Some(rows));
            }
            self.same(&what, got.len(), wanted.len());
            let asked = self.model.lock().unwrap().asked.join(",");
            self.same(&what, &asked, &step.got.asked);
            told.sort_by_key(|told| told[0].as_str().unwrap().to_owned());
            let told = if told.is_empty() {
                Value::Null
            } else {
                told.into()
            };
            self.same(&what, &told, &step.got.told);
            steps += 1;
        }
        let wrong = std::mem::take(&mut self.wrong);
        let first: Vec<_> = wrong.iter().take(30).cloned().collect();
        assert!(
            wrong.is_empty(),
            "{} wrong\n{}",
            wrong.len(),
            first.join("\n")
        );
        steps
    }
}

/// The head of a recording, and its first step that starts with new rows and has all of `marks`.
pub fn one_step(recorded: &str, marks: &[&str]) -> String {
    let (head, steps) = recorded.split_once('\n').unwrap();
    let mut steps = steps.lines();
    let new = |step: &&str| step.starts_with(r#"{"sql":[0,"#);
    let step = steps.find(|step| new(step) && marks.iter().all(|mark| step.contains(mark)));
    format!("{head}\n{}\n", step.unwrap())
}

/// The recording beside the crate, or the whole one from the folder `AREA_TEACHERS_2_FULL`, unpacked.
pub fn recorded(name: &str, short: &[&str]) -> Vec<String> {
    std::env::var("AREA_TEACHERS_2_FULL").map_or_else(
        |_| short.iter().map(|&text| text.to_owned()).collect(),
        |folder| vec![std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap()],
    )
}
