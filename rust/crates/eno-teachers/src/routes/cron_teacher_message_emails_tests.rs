//! Expected values from `oracle/route.ts`: the TypeScript route with the real Prisma client on the same rows, with a scripted clock and a
//! stand-in for Resend. `MESSAGE_EMAILS_ROUTE_FULL=<file>` takes the full recording.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::future::Future;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;

use super::*;

const GATE: &str =
    include_str!("../../tests/fixtures/area-cron-teacher-message-emails-1-gate.jsonl");
const ROUTE: &str = concat!(
    include_str!("../../tests/fixtures/area-cron-teacher-message-emails-1-route-0.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-message-emails-1-route-1.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-message-emails-1-route-2.jsonl"),
);
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const NO_DATABASE: &str = "postgresql://postgres@127.0.0.1:9/none";

/// Both tests with a database empty the same tables.
static ALONE: AsyncMutex<()> = AsyncMutex::const_new(());

fn cx(database: &str, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let resend = settings.iter().find(|(name, _)| *name == "RESEND_BASE_URL");
    let settings = settings.iter().map(|(k, v)| (k.to_string(), v.to_string()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[resend.map_or(NOWHERE, |(_, url)| *url)]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(cx: &Cx, method: Method, query: &str, secret: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(value) = secret {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    read(Handler::call(service, request.body(Body::empty()).unwrap(), ()).await).await
}

/// Without a key for mails and without a database: a real run ends before it, and a dry run is known by its error.
#[tokio::test]
async fn who_may_start_it() {
    let (mut cases, mut dry) = (0, 0);
    for line in GATE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let secret = case[0].as_str().unwrap_or_default();
        let cx = cx(NO_DATABASE, &[("CRON_SECRET", secret)]);
        let query = case[1].as_str().unwrap();
        let (status, body) = ask(&cx, Method::GET, query, case[2].as_str()).await;
        let mut want = json!([case[3], case[4]]);
        if case[4].as_str().unwrap().contains(r#""dryRun":true"#) {
            want = json!([500, r#"{"error":"internal_error"}"#]);
            dry += 1;
        }
        assert_eq!(json!([status, body]), want, "{line}");
        cases += 1;
    }
    assert_eq!(cases, 171);
    assert!(dry > 10, "{dry}");
}

/// ⛔ HEAD would send the emails in Next.
#[tokio::test]
async fn only_get_starts_a_run() {
    let settings = [("CRON_SECRET", "word"), ("RESEND_API_KEY", "re_test")];
    let cx = cx(NO_DATABASE, &settings);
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

#[tokio::test]
async fn where_the_links_go() {
    let post = |settings: &[(&str, &str)]| Post::of(&cx(NO_DATABASE, settings));
    assert_eq!(post(&[]).origin, "https://eno.vn");
    assert!(post(&[]).tokens.is_none());
    assert_eq!(
        post(&[("NEXT_PUBLIC_APP_URL", "")]).origin,
        "https://eno.vn"
    );
    let own = post(&[
        ("NEXT_PUBLIC_APP_URL", "https://app.test/"),
        ("CRON_SECRET", "word"),
    ]);
    assert_eq!(own.origin, "https://app.test/");
    assert!(own.tokens.is_some());
}

fn sha(value: &Value) -> String {
    let hash = Sha256::digest(js_compat::json::stringify(value).unwrap());
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The scripted world of the recording.
struct Script {
    start: i64,
    clock: Mutex<i64>,
    waits: Mutex<Vec<u64>>,
    sends: Mutex<Vec<Value>>,
    answers: Mutex<std::vec::IntoIter<Value>>,
}

impl Script {
    fn at(start: i64) -> Self {
        Self {
            start,
            clock: Mutex::new(start),
            waits: Mutex::default(),
            sends: Mutex::default(),
            answers: Mutex::default(),
        }
    }

    fn begin(&self, case: &Value) {
        *self.clock.lock().unwrap() = self.start + case["at"].as_i64().unwrap();
        self.waits.lock().unwrap().clear();
        self.sends.lock().unwrap().clear();
        *self.answers.lock().unwrap() = case["answers"].as_array().unwrap().clone().into_iter();
    }
}

impl Clock for Script {
    fn now(&self) -> DbTime {
        DbTime::from_millis(*self.clock.lock().unwrap()).unwrap()
    }

    fn sleep(&self, time: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let ms = u64::try_from(time.as_millis()).unwrap();
        self.waits.lock().unwrap().push(ms);
        *self.clock.lock().unwrap() += i64::try_from(ms).unwrap();
        Box::pin(std::future::ready(()))
    }
}

async fn execute(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().into_iter().flatten() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// The two tables, with times as their distance from the start.
async fn left(admin: &mut PgConnection, start: i64) -> Value {
    let ago = |at: Option<DbTime>| at.map(|at| start - at.millis());
    let number = |id: Uuid| id.as_u128() % 0x100 / 16 * 10 + id.as_u128() % 16;
    let states: Vec<(Uuid, Option<DbTime>, Option<DbTime>, DbTime)> = sqlx::query_as(
        r#"SELECT "profileId", "lastEmailAt", "optedOutAt", "updatedAt" FROM public."TeacherMessageEmailState" ORDER BY 1"#,
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    let states: Value = states
        .into_iter()
        .map(|(p, last, out, changed)| json!([number(p), ago(last), ago(out), ago(Some(changed))]))
        .collect();
    let rows: Vec<(String, Uuid, DbTime, String)> = sqlx::query_as(
        r#"SELECT "conversationId", "profileId", "emailedAt", kind FROM public."TeacherMessageEmailThread" ORDER BY 1"#,
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    let rows: Value = rows
        .into_iter()
        .map(|(id, p, sent, kind)| json!([id, number(p), ago(Some(sent)), kind]))
        .collect();
    json!([states, rows])
}

fn database() -> String {
    let url = std::env::var("MESSAGE_EMAILS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// The login the code under test uses; `MESSAGE_EMAILS_LOGIN` names one that has only the grants of the service.
fn login(url: &str) -> String {
    let Ok(login) = std::env::var("MESSAGE_EMAILS_LOGIN") else {
        return url.to_owned();
    };
    url.replace("://postgres@", &format!("://{login}@"))
}

fn recording() -> (Value, Vec<Value>) {
    let text = std::env::var("MESSAGE_EMAILS_ROUTE_FULL").map_or_else(
        |_| ROUTE.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    (lines.next().unwrap(), lines.collect())
}

fn settings(resend: &str) -> [(&'static str, &str); 4] {
    [
        ("CRON_SECRET", "cron-secret"),
        ("RESEND_API_KEY", "re_test"),
        ("RESEND_BASE_URL", resend),
        // Blocking is on.
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
    ]
}

/// What `drive` in the recording did with the job it was handed.
async fn drive(cx: &Cx, case: &Value, now: i64, admin: &mut PgConnection) -> (Response, Value) {
    let plan = read_plan(cx, now).await.unwrap().emails;
    let job = TeacherMessageJob {
        cx,
        recipients: load_recipients(&cx.db, &plan).await.unwrap(),
        origin: "https://eno.vn",
    };
    let names = json!([job.name(), job.list(), job.key_prefix(), case["at"]]);
    assert_eq!(names, case["drive"]["job"]);
    execute(admin, &case["change"]).await;
    let mut entries = Vec::new();
    for (i, e) in plan.iter().enumerate() {
        assert_eq!(job.profile_id(e), e.person);
        let at = DbTime::from_millis(now + 1000 + i64::try_from(i).unwrap()).unwrap();
        let who = e.person.as_u128() % 16;
        let mail = match job.claim(e, at).await {
            Err(_) => json!("error"),
            Ok(None) => Value::Null,
            Ok(Some(claimed)) => {
                let url = format!("https://eno.vn/u?p={who}&x");
                let mail = job.render(e, &claimed, &url).unwrap();
                if i % 3 != 1 {
                    job.release(e, at, &claimed).await.unwrap();
                }
                json!([mail.subject, sha(&json!([mail.html, mail.text]))])
            }
        };
        entries.push(json!([who, job.address_of(e), mail]));
    }
    let result = &case["drive"]["result"];
    let count = |name: &str| u32::try_from(result[name].as_u64().unwrap()).unwrap();
    let run = MessageEmailRun {
        sent: count("sent"),
        failed: count("failed"),
        invalid: count("invalid"),
        unknown: count("unknown"),
        skipped: count("skipped"),
        stopped: result["stopped"].as_str().map(str::to_owned),
        left: count("left") as usize,
    };
    (answer(plan.len(), run), json!(entries))
}

/// The dry run, and the job as the send loop gets it: addresses, claims, emails, releases and the answer.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_typescript_on_equal_rows() {
    let _alone = ALONE.lock().await;
    let url = database();
    let cx = cx(&login(&url), &settings(NOWHERE));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let (head, cases) = recording();
    let start = head["start"].as_i64().unwrap();
    execute(&mut admin, &head["functions"]).await;
    let post = Post::of(&cx);
    let script = Script::at(start);
    let (mut compared, mut claims) = (0, 0);
    for case in &cases {
        let name = &case["name"];
        execute(&mut admin, &head["empty"]).await;
        execute(&mut admin, &case["rows"]).await;
        script.begin(case);
        let (status, body) = read(run(&cx, &post, true, &script).await.unwrap()).await;
        assert!(body.len() < 200, "{name}");
        assert_eq!(json!([status, body]), case["dry"], "{name}");

        let want = &case["drive"];
        let now = script.now().millis();
        let (response, entries) = drive(&cx, case, now, &mut admin).await;
        execute(&mut admin, &case["undo"]).await;
        assert_eq!(entries, want["entries"], "{name}");
        let (status, body) = read(response).await;
        assert!(body.len() < 200, "{name}");
        assert_eq!(
            json!([status, body]),
            json!([want["status"], want["body"]]),
            "{name}"
        );
        assert_eq!(left(&mut admin, start).await, want["left"], "{name}");
        claims += entries
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e[2].is_array())
            .count();
        compared += 1;
    }
    assert!(compared >= 30 && claims > 40, "{compared} {claims}");

    // The same through the route, at whatever hour it is.
    execute(&mut admin, &head["empty"]).await;
    let one = cases.iter().find(|c| c["name"] == "three teachers");
    execute(&mut admin, &one.unwrap()["rows"]).await;
    let (status, body) = ask(&cx, Method::GET, "?dryRun=1", Some("Bearer cron-secret")).await;
    assert_eq!(status, 200);
    let begin = r#"{"ok":true,"dryRun":true,"unreadThreads":3,"teachers":"#;
    assert!(body.starts_with(begin), "{body}");
    assert!(body.ends_with(r#""tokens":true}"#), "{body}");
}

fn request(stream: &mut TcpStream) -> String {
    let (mut request, mut buffer) = (Vec::new(), [0; 8192]);
    loop {
        let n = stream.read(&mut buffer).unwrap();
        request.extend_from_slice(&buffer[..n]);
        let Some(end) = request.windows(4).position(|w| w == b"\r\n\r\n") else {
            assert!(n > 0, "a request without an end");
            continue;
        };
        let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
        let size = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "));
        if request.len() - end - 4 >= size.unwrap().parse::<usize>().unwrap() || n == 0 {
            return String::from_utf8(request).unwrap();
        }
    }
}

/// Resend as the recording scripted it.
fn stand_in(listener: TcpListener, script: Arc<Script>, admin: Arc<AsyncMutex<PgConnection>>) {
    let runtime = tokio::runtime::Handle::current();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let request = request(&mut stream);
            let (head, body) = request.split_once("\r\n\r\n").unwrap();
            assert!(head.starts_with("POST /emails HTTP/1.1"), "{head}");
            let key = head.lines().find_map(|line| {
                let (name, value) = line.split_once(": ")?;
                name.eq_ignore_ascii_case("idempotency-key")
                    .then_some(value)
            });
            let b: Value = serde_json::from_str(body).unwrap();
            let mut headers: Vec<_> = b["headers"].as_object().unwrap().iter().collect();
            headers.sort_by_key(|(name, _)| *name);
            let hash = sha(&json!([b["html"], b["text"], headers]));
            let now = script.now().millis();
            let sent = json!([b["to"], b["from"], b["subject"], hash, key, now]);
            script.sends.lock().unwrap().push(sent);
            let answer = script.answers.lock().unwrap().next().unwrap_or_default();
            *script.clock.lock().unwrap() += answer[2]["ms"].as_i64().unwrap_or(0);
            runtime.block_on(async {
                execute(&mut *admin.lock().await, &answer[2]["sql"]).await;
            });
            let (status, body) = match answer[0].as_u64() {
                None | Some(0) => (200, json!({ "id": "x" })),
                Some(status) => (
                    status,
                    json!({ "statusCode": status, "name": answer[1], "message": "m" }),
                ),
            };
            let body = body.to_string();
            let after = answer[2]["after"]
                .as_u64()
                .map(|s| format!("retry-after: {s}\r\n"));
            let after = after.unwrap_or_default();
            let answer = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n{after}connection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
}

/// The whole run with the real loop and the real mailer.
#[tokio::test]
#[ignore = "needs a throwaway database, and send_message_emails of shared:lib/teachers#4, which is todo!() until then"]
async fn a_whole_run_as_typescript() {
    let _alone = ALONE.lock().await;
    let url = database();
    let admin = PgConnection::connect(&url).await.unwrap();
    let admin = Arc::new(AsyncMutex::new(admin));
    let (head, cases) = recording();
    let start = head["start"].as_i64().unwrap();
    execute(&mut *admin.lock().await, &head["functions"]).await;
    let script = Arc::new(Script::at(start));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let resend = format!("http://{}", listener.local_addr().unwrap());
    stand_in(listener, script.clone(), admin.clone());
    let cx = cx(&login(&url), &settings(&resend));
    let post = Post::of(&cx);
    for case in &cases {
        let (name, want) = (&case["name"], &case["run"]);
        {
            let mut admin = admin.lock().await;
            execute(&mut admin, &head["empty"]).await;
            execute(&mut admin, &case["rows"]).await;
        }
        script.begin(case);
        let (status, body) = read(run(&cx, &post, false, &*script).await.unwrap()).await;
        let mut admin = admin.lock().await;
        execute(&mut admin, &case["undo"]).await;
        assert_eq!(
            json!([status, body]),
            json!([want["status"], want["body"]]),
            "{name}"
        );
        assert_eq!(
            json!(*script.sends.lock().unwrap()),
            want["sends"],
            "{name}"
        );
        assert_eq!(
            json!(*script.waits.lock().unwrap()),
            want["waits"],
            "{name}"
        );
        let took = script.now().millis() - start - case["at"].as_i64().unwrap();
        assert_eq!(json!(took), want["took"], "{name}");
        assert_eq!(left(&mut admin, start).await, want["left"], "{name}");
    }
    assert!(cases.len() >= 30, "{}", cases.len());
}
