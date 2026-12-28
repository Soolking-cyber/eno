//! Expected values from `oracle/route.ts`: the TypeScript route with the real Prisma client on the same rows, with a scripted clock and
//! scripted answers of the mail service. `MATCH_EMAILS_ROUTE_FULL=<file>` takes the full recording.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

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
use tokio::sync::Mutex as AsyncMutex;

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-teacher-match-emails-1-gate.jsonl");
const ROUTE: &str = concat!(
    include_str!("../../tests/fixtures/area-cron-teacher-match-emails-1-route-0.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-match-emails-1-route-1.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-match-emails-1-route-2.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-match-emails-1-route-3.jsonl"),
);
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const ORIGIN: &str = "https://eno.vn";

fn cx(database: &str, fetch: &str, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = settings.iter().map(|(k, v)| (k.to_string(), v.to_string()));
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

/// Without a key for mails, so that nothing after the checks happens.
#[tokio::test]
async fn who_may_start_it() {
    let mut cases = 0;
    for line in GATE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let secret = case[0].as_str().unwrap_or_default();
        let cx = cx(
            "postgresql://postgres@127.0.0.1:9/none",
            NOWHERE,
            &[("CRON_SECRET", secret)],
        );
        let query = case[1].as_str().unwrap();
        let (status, body) = ask(&cx, Method::GET, query, case[2].as_str()).await;
        assert_eq!(json!([status, body]), json!([case[3], case[4]]), "{line}");
        cases += 1;
    }
    assert_eq!(cases, 157);
}

/// ⛔ HEAD would send the emails in Next.
#[tokio::test]
async fn only_get_starts_a_run() {
    let settings = [("CRON_SECRET", "word"), ("RESEND_API_KEY", "re_test")];
    let cx = cx("postgresql://postgres@127.0.0.1:9/none", NOWHERE, &settings);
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

/// The keys of the note, which `route.test.ts` checks too.
#[test]
fn one_key_for_a_teacher_in_a_run() {
    let start = DbTime::from_millis(1_791_774_000_000).unwrap();
    let ids = ["t1-m1", "t1-m0"].map(str::to_owned);
    assert_eq!(
        idempotency_key(start, "t1", &ids),
        "teacher-matches/1791774000000/t1/86119e97aa56c10003e10988c3e3d09f0abf7aa0e665d5af30f3bd928e4be8db"
    );
}

fn sha(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

fn key() -> UnsubscribeKey {
    UnsubscribeKey::from_env(|name| (name == "CRON_SECRET").then_some("cron-secret")).unwrap()
}

/// The scripted world of the recording.
struct Script {
    clock: Mutex<i64>,
    waits: Mutex<Vec<u64>>,
    sends: Mutex<Vec<Value>>,
    answers: Mutex<std::vec::IntoIter<Value>>,
    admin: Arc<AsyncMutex<PgConnection>>,
    key: UnsubscribeKey,
}

impl Script {
    fn new(start: i64, answers: Vec<Value>, admin: Arc<AsyncMutex<PgConnection>>) -> Self {
        Self {
            clock: Mutex::new(start),
            waits: Mutex::default(),
            sends: Mutex::default(),
            answers: Mutex::new(answers.into_iter()),
            admin,
            key: key(),
        }
    }
}

impl World for Script {
    fn now(&self) -> DbTime {
        DbTime::from_millis(*self.clock.lock().unwrap()).unwrap()
    }
    async fn sleep(&self, time: Duration) {
        let ms = u64::try_from(time.as_millis()).unwrap();
        self.waits.lock().unwrap().push(ms);
        *self.clock.lock().unwrap() += i64::try_from(ms).unwrap();
    }
    fn token(&self, profile: Uuid) -> Option<String> {
        self.key.mint(&profile.to_string())
    }
    async fn send(&self, m: &MailMessage, key: &str, after_unknown: bool) -> OnceResult {
        let hash = sha(&js_compat::json::stringify(&json!([m.html, m.text, m.headers])).unwrap());
        let now = self.now().millis();
        let sent = json!([m.to, m.subject, hash, key, after_unknown, now]);
        self.sends.lock().unwrap().push(sent);
        let answer = self.answers.lock().unwrap().next().unwrap_or_default();
        *self.clock.lock().unwrap() += answer["ms"].as_i64().unwrap_or(0);
        if let Some(sql) = answer["sql"].as_array() {
            execute(&mut *self.admin.lock().await, sql).await;
        }
        OnceResult {
            outcome: match answer["outcome"].as_str() {
                None => OnceOutcome::Sent,
                Some("refused") => OnceOutcome::Refused,
                Some("unknown") => OnceOutcome::Unknown,
                Some(other) => panic!("{other}"),
            },
            stop_run: answer["stopRun"] == true,
            name: answer["name"].as_str().map(str::to_owned),
            retry_after_ms: answer["retryAfterMs"].as_f64(),
        }
    }
}

async fn execute(admin: &mut PgConnection, sql: &[Value]) {
    for sql in sql {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// `[id, emailedAt]` of every match.
async fn left(admin: &mut PgConnection) -> Value {
    let rows: Vec<(String, Option<DbTime>)> =
        sqlx::query_as(r#"SELECT id, "emailedAt" FROM public."TeacherJobMatch" ORDER BY id"#)
            .fetch_all(admin)
            .await
            .unwrap();
    let rows = rows
        .iter()
        .map(|(id, at)| json!([id, at.map(DbTime::millis)]));
    rows.collect()
}

fn database() -> String {
    let url = std::env::var("MATCH_EMAILS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// The login the code under test uses; `MATCH_EMAILS_LOGIN` names one that has only the grants of the service.
fn login(url: &str) -> String {
    let Ok(login) = std::env::var("MATCH_EMAILS_LOGIN") else {
        return url.to_owned();
    };
    url.replace("://postgres@", &format!("://{login}@"))
}

fn recording() -> (Value, Vec<Value>) {
    let text = std::env::var("MATCH_EMAILS_ROUTE_FULL").map_or_else(
        |_| ROUTE.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    (lines.next().unwrap(), lines.collect())
}

/// One test, since all of it empties the same tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_typescript_on_equal_rows() {
    let url = database();
    let login = login(&url);
    let cx_off = cx(&login, NOWHERE, &[("CRON_SECRET", "word")]);
    let db = &cx_off.db;
    let admin = PgConnection::connect(&url).await.unwrap();
    let admin = Arc::new(AsyncMutex::new(admin));
    let (head, cases) = recording();
    let start = head["start"].as_i64().unwrap();
    let empty = head["empty"].as_array().unwrap();
    let mut compared = 0;
    for case in &cases {
        let name = &case["name"];
        let mut seed = empty.clone();
        seed.extend(case["rows"].as_array().unwrap().clone());
        execute(&mut *admin.lock().await, &seed).await;
        let answers = case["answers"].as_array().unwrap().clone();
        let script = Script::new(start, answers, admin.clone());
        let mut unclear = 0;
        let got = if case["mail"] == false {
            ask(&cx_off, Method::GET, "", Some("Bearer word")).await
        } else {
            match run(db, &script, ORIGIN).await {
                Ok(counts) => {
                    unclear = counts.unknown;
                    read(answer(counts)).await
                }
                Err(error) => read(unhandled(&error).into_response()).await,
            }
        };
        let mut admin = admin.lock().await;
        execute(&mut admin, case["undo"].as_array().unwrap()).await;
        assert_eq!(
            json!([got.0, got.1]),
            json!([case["status"], case["body"]]),
            "{name}"
        );
        assert!(got.1.len() < 200, "{name}");
        assert_eq!(
            json!(*script.sends.lock().unwrap()),
            case["sends"],
            "{name}"
        );
        // TypeScript hands `setTimeout` a fraction, which that cuts off.
        let waits = case["waits"].as_array().unwrap().iter();
        let waits: Vec<u64> = waits.map(|ms| ms.as_f64().unwrap() as u64).collect();
        assert_eq!(*script.waits.lock().unwrap(), waits, "{name}");
        assert_eq!(left(&mut admin).await, case["left"], "{name}");
        if got.1.contains("rules") {
            assert_eq!(unclear, case["logs"].as_array().unwrap().len(), "{name}");
        }
        compared += 1;
    }
    assert!(compared >= 45, "{compared}");

    let case = |name: &str| cases.iter().find(|case| case["name"] == name).unwrap();
    let mut two = empty.clone();
    two.extend(case("two teachers")["rows"].as_array().unwrap().clone());

    // Another run holds the first teacher's rows, not yet committed when this one reads them: the claim waits for it and takes nothing.
    execute(&mut *admin.lock().await, &two).await;
    let mut other = PgConnection::connect(&url).await.unwrap();
    let mut holding = other.begin().await.unwrap();
    sqlx::query(r#"UPDATE public."TeacherJobMatch" SET "emailedAt" = $1 WHERE id = 't1-m0'"#)
        .bind(DbTime::from_millis(start + 3).unwrap())
        .execute(&mut *holding)
        .await
        .unwrap();
    let script = Script::new(start, Vec::new(), admin.clone());
    let release = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(script.sends.lock().unwrap().is_empty());
        holding.commit().await.unwrap();
    };
    let (counts, ()) = tokio::join!(run(db, &script, ORIGIN), release);
    let counts = counts.unwrap();
    assert_eq!((counts.sent, counts.skipped), (1, 1));
    assert_eq!(
        left(&mut *admin.lock().await).await,
        json!([["t1-m0", start + 3], ["t1-m1", null], ["t2-m0", start]])
    );

    // Two runs at once: nobody gets two emails.
    for _ in 0..10 {
        execute(&mut *admin.lock().await, &two).await;
        let (a, b) = (
            Script::new(start, Vec::new(), admin.clone()),
            Script::new(start + 1, Vec::new(), admin.clone()),
        );
        let (x, y) = tokio::join!(run(db, &a, ORIGIN), run(db, &b, ORIGIN));
        assert!(x.is_ok() && y.is_ok());
        let sends = [a, b].map(|s| s.sends.into_inner().unwrap());
        let mut to: Vec<String> = sends.concat().iter().map(|s| s[0].to_string()).collect();
        let all = to.len();
        to.sort();
        to.dedup();
        assert_eq!(all, to.len());
    }

    through_the_route(&login, &two, &admin).await;

    // The service stops: nobody else is claimed.
    execute(&mut *admin.lock().await, &two).await;
    db.stop_jobs();
    let script = Script::new(start, Vec::new(), admin.clone());
    let got = read(answer(run(db, &script, ORIGIN).await.unwrap())).await;
    let body = r#"{"ok":false,"rules":"teacher-match-emails/v2","teachers":2,"sent":0,"failed":0,"unknown":0,"skipped":0,"stopped":"service_stop","left":2}"#;
    assert_eq!(got, (500, body.to_owned()));
    assert!(script.sends.lock().unwrap().is_empty());
}

/// The whole route, with a stand-in for Resend that takes everything: the real clock, token and mailer.
async fn through_the_route(url: &str, seed: &[Value], admin: &AsyncMutex<PgConnection>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let resend = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut request, mut buffer) = (Vec::new(), [0; 8192]);
            loop {
                let n = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&request).into_owned();
                let whole = text.split_once("\r\n\r\n").is_some_and(|(head, _)| {
                    let head = head.to_lowercase();
                    let size = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length: "));
                    let start = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                    request.len() - start >= size.unwrap().parse::<usize>().unwrap()
                });
                if whole || n == 0 {
                    heard.lock().unwrap().push(text);
                    break;
                }
            }
            let answer = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 10\r\nconnection: close\r\n\r\n{\"id\":\"1\"}";
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    let mut admin = admin.lock().await;
    execute(&mut admin, seed).await;
    // The rows are of the recording's day; here the clock is the real one.
    sqlx::raw_sql(r#"UPDATE "TeacherJobMatch" SET "createdAt" = now(); UPDATE "TeacherProfile" SET "matchEmailOptInAt" = '2026-10-09'"#)
        .execute(&mut *admin)
        .await
        .unwrap();
    let settings = [
        ("CRON_SECRET", "cron-secret"),
        ("RESEND_API_KEY", "re_test"),
        ("RESEND_BASE_URL", resend.as_str()),
        ("NEXT_PUBLIC_APP_URL", "https://app.test"),
    ];
    let cx = cx(url, &resend, &settings);
    let got = ask(&cx, Method::GET, "", Some("Bearer cron-secret")).await;
    let body = r#"{"ok":true,"rules":"teacher-match-emails/v2","teachers":2,"sent":2,"failed":0,"unknown":0,"skipped":0}"#;
    assert_eq!(got, (200, body.to_owned()));
    let asked = asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2);
    let profile = "00000000-0000-4000-8000-000000000001";
    let token = key().mint(profile).unwrap();
    let (head, body) = asked[0].split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("POST /emails HTTP/1.1"), "{head}");
    assert!(
        head.to_lowercase()
            .contains("\r\nidempotency-key: teacher-matches/"),
        "{head}"
    );
    let body: Value = serde_json::from_str(body).unwrap();
    assert_eq!(body["to"], "p1@example.test");
    assert_eq!(
        body["headers"],
        json!({
            "List-Unsubscribe": format!("<https://app.test/api/unsubscribe?token={token}&list=teacher-matches>"),
            "List-Unsubscribe-Post": "List-Unsubscribe=One-Click",
        })
    );
    let now = DbTime::now().millis();
    let rows = left(&mut admin).await;
    for row in rows.as_array().unwrap() {
        let at = row[1].as_i64().unwrap();
        assert!((now - 60_000..=now).contains(&at), "{row}");
    }
}
