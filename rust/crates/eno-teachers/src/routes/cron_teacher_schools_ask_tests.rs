//! Expected values from the TypeScript route: `oracle/loop.ts` with every function of `schools-ask` scripted (the calls, their order and
//! arguments, the answer), `oracle/db.ts` with nothing scripted but the clock and the mail service, on the same rows.
//! `SCHOOLS_ASK_LOOP_FULL=<file>` takes the full recording of the loop.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sha2::{Digest, Sha256};

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-teacher-schools-ask-1-gate.jsonl");
const LOOP: &str = include_str!("../../tests/fixtures/area-cron-teacher-schools-ask-1-loop.jsonl");
const HIDDEN: &str =
    include_str!("../../tests/fixtures/area-cron-teacher-schools-ask-1-hidden.jsonl");
const ROWS: &str = concat!(
    include_str!("../../tests/fixtures/area-cron-teacher-schools-ask-1-db-0.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-schools-ask-1-db-1.jsonl"),
);
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const NO_DATABASE: &str = "postgresql://postgres@127.0.0.1:9/none";

fn cx(database: &str, fetch: &str, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let marketplace = [("NEXT_PUBLIC_ENO_EDITION", "marketplace")];
    let settings = marketplace.iter().chain(settings);
    let settings = settings.map(|(k, v)| (k.to_string(), v.to_string()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[fetch]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 100_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(cx: &Cx, method: Method, query: &str, authorization: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let request = request.body(Body::empty()).unwrap();
    read(Handler::call(service, request, ()).await).await
}

#[tokio::test]
async fn who_may_start_it_and_what_is_a_dry_run() {
    let mut cases = 0;
    for line in GATE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let query = case[1].as_str().unwrap();
        if case[3] == 200 {
            let dry = read_dry_run(query.strip_prefix('?').unwrap_or(query));
            assert_eq!(
                dry.map(|dry| dry.to_string()).as_deref(),
                case[4].as_str(),
                "{line}"
            );
        } else {
            let secret = case[0].as_str().unwrap_or_default();
            let cx = cx(NO_DATABASE, NOWHERE, &[("CRON_SECRET", secret)]);
            let got = ask(&cx, Method::GET, query, case[2].as_str()).await;
            assert_eq!(json!([got.0, got.1]), json!([case[3], case[4]]), "{line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 223);
}

/// ⛔ HEAD would send the messages in Next.
#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = cx(NO_DATABASE, NOWHERE, &[("CRON_SECRET", "word")]);
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), "", Some("Bearer word")).await;
        assert_eq!(got, (status, String::new()), "{method}");
    }
    let got = ask(&cx, Method::GET, "", Some("Bearer word")).await;
    assert_eq!(got, (500, r#"{"error":"internal_error"}"#.to_owned()));
}

fn teacher_id(name: &str) -> Uuid {
    let (list, n) = name.split_once('-').unwrap();
    let list: u128 = if list == "c" { 1 } else { 2 };
    Uuid::from_u128((list << 64) | n.parse::<u128>().unwrap())
}

fn teacher_name(id: Uuid) -> String {
    let id = id.as_u128();
    let list = if id >> 64 == 1 { "c" } else { "o" };
    format!("{list}-{}", id & u128::from(u64::MAX))
}

const OPERATOR: Uuid = Uuid::from_u128(7);

fn broke() -> Error {
    Error::Other("x".to_owned())
}

/// The scripted world of `oracle/loop.ts`.
struct Script {
    case: Value,
    clock: AtomicI64,
    calls: Mutex<Vec<Value>>,
    asks: Mutex<VecDeque<Value>>,
    emails: Mutex<VecDeque<Value>>,
    stopping_after: usize,
}

impl Script {
    fn new(case: Value) -> Self {
        let queue = |name: &str| case[name].as_array().cloned().unwrap_or_default().into();
        Self {
            clock: AtomicI64::new(case["at"].as_i64().unwrap()),
            calls: Mutex::default(),
            asks: Mutex::new(queue("asks")),
            emails: Mutex::new(queue("emails")),
            stopping_after: usize::MAX,
            case,
        }
    }

    fn note(&self, call: Value) {
        self.calls.lock().unwrap().push(call);
    }

    fn list(&self, name: &str, prefix: &str) -> Result<Vec<Candidate>, Error> {
        if self.case[name].is_string() {
            return Err(broke());
        }
        let flags = self.case[name].as_array().cloned().unwrap_or_default();
        let teacher = |(i, ok): (usize, &Value)| {
            let ok = ok.as_bool().unwrap();
            Candidate {
                profile_id: teacher_id(&format!("{prefix}-{i}")),
                email: ok.then(|| format!("{prefix}{i}@x.test")),
                display_name: None,
                locale: None,
                email_ok: ok,
            }
        };
        Ok(flags.iter().enumerate().map(teacher).collect())
    }

    /// The next answer of a queue, and the time it took.
    fn step(&self, queue: &Mutex<VecDeque<Value>>) -> String {
        let Some(step) = queue.lock().unwrap().pop_front() else {
            return "sent".to_owned();
        };
        let ms = step["ms"].as_i64().unwrap_or(0);
        self.clock.fetch_add(ms, Ordering::SeqCst);
        step["r"].as_str().unwrap().to_owned()
    }
}

impl World for Script {
    fn now(&self) -> DbTime {
        DbTime::from_millis(self.clock.load(Ordering::SeqCst)).unwrap()
    }
    fn is_stopping(&self) -> bool {
        self.calls.lock().unwrap().len() >= self.stopping_after
    }
    async fn ready(&self) -> Result<bool, Error> {
        self.note(json!(["ready"]));
        match self.case["ready"].as_str() {
            Some("throw") => Err(broke()),
            other => Ok(other != Some("no")),
        }
    }
    async fn candidates(&self, now: DbTime, excluded: &[String]) -> Result<Vec<Candidate>, Error> {
        self.note(json!(["candidates", now.millis(), excluded]));
        self.list("candidates", "c")
    }
    async fn owed(&self, excluded: &[String]) -> Result<Vec<Candidate>, Error> {
        self.note(json!(["owed", excluded]));
        self.list("owed", "o")
    }
    async fn operator(&self) -> Result<Option<Uuid>, Error> {
        self.note(json!(["operator"]));
        match self.case["operator"].as_str() {
            Some("throw") => Err(broke()),
            other => Ok((other != Some("none")).then_some(OPERATOR)),
        }
    }
    async fn stats(&self) -> Result<SchoolStats, Error> {
        self.note(json!(["stats"]));
        if self.case["stats"] == "throw" {
            return Err(broke());
        }
        Ok(SchoolStats {
            schools: 214,
            reviewed: false,
        })
    }
    async fn emails_today(&self, now: DbTime) -> Result<i64, Error> {
        self.note(json!(["today", now.millis()]));
        if self.case["today"].is_string() {
            return Err(broke());
        }
        Ok(self.case["today"].as_i64().unwrap_or(0))
    }
    async fn ask(
        &self,
        teacher: &Candidate,
        operator: Uuid,
        _: SchoolStats,
    ) -> Result<AskOutcome, Error> {
        assert_eq!(operator, OPERATOR);
        self.note(json!(["ask", teacher_name(teacher.profile_id), "op"]));
        match self.step(&self.asks).as_str() {
            "sent" => Ok(AskOutcome::Sent),
            "held" => Ok(AskOutcome::Held),
            "throw" => Err(broke()),
            other => panic!("{other}"),
        }
    }
    async fn email(&self, teacher: &Candidate, _: SchoolStats) -> Result<EmailOutcome, Error> {
        self.note(json!(["email", teacher_name(teacher.profile_id)]));
        match self.step(&self.emails).as_str() {
            "sent" => Ok(EmailOutcome::Sent),
            "skipped" => Ok(EmailOutcome::Skipped),
            "refused" => Ok(EmailOutcome::Refused),
            "unknown" => Ok(EmailOutcome::Unknown),
            "stop" => Ok(EmailOutcome::Stop),
            "throw" => Err(broke()),
            other => panic!("{other}"),
        }
    }
}

async fn replay(line: &str) -> String {
    let case: Value = serde_json::from_str(line).unwrap();
    let name = case["name"].as_str().unwrap().to_owned();
    let mut settings: Vec<(&str, &str)> = Vec::new();
    for variable in ["ADMIN_EMAILS", "JOBS_DESK_OPERATOR_EMAIL"] {
        if let Some(value) = case["env"][variable].as_str() {
            settings.push((variable, value));
        }
    }
    if let Some(hidden) = case["hidden"].as_str() {
        settings.push(("HIDDEN_DESK_OWNER_EMAILS", hidden));
    }
    let cx = cx(NO_DATABASE, NOWHERE, &settings);
    let dry = case["query"]
        .as_str()
        .is_some_and(|q| read_dry_run(&q[1..]).unwrap());
    let script = Script::new(case.clone());
    let answer = run(&script, excluded_emails(&cx), dry).await;
    let response = match respond(answer) {
        Ok(response) => response,
        Err(error) => error.into_response(),
    };
    let got = read(response).await;
    assert_eq!(
        json!([got.0, got.1]),
        json!([case["status"], case["body"]]),
        "{name}"
    );
    assert!(got.1.len() < 200, "{name}");
    assert_eq!(
        json!(*script.calls.lock().unwrap()),
        case["calls"],
        "{name}"
    );
    name
}

#[tokio::test]
async fn the_calls_and_the_answer_are_those_of_the_typescript() {
    let full = std::env::var("SCHOOLS_ASK_LOOP_FULL")
        .ok()
        .map(|file| std::fs::read_to_string(file).unwrap());
    let mut cases = 0;
    for line in full
        .as_deref()
        .unwrap_or(LOOP)
        .lines()
        .chain(HIDDEN.lines())
    {
        replay(line).await;
        cases += 1;
    }
    println!("{cases} cases");
    assert!(cases >= 54, "{cases}");
}

#[tokio::test]
async fn a_stop_of_the_service_ends_the_run() {
    let case =
        json!({ "at": 1_798_507_200_000_i64, "owed": [true, true], "candidates": [true, true] });
    // After the first owed mail, and after the first ask and its mail.
    for after in [7, 10] {
        let mut script = Script::new(case.clone());
        script.stopping_after = after;
        let got = run(&script, Ok(Vec::new()), false).await.unwrap();
        assert!(got.is_none(), "{after}");
        assert_eq!(script.calls.lock().unwrap().len(), after);
    }
}

// ── The rows ──

/// The real functions at the recording's time.
struct Fixed(Live, DbTime);

impl World for Fixed {
    fn now(&self) -> DbTime {
        self.1
    }
    fn is_stopping(&self) -> bool {
        self.0.is_stopping()
    }
    async fn ready(&self) -> Result<bool, Error> {
        self.0.ready().await
    }
    async fn candidates(&self, now: DbTime, excluded: &[String]) -> Result<Vec<Candidate>, Error> {
        self.0.candidates(now, excluded).await
    }
    async fn owed(&self, excluded: &[String]) -> Result<Vec<Candidate>, Error> {
        self.0.owed(excluded).await
    }
    async fn operator(&self) -> Result<Option<Uuid>, Error> {
        self.0.operator().await
    }
    async fn stats(&self) -> Result<SchoolStats, Error> {
        self.0.stats().await
    }
    async fn emails_today(&self, now: DbTime) -> Result<i64, Error> {
        self.0.emails_today(now).await
    }
    async fn ask(
        &self,
        teacher: &Candidate,
        operator: Uuid,
        stats: SchoolStats,
    ) -> Result<AskOutcome, Error> {
        self.0.ask(teacher, operator, stats).await
    }
    async fn email(&self, teacher: &Candidate, stats: SchoolStats) -> Result<EmailOutcome, Error> {
        self.0.email(teacher, stats).await
    }
}

#[derive(Default)]
struct Post {
    says: VecDeque<Value>,
    mails: Vec<Value>,
}

/// One request: its head and its whole body.
fn request(stream: &mut std::net::TcpStream) -> (String, Vec<u8>) {
    let (mut bytes, mut part) = (Vec::new(), [0; 8192]);
    loop {
        let n = stream.read(&mut part).unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&part[..n]);
        let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8(bytes[..end].to_vec()).unwrap();
        let size: usize = header_of(&head, "content-length").parse().unwrap();
        if bytes.len() >= end + 4 + size {
            return (head, bytes.split_off(end + 4));
        }
    }
}

fn header_of(head: &str, name: &str) -> String {
    let mut lines = head.lines().filter_map(|line| line.split_once(": "));
    let found = lines.find(|(known, _)| known.eq_ignore_ascii_case(name));
    found.map_or_else(String::new, |(_, value)| value.to_owned())
}

/// The stand-in for Resend: a mail as `oracle/db.ts` keeps it, and the scripted answer.
fn resend() -> (String, Arc<Mutex<Post>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let post = Arc::new(Mutex::new(Post::default()));
    let heard = post.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (head, body) = request(&mut stream);
            let mail: Value = serde_json::from_slice(&body).unwrap();
            let to = mail["to"].as_str().or_else(|| mail["to"][0].as_str());
            let headers = &mail["headers"];
            let parts = [
                mail["from"].as_str().unwrap(),
                to.unwrap(),
                mail["subject"].as_str().unwrap(),
                mail["html"].as_str().unwrap(),
                mail["text"].as_str().unwrap(),
                headers["List-Unsubscribe"].as_str().unwrap(),
                headers["List-Unsubscribe-Post"].as_str().unwrap(),
            ];
            let hash: String = Sha256::digest(parts.join("\n"))
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let key = header_of(&head, "idempotency-key");
            let (key, _) = key.rsplit_once(':').unwrap();
            let mut post = heard.lock().unwrap();
            post.mails.push(json!([hash, format!("{key}:DAY")]));
            let says = post
                .says
                .pop_front()
                .unwrap_or_else(|| json!([200, { "id": "m1" }]));
            let body = says[1].to_string();
            let answer = format!(
                "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                says[0],
                body.len()
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    (address, post)
}

async fn execute(admin: &mut PgConnection, sql: &[Value]) {
    for sql in sql {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_typescript_on_equal_rows() {
    let url = std::env::var("SCHOOLS_ASK_RUN_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let (mail_at, post) = resend();
    let settings = [
        ("CRON_SECRET", "word"),
        ("RESEND_API_KEY", "re_test"),
        ("RESEND_BASE_URL", mail_at.as_str()),
    ];
    let cx = cx(&url, &mail_at, &settings);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = ROWS
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let head = lines.next().unwrap();
    let state = head["state"].as_str().unwrap().to_owned();
    let wipe = head["wipe"].as_array().unwrap().clone();
    let mut cases = 0;
    for case in lines {
        let name = &case["name"];
        execute(&mut admin, &wipe).await;
        execute(&mut admin, case["rows"].as_array().unwrap()).await;
        {
            let mut post = post.lock().unwrap();
            post.says = case["says"].as_array().unwrap().clone().into();
            post.mails.clear();
        }
        let at = DbTime::from_millis(case["at"].as_i64().unwrap()).unwrap();
        let dry = !case["query"].as_str().unwrap().is_empty();
        let world = Fixed(Live::of(cx.clone()), at);
        let got = respond(run(&world, excluded_emails(&cx), dry).await).unwrap();
        let got = read(got).await;
        assert_eq!(
            json!([got.0, got.1]),
            json!([case["status"], case["body"]]),
            "{name}"
        );
        assert_eq!(json!(post.lock().unwrap().mails), case["mails"], "{name}");
        let left: String = sqlx::query_scalar(AssertSqlSafe(state.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        assert_eq!(left, case["state"], "{name}");
        cases += 1;
    }
    assert_eq!(cases, 12);

    // Through the route itself, whose clock is the real one: a dry run does not care.
    execute(&mut admin, &wipe).await;
    let got = ask(&cx, Method::GET, "?dryRun=1", Some("Bearer word")).await;
    let body = r#"{"ok":true,"dryRun":true,"eligible":0,"withEmail":0,"owed":0,"wouldAsk":0}"#;
    assert_eq!(got, (200, body.to_owned()));
}
