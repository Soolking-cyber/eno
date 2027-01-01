//! What `oracle/routes.ts` recorded: verify, password, native-session and otp-channel of TypeScript with the real `route()`, limiter, `@supabase/ssr`,
//! `auth-js` and cookie store of Next, on a real database. The auth server and Cloudflare are one stand-in on both sides. A run begins with
//! empty tables and new routes, and its steps follow each other.
//!
//! In the files a token is `~name~`, made here from its payload, and `«text»` its base64url as a cookie has it.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderName, HeaderValue, Method, StatusCode},
    response::Response,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{
    Db, DbConfig, DbTime, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::{Fetch, HangUp};
use eno_guard::ClientIp;
use js_compat::{base64, json, value::to_number};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Mutex as Turn,
};

use super::{
    native_session, otp_channel, password,
    providers::tests::{NOWHERE, request},
    verify,
};
use crate::facebook_connect::hex;

const SESSION: &str = "sb-127-auth-token";
/// What both sides write down of a question.
const SEEN: [&str; 10] = [
    "apikey",
    "authorization",
    "content-type",
    "x-client-info",
    "x-supabase-api-version",
    "user-agent",
    "origin",
    "x-forwarded-for",
    "cookie",
    "x-eno-origin",
];
/// One database for all of them, and it is emptied: one at a time.
static TURN: Turn<()> = Turn::const_new(());

#[derive(Clone)]
struct Server {
    url: String,
    answers: Arc<Mutex<Value>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            answers: Arc::default(),
            asked: Arc::default(),
        };
        let own = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(own.clone().answer(stream));
            }
        });
        server
    }

    async fn answer(self, mut stream: tokio::net::TcpStream) {
        let (mut got, mut piece) = (Vec::new(), [0; 16384]);
        let (head, body) = loop {
            let size = stream.read(&mut piece).await.unwrap();
            got.extend_from_slice(&piece[..size]);
            if let Some(end) = got.windows(4).position(|four| four == b"\r\n\r\n") {
                // One character for each byte, as Node reads a head.
                let head: String = got[..end].iter().copied().map(char::from).collect();
                let long = head.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                });
                if got.len() >= end + 4 + long.unwrap_or(0) {
                    break (head, String::from_utf8(got[end + 4..].to_vec()).unwrap());
                }
            }
            assert!(size > 0, "a question that broke off");
        };
        let mut lines = head.lines();
        let mut first = lines.next().unwrap().split(' ');
        let (method, path) = (first.next().unwrap(), first.next().unwrap());
        let headers: HashMap<String, String> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
            .collect();
        let mut seen = json!({});
        for name in SEEN {
            if let Some(value) = headers.get(name) {
                seen[name] = json!(value);
            }
        }
        let asked = json!([method, path, seen, body]);
        self.asked.lock().unwrap().push(asked);
        let what = path
            .split_once("grant_type=")
            .map_or_else(|| path.rsplit('/').next().unwrap(), |(_, grant)| grant);
        let answer = self.answers.lock().unwrap()[what].clone();
        let (status, text) = if answer.is_null() {
            (404, "{}")
        } else {
            (answer[0].as_u64().unwrap(), answer[1].as_str().unwrap())
        };
        if status == 0 {
            return;
        }
        // The auth server names the form of its errors.
        let kind =
            json!({ "content-type": "application/json", "x-supabase-api-version": "2024-01-01" });
        let mut more = String::new();
        for (name, value) in answer.get(2).unwrap_or(&kind).as_object().unwrap() {
            more += &format!("{name}: {}\r\n", value.as_str().unwrap());
        }
        let size = text.len();
        let answer = format!(
            "HTTP/1.1 {status} X\r\n{more}content-length: {size}\r\nconnection: close\r\n\r\n{text}"
        );
        stream.write_all(answer.as_bytes()).await.unwrap();
    }
}

/// The tokens by their names.
struct Tokens(Vec<(String, String)>);

impl Tokens {
    fn new(payloads: &Value) -> Self {
        let coded = |text: &str| base64::encode_url(text.as_bytes());
        let head = coded(r#"{"alg":"HS256","typ":"JWT"}"#);
        let token = |payload: &Value| {
            let payload = coded(payload.as_str().unwrap());
            format!("{head}.{payload}.{}", coded("sig"))
        };
        let named = payloads.as_object().unwrap().iter();
        Self(
            named
                .map(|(name, payload)| (format!("~{name}~"), token(payload)))
                .collect(),
        )
    }

    fn fill(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (name, token) in &self.0 {
            text = text.replace(name, token);
        }
        while let Some((before, rest)) = text.split_once('«') {
            let (inner, after) = rest.split_once('»').unwrap();
            let coded = base64::encode_url(inner.as_bytes());
            text = format!("{before}base64-{coded}{after}");
        }
        text
    }

    fn hide(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (name, token) in &self.0 {
            text = text.replace(token, name);
        }
        text
    }
}

fn context(server: &Server, database: &str, env: &Value, more: &[(&str, &str)]) -> Cx {
    let mut settings = vec![(
        "TEST_TURNSTILE_URL".to_owned(),
        format!("{}/turnstile/v0/siteverify", server.url),
    )];
    for (name, value) in more {
        settings.push(((*name).to_owned(), (*value).to_owned()));
    }
    for (name, value) in env.as_object().unwrap() {
        let value = value.as_str().unwrap().replace("SERVER", &server.url);
        settings.push((name.clone(), value));
    }
    let database = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&database).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[&server.url]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn every_route(server: &Server) -> Router<Cx> {
    Router::new()
        .merge(verify::routes_to(&server.url))
        // The time of a refusal has a test of its own.
        .merge(password::routes_with(Duration::ZERO))
        .merge(native_session::routes())
        .merge(otp_channel::routes())
}

struct Replay {
    server: Server,
    admin: PgConnection,
    database: String,
    tokens: Tokens,
    rows: String,
    routes: Router,
    before: Value,
    broken: Option<&'static str>,
}

impl Replay {
    async fn sql(&mut self, sql: &str) {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
        sql.execute(&mut self.admin).await.unwrap();
    }

    async fn added(&mut self) -> Value {
        let rows = sqlx::query_scalar(AssertSqlSafe(self.rows.clone()));
        let now: String = rows.fetch_one(&mut self.admin).await.unwrap();
        let now: Value = serde_json::from_str(&now).unwrap();
        let mut out = json!({});
        for (table, now) in now.as_object().unwrap() {
            let (none, now) = (Vec::new(), now.as_array().unwrap());
            let before = self.before[table].as_array().unwrap_or(&none);
            let gone = before.iter().filter(|row| !now.contains(row)).count();
            let new = now.iter().filter(|row| !before.contains(row)).cloned();
            let rows: Vec<Value> = [json!(gone)].into_iter().chain(new).collect();
            if gone > 0 || rows.len() > 1 {
                out[table] = json!(rows);
            }
        }
        self.before = now;
        out
    }

    /// A function that is not there fails as a database does that is down.
    async fn breaks(&mut self, what: &str) {
        if let Some(name) = self.broken.take() {
            self.sql(&format!("ALTER FUNCTION {name}_down RENAME TO {name}"))
                .await;
        }
        let name = match what {
            "" => return,
            "rl_check" => "rl_check",
            "kv_get" => "kv_get",
            "kv_set" => "kv_set",
            "kv_del" => "kv_del",
            "Profile" => "is_partner_account",
            other => panic!("{other}"),
        };
        self.sql(&format!("ALTER FUNCTION {name} RENAME TO {name}_down"))
            .await;
        self.broken = Some(name);
    }

    async fn ask(&mut self, step: &Value) -> Value {
        let ask = &step["ask"];
        let mut answers = step["auth"].clone();
        for (_, answer) in answers.as_object_mut().into_iter().flatten() {
            answer[1] = json!(self.tokens.fill(answer[1].as_str().unwrap()));
        }
        *self.server.answers.lock().unwrap() = answers;
        self.server.asked.lock().unwrap().clear();
        let method = Method::from_bytes(ask[0].as_str().unwrap().as_bytes()).unwrap();
        let mut request = request(method, ask[1].as_str().unwrap());
        // What the guard finds in them.
        let said = |name: &str| ask[2][name].as_str().filter(|value| !value.is_empty());
        let ip = said("cf-connecting-ip")
            .or_else(|| said("x-forwarded-for").and_then(|all| all.split(',').next()));
        request
            .extensions_mut()
            .insert(ClientIp(ip.unwrap_or("anon").into()));
        for (name, value) in ask[2].as_object().unwrap() {
            // One byte for each character.
            let value = self.tokens.fill(value.as_str().unwrap());
            let value: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
            let name: HeaderName = name.parse().unwrap();
            let value = HeaderValue::from_bytes(&value).unwrap();
            request.headers_mut().insert(name, value);
        }
        let body = match &ask[3] {
            Value::Null => String::new(),
            Value::String(text) => self.tokens.fill(text),
            long => "x".repeat(long["x"].as_u64().unwrap().try_into().unwrap()),
        };
        *request.body_mut() = Body::from(body);
        let answer = Handler::call(any_service(self.routes.clone()), request, ()).await;
        let mut out = shown(answer, ask[1].as_str().unwrap(), &self.tokens).await;
        let mut asked = self.server.asked.lock().unwrap().clone();
        if said("user-agent").is_none() {
            for question in &mut asked {
                question[2]
                    .as_object_mut()
                    .unwrap()
                    .shift_remove("user-agent");
            }
        }
        if !asked.is_empty() {
            out["asked"] = json!(asked);
        }
        let more = self.added().await;
        if more != json!({}) {
            out["rows"] = more;
        }
        serde_json::from_str(&self.tokens.hide(&out.to_string())).unwrap()
    }
}

/// As at the end of `oracle/routes.ts`.
async fn shown(answer: Response, path: &str, tokens: &Tokens) -> Value {
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let mut body = String::from_utf8(body.to_vec()).unwrap();
    let (mut headers, mut cookies, mut pieces) = (json!({}), Vec::new(), Vec::new());
    for (name, value) in &head.headers {
        let value = value.to_str().unwrap();
        // The recording has none: it is made when an answer is sent.
        if name == "content-length" {
            assert_eq!(value, body.len().to_string());
            continue;
        }
        if name != "set-cookie" {
            headers[name.as_str()] = json!(value);
            continue;
        }
        let (name, rest) = value.split_once('=').unwrap();
        let kept = rest.split(';').next().unwrap();
        let mut line = value.to_owned();
        if let Some((before, rest)) = line.split_once("Expires=") {
            let (_, after) = rest.split_once(';').unwrap();
            line = format!("{before}Expires=*;{after}");
        }
        let piece = name
            .strip_prefix(SESSION)
            .map(|at| at.trim_start_matches('.'));
        let piece = piece.filter(|at| at.bytes().all(|b| b.is_ascii_digit()));
        if let Some(at) = piece.filter(|_| !kept.is_empty()) {
            pieces.push((at.parse::<u32>().unwrap_or(0), kept.to_owned()));
            line = line.replacen(kept, "*", 1);
        }
        cookies.push(line);
    }
    cookies.sort_unstable();
    pieces.sort_unstable();
    if path == "/api/auth/verify" && headers["retry-after"].is_string() {
        let wait: u32 = headers["retry-after"].as_str().unwrap().parse().unwrap();
        assert!((1..=3600).contains(&wait));
        headers["retry-after"] = json!("<n>");
    }
    if let Some((_, rest)) = body.split_once(r#""retryAfterSec":"#) {
        let wait = rest.strip_suffix('}').unwrap().to_owned();
        assert_eq!(headers["retry-after"], json!(wait));
        let seconds: f64 = wait.parse().unwrap();
        assert!((1.0..=900.0).contains(&seconds));
        headers["retry-after"] = json!(format!("~{}m", (seconds / 60.0).round()));
        body = body.replace(&wait, "<n>");
    }
    let mut out = json!({ "status": head.status.as_u16(), "body": body, "headers": headers });
    if !cookies.is_empty() {
        out["cookies"] = json!(cookies);
    }
    if !pieces.is_empty() {
        let coded: String = pieces.into_iter().map(|(_, piece)| piece).collect();
        let coded = coded.strip_prefix("base64-").unwrap();
        let mut session = json::parse_bytes(&base64::decode_lenient(coded)).unwrap();
        // Counted from now.
        if session["expires_in"]
            .as_f64()
            .is_some_and(|left| left > 1e6)
        {
            session["expires_in"] = json!(0);
        }
        #[allow(clippy::cast_precision_loss)]
        let now = DbTime::now().millis() as f64 / 1000.0;
        if (to_number(session.get("expires_at")) - now - 3600.0).abs() < 20.0 {
            session["expires_at"] = json!("soon");
        }
        let mut session = json::stringify(&session).unwrap();
        if js_compat::text::utf16_len(&session) > 3000 {
            session = hex(&Sha256::digest(tokens.hide(&session)));
        }
        out["session"] = json!(session);
    }
    out
}

/// What is different here on purpose.
fn as_here(step: &Value, mut out: Value) -> Value {
    let ask = &step["ask"];
    let fields = out.as_object_mut().unwrap();
    // The clock of the recording.
    fields.shift_remove("waits");
    // A refresh token goes out once, also when the auth server is down (DECISIONS-2, 50).
    if let Some(asked) = fields.get_mut("asked").and_then(Value::as_array_mut) {
        asked.dedup_by(|b, a| a == b && a[1].as_str().unwrap().ends_with("=refresh_token"));
    }
    // A body that is `null` is no body (decision 27).
    if ask[1] == "/api/auth/native-session" && ask[3] == "null" {
        assert_eq!(out["status"], 500);
        out = json!({ "status": 400, "body": r#"{"error":"invalid_body"}"#, "headers": {
            "cache-control": "no-store", "content-type": "application/json;charset=utf-8" } });
    }
    // An empty answer of the auth server is no session, as any other that cannot be read.
    if ask[1] == "/api/auth/native-session" && out["status"] == 500 {
        let empty = |what: &str| step["auth"][what] == json!([200, ""]);
        if empty("user") || empty("refresh_token") {
            out["status"] = json!(401);
            out["body"] = json!(r#"{"error":"invalid_session"}"#);
            out["headers"] = json!({ "cache-control": "no-store", "content-type": "application/json;charset=utf-8" });
        }
    }
    // `null` in the place of a token's claims is an exception there.
    let body = ask[3].as_str().unwrap_or_default();
    if ask[1] == "/api/auth/native-session" && body.contains("~null~") {
        assert_eq!(out["status"], 500);
        out["status"] = json!(401);
        out["body"] = json!(r#"{"error":"invalid_session"}"#);
        out["headers"] = json!({ "cache-control": "no-store", "content-type": "application/json;charset=utf-8" });
    }
    // The auth server's own words about a session are not looked at.
    if step["auth"]["user"] == json!([400, r#"{"message":"captcha"}"#]) {
        assert_eq!(out["status"], 403);
        out["status"] = json!(401);
        out["body"] = json!(r#"{"error":"bad_credentials"}"#);
    }
    out
}

async fn replay(files: &[&str], least: usize) {
    let _turn = TURN.lock().await;
    let url = std::env::var("SIGNIN_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let head: Value = serde_json::from_str(files[0].lines().next().unwrap()).unwrap();
    let mut it = Replay {
        server: Server::start().await,
        admin: PgConnection::connect(&url).await.unwrap(),
        database: url,
        tokens: Tokens::new(&head["payloads"]),
        rows: head["rows"].as_str().unwrap().to_owned(),
        routes: Router::new(),
        before: Value::Null,
        broken: None,
    };
    // A template of the gate can be older than this column.
    it.sql("ALTER TABLE auth.sessions ADD COLUMN IF NOT EXISTS created_at timestamptz")
        .await;
    it.sql(include_str!(
        "../../../../../scripts/rust-login-sign-in.sql"
    ))
    .await;
    let (mut run, mut count, mut wrong) = (Value::Null, 0, Vec::new());
    for file in files {
        let mut lines = file.lines();
        let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        for line in lines {
            let mut line = line.to_owned();
            for (at, word) in head["words"].as_array().unwrap().iter().enumerate() {
                line = line.replace(&format!("~W{at}~"), word.as_str().unwrap());
            }
            let step: Value = serde_json::from_str(&line).unwrap();
            if step["run"].is_string() {
                it.breaks("").await;
                it.sql(head["empty"].as_str().unwrap()).await;
                it.before = Value::Null;
                let apps = [(otp_channel::OTP_CHANNELS, "telegram,zalo")];
                let cx = context(&it.server, &it.database, &step["env"], &apps);
                it.routes = every_route(&it.server).with_state(cx);
                run = step["run"].clone();
            } else if let Some(sql) = step["sql"].as_str() {
                it.sql(sql).await;
                it.before = Value::Null;
            } else if let Some(what) = step["down"].as_str() {
                it.breaks(what).await;
                it.before = Value::Null;
            } else if step["ask"].is_array() {
                count += 1;
                let got = it.ask(&step).await;
                let expected = as_here(&step, step["out"].clone());
                if got != expected {
                    let mut parts = format!("{run} {} {}", step["ask"], step["auth"]);
                    for part in [
                        "status", "body", "headers", "cookies", "session", "asked", "rows",
                    ] {
                        let (ours, theirs) = (&got[part], &expected[part]);
                        if ours != theirs {
                            parts += &format!("\n  {part} ours {ours}\n  {part} want {theirs}");
                        }
                    }
                    wrong.push(parts);
                }
            } else {
                // The rest of a run that the file before began.
                assert_eq!(step["on"], run);
            }
        }
    }
    it.breaks("").await;
    let few: Vec<_> = wrong.iter().take(12).cloned().collect();
    let (few, wrong) = (few.join("\n"), wrong.len());
    assert!(wrong == 0, "{wrong} of {count} differ:\n{few}");
    assert!(count >= least, "{count}");
}

macro_rules! recording {
    ($($file:literal),*) => { &[$(include_str!(concat!("../../tests/fixtures/signin-1-", $file, ".jsonl"))),*] };
}

/// `SIGNIN_1_DB="$(fleetdb signin-1)"`: a throwaway database with the site's tables. It is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_code_is_checked_as_in_typescript() {
    replay(recording!("verify-1", "verify-2"), 205).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_password_is_judged_as_in_typescript() {
    let files = recording!(
        "password-1",
        "password-2",
        "password-3",
        "password-4",
        "password-5"
    );
    replay(files, 277).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_apps_session_becomes_the_cookies_of_typescript() {
    replay(recording!("native-session-1"), 169).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_app_of_a_code_is_the_one_of_typescript() {
    replay(recording!("otp-channel-1"), 57).await;
}

/// ⛔ Whoever is no partner, unknown or wrong waits as long, or the time would say which it is.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_refusal_of_a_password_takes_the_same_time() {
    let _turn = TURN.lock().await;
    let url = std::env::var("SIGNIN_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in [
        "ALTER TABLE auth.sessions ADD COLUMN IF NOT EXISTS created_at timestamptz",
        include_str!("../../../../../scripts/rust-login-sign-in.sql"),
        r#"TRUNCATE rl_window, kv_store;
           INSERT INTO "Profile" (id, email, "updatedAt") VALUES ('00000000-0000-4000-8000-000000000109', 'floor@x.example', now()) ON CONFLICT DO NOTHING;
           INSERT INTO "Seller" (id, name, "ownerId", "officialPartner") VALUES ('signin1-floor', 'F', '00000000-0000-4000-8000-000000000109', true) ON CONFLICT DO NOTHING"#,
    ] {
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let server = Server::start().await;
    let human = json!([200, r#"{"success":true}"#]);
    let env = json!({
        "NEXT_PUBLIC_SUPABASE_URL": "SERVER", "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY": "k",
        "SUPABASE_SECRET_KEY": "test-secret", "TURNSTILE_SECRET_KEY": "t",
    });
    let routes = password::routes().with_state(context(&server, &url, &env, &[]));
    for (who, grant) in [
        ("nobody@x.example", 200),
        ("floor@x.example", 400),
        ("floor@x.example", 503),
    ] {
        let answers = json!({ "siteverify": human, "password": [grant, "{}"] });
        *server.answers.lock().unwrap() = answers;
        let mut ask = request(Method::POST, "/api/auth/password");
        let body = json!({ "identifier": who, "password": "p", "captchaToken": "t" });
        *ask.body_mut() = Body::from(body.to_string());
        let start = Instant::now();
        let answer = Handler::call(any_service(routes.clone()), ask, ()).await;
        let took = start.elapsed();
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        let floor = Duration::from_millis(900);
        assert!(took >= floor && took < floor * 2, "{who} {took:?}");
    }
}

/// The page of a form asks before anybody has typed anything, so a list with a mistake must not reach it.
#[test]
fn the_list_of_apps_is_read_whole_or_not_at_all() {
    for (list, expected) in [
        (None, None),
        (Some(""), None),
        (Some("none"), Some([false, false, false])),
        (Some("none,zalo"), None),
        (Some("telegram"), Some([true, false, false])),
        (Some(" zalo, whatsapp "), Some([false, true, true])),
        (Some("telegram,sms"), None),
        (Some("Telegram"), None),
    ] {
        let list = list.map(|list: &str| (otp_channel::OTP_CHANNELS.to_owned(), list.to_owned()));
        let expected = expected
            .map(|[telegram, whatsapp, zalo]| json!({ "telegram": telegram, "whatsapp": whatsapp, "zalo": zalo }));
        assert_eq!(otp_channel::configured(&Config::new(list)), expected);
    }
}

#[tokio::test]
async fn each_address_has_its_one_method() {
    let server = Server::start().await;
    let routes = every_route(&server).with_state(context(&server, NOWHERE, &json!({}), &[]));
    for (path, get) in [
        ("verify", false),
        ("password", false),
        ("native-session", false),
        ("otp-channel", true),
    ] {
        let path = format!("/api/auth/{path}");
        let ask = |method| Handler::call(any_service(routes.clone()), request(method, &path), ());
        let answer = ask(Method::OPTIONS).await;
        let allow = if get {
            "GET, HEAD, OPTIONS"
        } else {
            "OPTIONS, POST"
        };
        assert_eq!(answer.status(), 204, "{path}");
        assert_eq!(answer.headers()["allow"], allow, "{path}");
        let other = if get { Method::POST } else { Method::GET };
        assert_eq!(ask(other).await.status(), 405, "{path}");
    }
}

#[test]
fn the_limits_are_those_of_the_contract() {
    let file = include_str!("../../../../contract/rate-limits.json");
    for (source, bucket) in [
        (include_str!("verify.rs"), "auth-verify-ip"),
        (include_str!("verify.rs"), "auth-verify-account"),
        (include_str!("password.rs"), "auth-password-ip"),
        (include_str!("native_session.rs"), "native-session"),
        (include_str!("native_session.rs"), "native-session-ip"),
        (include_str!("otp_channel.rs"), "otp-channel-read"),
    ] {
        let named = format!(r#""bucket":"{bucket}""#);
        let line = file.lines().find(|line| line.contains(&named)).unwrap();
        let limit: Value = serde_json::from_str(line.trim_end_matches(',')).unwrap();
        let (number, unit) = limit["window"].as_str().unwrap().split_once(' ').unwrap();
        let number: u32 = number.parse().unwrap();
        let window = number * if unit == "h" { 3600 } else { 60 };
        let expected = format!(
            "bucket: \"{bucket}\",\n    max: {},\n    window_sec: {window},\n    strict: {},",
            limit["limit"], limit["strict"]
        );
        assert!(source.contains(&expected), "{expected}");
    }
}
