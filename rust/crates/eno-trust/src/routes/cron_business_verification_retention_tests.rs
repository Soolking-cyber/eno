//! Expected values from `oracle/route.ts`: the TypeScript route, first with a stand-in for the sweep, then with the real one on a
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
use eno_fetch::{Fetch, HangUp, storage::Storage};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use super::*;

const GATE: &str =
    include_str!("../../tests/fixtures/area-cron-business-verification-retention-1-gate.jsonl");
const ANSWERS: &str =
    include_str!("../../tests/fixtures/area-cron-business-verification-retention-1-answers.jsonl");
const RUNS: &str =
    include_str!("../../tests/fixtures/area-cron-business-verification-retention-1-db.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn cx(database: &str, files: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    let storage = Storage::new("https://files.example.test", Some(files), "files-only");
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: Some(storage.unwrap()),
        config: Arc::new(Config::new(secret)),
    }
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    cx("postgresql://postgres@127.0.0.1:9/none", NOWHERE, secret)
}

async fn ask(cx: &Cx, method: Method, query: Option<&str>, secret: Option<&str>) -> (u16, String) {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = secret {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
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
async fn only_the_timer_starts_a_run() {
    let (mut cases, mut started) = (0, 0);
    for case in lines(GATE) {
        let cx = without_database(case["secret"].as_str());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let (status, body) = ask(&cx, Method::GET, query, header).await;
        // Where TypeScript ran the stand-in, the sweep fails here: it has no database.
        let runs = case["calls"] == 1;
        let expected = if runs {
            (500, r#"{"error":"internal_error"}"#)
        } else {
            (
                u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
                case["body"].as_str().unwrap(),
            )
        };
        assert_eq!((status, body.as_str()), expected, "{case}");
        cases += 1;
        started += usize::from(runs);
    }
    assert_eq!((cases, started), (133, 19));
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
async fn anything_left_over_is_a_500_with_the_counts() {
    let mut cases = 0;
    for case in lines(ANSWERS) {
        let (status, body) = match case["counts"].as_array() {
            Some(counts) => {
                let count = |at: usize| counts[at].as_i64().unwrap();
                let sweep = RetentionSweep {
                    swept: count(0),
                    failed: count(1),
                    malformed: count(2),
                    skipped_non_terminal: count(3),
                    remaining: count(4),
                };
                let (status, body) = answer(&sweep, DbTime::now());
                (status, js_compat::json::stringify(&body).unwrap())
            }
            None => {
                let answer = unhandled(&Error::Other("down".to_owned())).into_response();
                let status = answer.status();
                let body = to_bytes(answer.into_body(), 10_000).await.unwrap();
                (status, String::from_utf8(body.to_vec()).unwrap())
            }
        };
        assert_eq!(u64::from(status.as_u16()), case["status"], "{case}");
        assert_eq!(undated(&body), case["body"], "{case}");
        cases += 1;
    }
    assert_eq!(cases, 51);
}

/// What the process writes to stderr while this one test runs: the logger writes there itself, past the test harness.
fn logged_by(test: &str) -> Vec<Value> {
    let (_, module) = module_path!().split_once("::").unwrap();
    let run = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{test}"), "--nocapture"])
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    let text = String::from_utf8(run.stderr).unwrap();
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// The recording holds the log lines of the route as `op path method`; only the run that threw has one.
#[test]
fn a_run_that_breaks_is_logged_as_typescript_does() {
    let recorded: Vec<Value> = lines(ANSWERS)
        .flat_map(|case| case["ops"].as_array().unwrap().clone())
        .collect();
    let word = |line: &Value, name: &str| line[name].as_str().unwrap().to_owned();
    let logged: Vec<Value> = logged_by("anything_left_over_is_a_500_with_the_counts")
        .iter()
        .map(|line| {
            assert_eq!(line["severity"], "ERROR");
            [word(line, "op"), word(line, "path"), word(line, "method")]
                .join(" ")
                .into()
        })
        .collect();
    assert_eq!(recorded.len(), 1);
    assert_eq!(logged, recorded);
}

/// Stands in for the storage: keeps the names it was asked to delete, each list behind the name of its bucket.
#[derive(Clone, Default)]
struct Files {
    removed: Arc<Mutex<Vec<Value>>>,
    fails: bool,
    slow: bool,
}

impl Files {
    async fn open(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let files = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                files.answer(BufReader::new(stream)).await;
            }
        });
        url
    }

    async fn answer(&self, mut stream: BufReader<TcpStream>) {
        let (mut first, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap_or(0) < 3 {
                break;
            }
            if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = size.trim().parse().unwrap();
            }
            if first.is_empty() {
                first = line;
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        let bucket = first
            .strip_prefix("DELETE /storage/v1/object/")
            .and_then(|rest| rest.split(' ').next());
        let mut asked = vec![Value::from(bucket.unwrap())];
        asked.extend(body["prefixes"].as_array().unwrap().iter().cloned());
        self.removed.lock().unwrap().push(asked.into());
        if self.slow {
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
        let (status, answer) = if self.fails {
            (500, r#"{"message":"down"}"#)
        } else {
            (200, "[]")
        };
        let size = answer.len();
        let answer = format!(
            "HTTP/1.1 {status} X\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n{answer}"
        );
        let _ = stream.write_all(answer.as_bytes()).await;
    }
}

fn throwaway() -> String {
    let url = std::env::var("ENO_BV_RETENTION_DB").unwrap();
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

/// `ENO_BV_RETENTION_DB="$(fleetdb …)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    let database = throwaway();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let mut recorded = lines(RUNS);
    let left_sql = recorded.next().unwrap();
    let left_sql = left_sql.as_str().unwrap();
    let mut cases = 0;
    for case in recorded {
        let name = &case["name"];
        for sql in case["sql"].as_array().unwrap() {
            run(&mut admin, sql).await;
        }
        let files = Files {
            fails: case["storage"] == "fails",
            ..Files::default()
        };
        let cx = cx(&database, &files.open().await, Some("cron-secret"));
        let (status, body) = ask(&cx, Method::GET, None, Some("Bearer cron-secret")).await;
        run(&mut admin, &case["undo"]).await;
        assert_eq!(u64::from(status), case["status"], "{name} {body}");
        assert_eq!(undated(&body), case["body"], "{name}");
        let removed = files.removed.lock().unwrap().clone();
        assert_eq!(Value::from(removed), case["removed"], "{name}");
        assert_eq!(left(&mut admin, left_sql).await, case["left"], "{name}");
        cases += 1;
    }
    assert_eq!(cases, 22);
}

/// The caller hangs up while the storage deletes: the row must not go on naming files that are gone.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_run_ends_when_the_caller_has_gone() {
    let database = throwaway();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    for sql in [
        r#"TRUNCATE "SellerVerification", "Seller", "Profile" CASCADE"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('s1', 'S')"#,
        r#"INSERT INTO "SellerVerification" (id, "sellerId", status, documents, "retentionUntil", "updatedAt") VALUES
           ('a', 's1', 'approved', '[{"kind":"bank","path":"p/1","mime":"image/png"}]', '2026-01-01', '2026-01-01')"#,
    ] {
        run(&mut admin, &sql.into()).await;
    }
    let files = Files {
        slow: true,
        ..Files::default()
    };
    let cx = cx(&database, &files.open().await, Some("word"));
    let request = ask(&cx, Method::GET, None, Some("Bearer word"));
    let gone = tokio::time::timeout(Duration::from_millis(400), request).await;
    assert!(gone.is_err(), "the storage holds the run");
    let papers = r#"SELECT documents::text FROM "SellerVerification""#;
    assert_ne!(left(&mut admin, papers).await, json!([]));
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(left(&mut admin, papers).await, json!([]));
    assert_eq!(files.removed.lock().unwrap().len(), 1);
}
