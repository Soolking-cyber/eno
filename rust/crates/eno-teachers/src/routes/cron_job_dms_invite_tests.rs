//! Expected values from `oracle/route.ts`: the TypeScript route without a database, then with a scripted clock and stand-ins for the
//! claims, then as it is on a throwaway database.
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
use eno_db::{DbConfig, LockKey, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-job-dms-invite-1-gate.jsonl");
const QUIET: &str = include_str!("../../tests/fixtures/area-cron-job-dms-invite-1-quiet.jsonl");
const LOOP: &str = include_str!("../../tests/fixtures/area-cron-job-dms-invite-1-loop.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/area-cron-job-dms-invite-1-db.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
/// 10:00 and 21:00 in Vietnam on 20 October 2026.
const DAY: i64 = 1_792_465_200_000;
const NIGHT: i64 = DAY + 11 * 3_600_000;

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn cx(database: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    cx("postgresql://postgres@127.0.0.1:9/none", secret)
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

#[tokio::test]
async fn only_the_timer_starts_a_run() {
    let (mut cases, mut started) = (0, 0);
    for case in lines(GATE) {
        let cx = without_database(case["secret"].as_str());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let (status, body) = ask(&cx, Method::GET, query, header).await;
        let recorded = (
            u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
            case["body"].as_str().unwrap(),
        );
        // Where TypeScript began to count, there is no database here.
        let runs = case["calls"] == 1;
        let expected = if runs {
            (500, r#"{"error":"internal_error"}"#)
        } else {
            recorded
        };
        assert_eq!((status, body.as_str()), expected, "{case}");
        // The query without a fragment, which no browser or curl sends.
        let query = query.and_then(|q| q.split('#').next()).unwrap_or_default();
        match (recorded.0, read_dry_run(query)) {
            (401, _) | (400, None) => {}
            (200, Some(dry)) => assert_eq!(dry, recorded.1.contains("dryRun"), "{case}"),
            (_, read) => panic!("{read:?} {case}"),
        }
        cases += 1;
        started += usize::from(runs);
    }
    assert_eq!((cases, started), (160, 42));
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

/// The line goes to the stderr of the process, so the test starts itself again and reads it there.
#[tokio::test]
async fn an_error_is_logged_when_the_caller_has_left() {
    const NAME: &str =
        "routes::cron_job_dms_invite::tests::an_error_is_logged_when_the_caller_has_left";
    const CHILD: &str = "ENO_CRON_CALLER_LEFT";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let (said, log) = (
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr),
        );
        assert!(said.contains("1 passed"), "{said}{log}");
        assert_eq!(log.matches("route.unhandled").count(), 1, "{log}");
        return;
    }
    // A database that takes the call and breaks it off once the caller has left.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (left, gone) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let call = listener.accept();
        let _ = gone.recv();
        drop(call);
    });
    let cx = cx(
        &format!("postgresql://postgres@{address}/none"),
        Some("word"),
    );
    let call = ask(&cx, Method::GET, None, Some("Bearer word"));
    let answer = tokio::time::timeout(Duration::from_millis(300), call).await;
    assert!(answer.is_err());
    left.send(()).unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

#[test]
fn quiet_from_21_to_8_in_vietnam() {
    let moments = lines(QUIET).next().unwrap();
    let moments = moments.as_array().unwrap();
    for moment in moments {
        let at = moment[0].as_i64().unwrap();
        assert_eq!(invite_is_quiet(at), moment[1], "{at}");
    }
    assert_eq!(moments.len(), 438);
}

/// The stand-ins of the recording: `outcomes` has a letter for each teacher, y(es), n(o) or e(rror).
struct Script {
    eligible: Option<i64>,
    outcomes: Option<Vec<char>>,
    /// Looks at the clock before 21:00.
    night: Option<u64>,
    /// Claims before the service stops.
    stop: Option<usize>,
    looks: Mutex<u64>,
    claims: Mutex<String>,
}

fn down() -> DbError {
    sqlx::Error::PoolClosed.into()
}

impl Desk for Script {
    fn now_ms(&self) -> i64 {
        let mut looks = self.looks.lock().unwrap();
        *looks += 1;
        match self.night {
            Some(night) if *looks > night => NIGHT,
            _ => DAY,
        }
    }
    fn is_stopping(&self) -> bool {
        self.stop == Some(self.claims.lock().unwrap().len())
    }
    async fn count(&self) -> Result<i64, DbError> {
        self.eligible.ok_or_else(down)
    }
    async fn load(&self) -> Result<Vec<Uuid>, DbError> {
        let teachers = self.outcomes.as_ref().ok_or_else(down)?.len();
        Ok((0..teachers as u128).map(Uuid::from_u128).collect())
    }
    async fn claim(&self, profile: Uuid) -> Result<bool, DbError> {
        let teacher = usize::try_from(profile.as_u128()).unwrap();
        let outcome = self.outcomes.as_ref().unwrap()[teacher];
        self.claims.lock().unwrap().push(outcome);
        if outcome == 'e' {
            Err(down())
        } else {
            Ok(outcome == 'y')
        }
    }
}

/// `3y1n` is `yyyn`; a text without numbers is itself.
fn unpacked(text: &str) -> String {
    let (mut out, mut times) = (String::new(), 0);
    for c in text.chars() {
        if let Some(digit) = c.to_digit(10) {
            times = times * 10 + digit as usize;
        } else {
            out.extend(std::iter::repeat_n(c, times.max(1)));
            times = 0;
        }
    }
    out
}

#[tokio::test]
async fn counts_as_typescript_does() {
    let mut cases = 0;
    for case in lines(LOOP) {
        let desk = Script {
            eligible: case["eligible"].as_i64(),
            outcomes: case["outcomes"]
                .as_str()
                .map(|o| unpacked(o).chars().collect()),
            night: case["night"].as_u64(),
            stop: None,
            looks: Mutex::default(),
            claims: Mutex::default(),
        };
        let (status, body) = match run(&desk, case["dry"] == true).await {
            Ok(answer) => {
                let (status, body) = answer.unwrap();
                (status.as_u16(), js_compat::json::stringify(&body).unwrap())
            }
            Err(error) => {
                assert_eq!(
                    case["unhandled"],
                    json!([format!("route.unhandled {PATH} GET")])
                );
                let answer = unhandled(&error).into_response();
                let status = answer.status().as_u16();
                let body = to_bytes(answer.into_body(), 10_000).await.unwrap();
                (status, String::from_utf8(body.to_vec()).unwrap())
            }
        };
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"], "{case}");
        assert!(body.len() < 200, "{body}");
        let claims = unpacked(case["claims"].as_str().unwrap());
        assert_eq!(*desk.claims.lock().unwrap(), claims, "{case}");
        cases += 1;
    }
    assert_eq!(cases, 274);
}

#[tokio::test]
async fn a_stop_of_the_service_ends_the_run_between_two_teachers() {
    let desk = |stop| Script {
        eligible: Some(3),
        outcomes: Some(vec!['y'; 3]),
        night: None,
        stop: Some(stop),
        looks: Mutex::default(),
        claims: Mutex::default(),
    };
    let stopped = desk(2);
    assert_eq!(run(&stopped, false).await.unwrap(), None);
    assert_eq!(*stopped.claims.lock().unwrap(), "yy");
    // Too late to matter: everybody was looked at.
    assert!(run(&desk(3), false).await.unwrap().is_some());
}

/// The database with the clock of the recording.
#[derive(Clone)]
struct ByDay(Db);

impl Desk for ByDay {
    fn now_ms(&self) -> i64 {
        DAY
    }
    fn is_stopping(&self) -> bool {
        false
    }
    async fn count(&self) -> Result<i64, DbError> {
        self.0.count().await
    }
    async fn load(&self) -> Result<Vec<Uuid>, DbError> {
        self.0.load().await
    }
    async fn claim(&self, profile: Uuid) -> Result<bool, DbError> {
        self.0.claim(profile).await
    }
}

fn throwaway() -> String {
    let url = std::env::var("ENO_JOB_DMS_INVITE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

/// The tests share the database: the second waits here until the first has closed its connection.
async fn admin(database: &str) -> PgConnection {
    let mut admin = PgConnection::connect(database).await.unwrap();
    let wait = sqlx::raw_sql("SELECT pg_advisory_lock(1)");
    wait.execute(&mut admin).await.unwrap();
    admin
}

async fn settle(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().into_iter().flatten() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

async fn left(admin: &mut PgConnection, sql: &str) -> Value {
    let rows: String = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(admin)
        .await
        .unwrap();
    serde_json::from_str(&rows).unwrap()
}

fn teacher(number: u128) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{number:012}")).unwrap()
}

/// `ENO_JOB_DMS_INVITE_DB="$(fleetdb …)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    let database = throwaway();
    let cx = cx(&database, Some("word"));
    let desk = ByDay(cx.db.clone());
    let mut admin = admin(&database).await;
    let mut recorded = lines(RUNS);
    let first = recorded.next().unwrap();
    let left_sql = first["left"].as_str().unwrap();
    let (mut runs, mut claims) = (0, 0);
    for case in recorded {
        let name = &case["name"];
        settle(&mut admin, &first["clear"]).await;
        settle(&mut admin, &case["sql"]).await;
        if let Some(expected) = case["claims"].as_array() {
            for (number, expected) in [1, 1, 2].into_iter().zip(expected) {
                let got = claim_and_invite(&cx.db, teacher(number)).await.unwrap();
                assert_eq!(got, *expected, "{name}");
            }
            assert_eq!(left(&mut admin, left_sql).await, case["left"], "{name}");
            claims += 1;
            continue;
        }
        if let Some(before) = case["before"].as_array() {
            assert_eq!(count_invite_candidates(&cx.db).await.unwrap(), before[0]);
            let next = load_invite_candidates(&cx.db, 5).await.unwrap();
            let expected = before[1].as_array().unwrap().iter();
            let expected = expected.map(|n| teacher(n.as_u64().unwrap().into()));
            assert_eq!(next, expected.collect::<Vec<_>>(), "{name}");
        }
        let dry = read_dry_run(case["query"].as_str().unwrap_or_default()).unwrap();
        for (status, body) in [
            (&case["status"], &case["body"]),
            (&case["again"][0], &case["again"][1]),
        ] {
            let answer = run(&desk, dry).await.map(Option::unwrap);
            let (got, text) = answer.unwrap_or_else(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "internal_error" }),
                )
            });
            assert_eq!(u64::from(got.as_u16()), *status, "{name} {text}");
            assert_eq!(js_compat::json::stringify(&text).unwrap(), *body, "{name}");
        }
        settle(&mut admin, &case["undo"]).await;
        assert_eq!(left(&mut admin, left_sql).await, case["left"], "{name}");
        runs += 1;
    }
    assert_eq!((runs, claims), (36, 21));

    // Two runs at once: each teacher gets one bell, and both runs together count each teacher once.
    settle(&mut admin, &first["clear"]).await;
    let many = (1..=40).map(|n| {
        format!("SELECT fleet_teacher({n}, 'l{n}', 'live', 'active', true, '2026-01-01', NULL)")
    });
    settle(&mut admin, &many.collect()).await;
    let (a, b) = tokio::join!(run(&desk, false), run(&desk, false));
    let (a, b) = (a.unwrap().unwrap().1, b.unwrap().unwrap().1);
    let sum = a["invited"].as_i64().unwrap() + b["invited"].as_i64().unwrap();
    assert_eq!(
        (sum, &a["failed"], &b["failed"]),
        (40, &json!(0), &json!(0))
    );
    let bells = r#"SELECT json_build_array(count(*), count(DISTINCT "recipientId"))::text FROM "Notification""#;
    assert_eq!(left(&mut admin, bells).await, json!([40, 40]));

    // The whole route at the hour it is now, dry and then for real.
    settle(&mut admin, &first["clear"]).await;
    settle(
        &mut admin,
        &json!(["SELECT fleet_teacher(1, 'l1', 'live', 'active', true, '2026-01-01', NULL)"]),
    )
    .await;
    let quiet = invite_is_quiet(DbTime::now().millis());
    let got = ask(&cx, Method::GET, Some("dryRun=1"), Some("Bearer word")).await;
    let would = i32::from(!quiet);
    let body = format!(
        r#"{{"ok":true,"dryRun":true,"eligible":1,"wouldInvite":{would},"quiet":{quiet}}}"#
    );
    assert_eq!(got, (200, body));
    let got = ask(&cx, Method::GET, None, Some("Bearer word")).await;
    let body = if quiet {
        r#"{"ok":true,"invited":0,"left":1,"stopped":"quiet"}"#
    } else {
        r#"{"ok":true,"invited":1,"skipped":0,"failed":0,"left":0}"#
    };
    assert_eq!(got, (200, body.to_owned()));
    assert_eq!(left(&mut admin, bells).await, json!([would, would]));
}

/// The claim behind the shared lock: it waits for whoever holds the teacher's lock, and gives up after three seconds.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_claim_takes_the_teachers_lock() {
    let database = throwaway();
    let db = cx(&database, None).db;
    let mut admin = admin(&database).await;
    let first = lines(RUNS).next().unwrap();
    settle(&mut admin, &first["clear"]).await;
    settle(
        &mut admin,
        &json!(["SELECT fleet_teacher(1, 'l1', 'live', 'active', true, '2026-01-01', NULL)"]),
    )
    .await;
    let holder = db.clone();
    let holding = tokio::spawn(async move {
        holder
            .transaction_with(
                eno_db::TxOptions::limit(Duration::from_secs(9)),
                move |tx| {
                    Box::pin(async move {
                        let key = format!("teacher-job-dm:{}", teacher(1));
                        tx.lock(&LockKey::text(key)).await?;
                        tokio::time::sleep(Duration::from_secs(4)).await;
                        Ok::<_, DbError>(())
                    })
                },
            )
            .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let refused = claim_and_invite(&db, teacher(1)).await.unwrap_err();
    assert_eq!(refused.sqlstate().as_deref(), Some("55P03"));
    holding.await.unwrap().unwrap();
    assert!(claim_and_invite(&db, teacher(1)).await.unwrap());
    assert!(!claim_and_invite(&db, teacher(1)).await.unwrap());
}
