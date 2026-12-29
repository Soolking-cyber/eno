//! Expected values from `oracle/route.ts`: the TypeScript route, first with a stand-in for the pass, then with the real one on a
//! throwaway database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::teachers_identity_mark_card::load_functions;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-identity-marks-1-gate.jsonl");
const ANSWERS: &str = include_str!("../../tests/fixtures/area-cron-identity-marks-1-answers.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/area-cron-identity-marks-1-db.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn cx(database: &str, next: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(next, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    cx("postgresql://postgres@127.0.0.1:9/none", NOWHERE, secret)
}

async fn told(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(cx: &Cx, method: Method, query: Option<&str>, secret: Option<&str>) -> (u16, String) {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = secret {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    told(Handler::call(service, request.body(Body::empty()).unwrap(), ()).await).await
}

/// The body with `NOW` for a `checkedAt` of the last seconds, as the recording has it.
fn undated(body: &str) -> String {
    let Some((before, after)) = body.split_once(r#""checkedAt":""#) else {
        return body.to_owned();
    };
    let (at, rest) = after.split_once('"').unwrap();
    let millis = js_compat::date::parse(at).unwrap();
    #[allow(clippy::cast_precision_loss)]
    let now = DbTime::now().millis() as f64;
    assert!((now - millis).abs() < 5000.0 && at.len() == 24, "{at}");
    format!(r#"{before}"checkedAt":"NOW"{rest}"#)
}

#[tokio::test]
async fn only_the_timer_starts_a_run_and_dry_means_dry() {
    let (mut cases, mut dry, mut real) = (0, 0, 0);
    for case in lines(GATE) {
        let cx = without_database(case["secret"].as_str());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let (status, body) = ask(&cx, Method::GET, query, header).await;
        // Where TypeScript ran the stand-in, the pass fails here on its first question: it has no database.
        let failed = r#"{"ok":false,"error":"partial_failure","failed":1,"checked":0,"changed":0,"purged":0"#;
        let expected = match case["dry"].as_bool() {
            Some(true) => {
                dry += 1;
                (500, format!(r#"{failed},"shown":0,"dryRun":true}}"#))
            }
            Some(false) => {
                real += 1;
                (500, format!("{failed}}}"))
            }
            None => (
                u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
                case["body"].as_str().unwrap().to_owned(),
            ),
        };
        assert_eq!((status, body), expected, "{case}");
        cases += 1;
    }
    assert_eq!((cases, dry, real), (440, 53, 110));
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = without_database(Some("word"));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), None, Some("Bearer word")).await;
        assert_eq!(got, (status, String::new()), "{method}");
    }
}

#[tokio::test]
async fn any_failure_is_a_500_with_the_counts() {
    let mut cases = 0;
    for case in lines(ANSWERS) {
        let response = match case["counts"].as_array() {
            Some(counts) => {
                let count = |at: usize| usize::try_from(counts[at].as_u64().unwrap()).unwrap();
                let dry = case["dry"] == true;
                let marks = MarksResult {
                    checked: count(0),
                    changed: count(1),
                    purged: count(2),
                    failed: count(3),
                    shown: dry.then(|| count(4)),
                    dry_run: dry.then_some(true),
                };
                answer(&marks, DbTime::now())
            }
            None => unhandled(&Error::Other("down".to_owned())).into_response(),
        };
        let (status, body) = told(response).await;
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(undated(&body), case["body"], "{case}");
        cases += 1;
    }
    assert_eq!(cases, 26);
}

/// Stands in for Next: keeps the paths it was asked to refresh.
#[derive(Clone, Default)]
struct Pages(Arc<Mutex<Vec<Value>>>);

impl Pages {
    async fn open(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let pages = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                pages.answer(BufReader::new(stream)).await;
            }
        });
        url
    }

    async fn answer(&self, mut stream: BufReader<TcpStream>) {
        let mut length = 0;
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap_or(0) < 3 {
                break;
            }
            if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = size.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        let paths = body["paths"].as_array().unwrap().iter().cloned();
        self.0.lock().unwrap().extend(paths);
        let answer = "HTTP/1.1 200 X\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
        let _ = stream.write_all(answer.as_bytes()).await;
    }

    fn take(&self) -> Value {
        std::mem::take(&mut *self.0.lock().unwrap()).into()
    }
}

fn throwaway() -> String {
    let url = std::env::var("ENO_IDENTITY_MARKS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    if let Some(sql) = sql.as_str() {
        let sql = AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(admin).await.unwrap();
    }
}

async fn left(admin: &mut PgConnection, sql: &str) -> Value {
    let rows: String = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(admin)
        .await
        .unwrap();
    serde_json::from_str(&rows).unwrap()
}

/// `ENO_IDENTITY_MARKS_DB="$(fleetdb …)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    let database = throwaway();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    load_functions(&mut admin).await;
    let pages = Pages::default();
    let cx = cx(&database, &pages.open().await, Some("cron-secret"));
    let mut recorded = lines(RUNS);
    let left_sql = recorded.next().unwrap();
    let left_sql = left_sql.as_str().unwrap();
    let mut cases = 0;
    for case in recorded {
        let name = &case["name"];
        for sql in case["sql"].as_array().unwrap() {
            run(&mut admin, sql).await;
        }
        let mut wrong = Vec::new();
        for (at, night) in case["runs"].as_array().unwrap().iter().enumerate() {
            let query = night["query"].as_str();
            // Another save holds this teacher's lock while the second run is on.
            let held = case["held"].as_str().filter(|_| at == 1);
            let lock = |what: &str| {
                held.map(|id| format!("SELECT pg_advisory_{what}(hashtext('teacher:{id}'))"))
            };
            run(&mut admin, &lock("lock").into()).await;
            let (status, body) = ask(&cx, Method::GET, query, Some("Bearer cron-secret")).await;
            run(&mut admin, &lock("unlock").into()).await;
            let got = [
                status.into(),
                undated(&body).into(),
                pages.take(),
                left(&mut admin, left_sql).await,
            ];
            let expected = ["status", "body", "paths", "left"].map(|part| night[part].clone());
            if got != expected {
                wrong.push(format!("{name} {at}: {got:?} is not {expected:?}"));
            }
        }
        run(&mut admin, &case["undo"]).await;
        assert!(wrong.is_empty(), "{wrong:#?}");
        cases += 1;
    }
    assert_eq!(cases, 16);
}

/// The caller hangs up while a save holds the teacher's lock: the card is still written afterwards and its pages are refreshed.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_run_ends_when_the_caller_has_gone() {
    let database = throwaway();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    load_functions(&mut admin).await;
    let mut recorded = lines(RUNS);
    let left_sql = recorded.next().unwrap();
    let left_sql = left_sql.as_str().unwrap();
    let case = recorded
        .find(|case| case["name"] == "verified, no tick yet")
        .unwrap();
    for sql in case["sql"].as_array().unwrap() {
        run(&mut admin, sql).await;
    }
    let teacher = "hashtext('teacher:00000000-0000-4000-8000-000000000001')";
    let lock = format!("SELECT pg_advisory_lock({teacher})");
    run(&mut admin, &lock.into()).await;
    let pages = Pages::default();
    let cx = cx(&database, &pages.open().await, Some("word"));
    let request = ask(&cx, Method::GET, None, Some("Bearer word"));
    let gone = tokio::time::timeout(Duration::from_millis(1500), request).await;
    assert!(gone.is_err(), "the lock holds the run");
    let [before, after] = [0, 1].map(|night| case["runs"][night]["left"].clone());
    assert_eq!(left(&mut admin, left_sql).await, before);
    let unlock = format!("SELECT pg_advisory_unlock({teacher})");
    run(&mut admin, &unlock.into()).await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(left(&mut admin, left_sql).await, after);
    assert_eq!(pages.take(), case["runs"][1]["paths"]);
}
