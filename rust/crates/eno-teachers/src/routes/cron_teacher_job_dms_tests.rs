//! Expected values from `oracle/route.ts`: the TypeScript route with a stand-in for the run, then as it is on a throwaway database.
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
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::json;

use super::*;
use crate::job_dms_invite::invite_is_quiet;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-teacher-job-dms-1-gate.jsonl");
const BODY: &str = include_str!("../../tests/fixtures/area-cron-teacher-job-dms-1-body.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/area-cron-teacher-job-dms-1-db.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn cx(database: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = [
        ("CRON_SECRET", secret),
        ("NEXT_PUBLIC_ENO_EDITION", Some("marketplace")),
        ("HIDDEN_DESK_OWNER_EMAILS", Some("support@eno.forum")),
    ];
    let settings = settings
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    cx("postgresql://postgres@127.0.0.1:9/none", secret)
}

async fn ask(
    routes: Router<Cx>,
    cx: &Cx,
    method: Method,
    query: Option<&str>,
    secret: Option<&str>,
) -> (u16, String) {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = secret {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes.with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    if !matches!(status, 204 | 405) {
        let kind = &response.headers()[header::CONTENT_TYPE];
        assert_eq!(kind, "application/json;charset=utf-8");
    }
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// The routes with a stand-in for the run, and what it was asked: `true` is a dry run.
fn stand_in(result: Option<RunResult>) -> (Router<Cx>, Arc<Mutex<Vec<bool>>>) {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let asked = Arc::clone(&calls);
    let routes = router(move |_, dry| {
        asked.lock().unwrap().push(dry);
        std::future::ready(
            result
                .clone()
                .ok_or_else(|| Error::Other("down".to_owned())),
        )
    });
    (routes, calls)
}

/// The counts of a run are of several types.
fn count<T: TryFrom<u64>>(value: &Value) -> T {
    value.as_u64().unwrap().try_into().ok().unwrap()
}

/// None for a stop that Rust's type does not know.
fn result(recorded: &Value) -> Option<RunResult> {
    Some(RunResult {
        mode: match recorded["mode"].as_str().unwrap() {
            "shadow" => RunMode::Shadow,
            "live" => RunMode::Live,
            "dry" => RunMode::Dry,
            mode => panic!("{mode}"),
        },
        stops: count(&recorded["stops"]),
        read: count(&recorded["read"]),
        ready: count(&recorded["ready"]),
        held: count(&recorded["held"]),
        dropped: count(&recorded["dropped"]),
        expired: count(&recorded["expired"]),
        teachers: count(&recorded["teachers"]),
        sent: count(&recorded["sent"]),
        shadow: count(&recorded["shadow"]),
        skipped: count(&recorded["skipped"]),
        failed: count(&recorded["failed"]),
        paused: recorded.get("paused").map(count),
        lapsed: recorded.get("lapsed").map(count),
        enrolled: recorded.get("enrolled").map(count),
        stopped: match recorded.get("stopped").map(|s| s.as_str().unwrap()) {
            None => None,
            Some("quiet") => Some(Stopped::Quiet),
            Some("ceiling") => Some(Stopped::Ceiling),
            Some("no-operator") => Some(Stopped::NoOperator),
            Some("busy") => Some(Stopped::Busy),
            Some("lock-error") => Some(Stopped::LockError),
            Some("deadline") => Some(Stopped::Deadline),
            Some("something-new") => return None,
            Some(stop) => panic!("{stop}"),
        },
    })
}

fn base() -> Option<RunResult> {
    result(
        &json!({ "mode": "shadow", "stops": 0, "read": 3, "ready": 2, "held": 1, "dropped": 0, "expired": 0, "teachers": 4, "sent": 0, "shadow": 2, "skipped": 0, "failed": 0 }),
    )
}

#[tokio::test]
async fn only_the_timer_starts_a_run_and_a_dry_one_stays_dry() {
    let (mut cases, mut real, mut dry) = (0, 0, 0);
    for case in lines(GATE) {
        let cx = without_database(case["secret"].as_str());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let (routes, calls) = stand_in(base());
        let (status, body) = ask(routes, &cx, Method::GET, query, header).await;
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"], "{case}");
        assert_eq!(case["type"], "application/json;charset=utf-8");
        let calls = calls.lock().unwrap();
        let asked = calls.iter().map(|dry| json!({ "dryRun": dry }));
        assert_eq!(asked.collect::<Value>(), case["calls"], "{case}");
        cases += 1;
        real += calls.iter().filter(|dry| !**dry).count();
        dry += calls.iter().filter(|dry| **dry).count();
    }
    assert_eq!((cases, real + dry), (158, 41), "{real} {dry}");
}

#[tokio::test]
async fn status_and_text_are_those_of_typescript() {
    // `ENO_JOB_DMS_BODIES`: the full recording, unpacked.
    let all =
        std::env::var_os("ENO_JOB_DMS_BODIES").map(|file| std::fs::read_to_string(file).unwrap());
    let (mut cases, mut new) = (0, 0);
    for case in lines(all.as_deref().unwrap_or(BODY)) {
        let recorded = &case["result"];
        let outcome = result_or_down(recorded);
        let Some(outcome) = outcome else {
            // Whatever is not on the list is not ok: `reply` names the two stops that are.
            assert_eq!(case["status"], 500);
            new += 1;
            continue;
        };
        let (routes, _) = stand_in(outcome);
        let cx = without_database(Some("word"));
        let (status, body) = ask(routes, &cx, Method::GET, None, Some("Bearer word")).await;
        assert_eq!(u64::from(status), case["status"], "{case}");
        assert_eq!(body, case["body"], "{case}");
        assert_eq!(case["type"], "application/json;charset=utf-8");
        if recorded["read"] == 999 {
            assert!(body.len() < 200, "{}", body.len());
        }
        cases += 1;
    }
    let expected = if all.is_some() { (254, 36) } else { (65, 9) };
    assert_eq!((cases, new), expected);
}

/// `Some(None)`: the run failed.
#[allow(clippy::option_option)]
fn result_or_down(recorded: &Value) -> Option<Option<RunResult>> {
    if recorded.is_null() {
        Some(None)
    } else {
        result(recorded).map(Some)
    }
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
        let (routes, calls) = stand_in(base());
        let got = ask(routes, &cx, method.clone(), None, Some("Bearer word")).await;
        assert_eq!(got, (status, String::new()), "{method}");
        assert!(calls.lock().unwrap().is_empty(), "{method}");
    }
}

/// The line goes to the stderr of the process, so the test starts itself again and reads it there.
#[tokio::test]
async fn the_run_ends_when_the_caller_has_left() {
    const NAME: &str = "routes::cron_teacher_job_dms::tests::the_run_ends_when_the_caller_has_left";
    const CHILD: &str = "ENO_JOB_DMS_CALLER_LEFT";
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
    let cx = without_database(Some("word"));
    let routes = router(|_, _| async {
        tokio::time::sleep(Duration::from_millis(600)).await;
        Err(Error::Other("down".to_owned()))
    });
    let call = ask(routes, &cx, Method::GET, None, Some("Bearer word"));
    let answer = tokio::time::timeout(Duration::from_millis(200), call).await;
    assert!(answer.is_err());
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

fn throwaway() -> String {
    let url = std::env::var("AREA_CRON_TEACHER_JOB_DMS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

async fn settle(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().into_iter().flatten() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// The whole route with the real run, at 10:00 and at 22:00 in Vietnam as in the recording, then the timer's own at the hour it is now.
/// `AREA_CRON_TEACHER_JOB_DMS_1_DB="$(fleetdb …)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    const HOUR: i64 = 3_600_000;
    let database = throwaway();
    let cx = cx(&database, Some("word"));
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let mut recorded = lines(RUNS);
    let first = recorded.next().unwrap();
    let left = first["left"].as_str().unwrap();
    let now = DbTime::now().millis();
    let today = now - now.rem_euclid(24 * HOUR);
    let quiet = if invite_is_quiet(now) { "night" } else { "day" };
    let hours = [
        ("day", DbTime::from_millis(today + 3 * HOUR)),
        ("night", DbTime::from_millis(today + 15 * HOUR)),
        (quiet, None),
    ];
    let mut cases = 0;
    for case in recorded {
        for (hour, at) in hours {
            let name = format!("{} {hour} {at:?}", case["name"]);
            settle(&mut admin, &first["clear"]).await;
            settle(&mut admin, &case["sql"]).await;
            let expected = &case[hour];
            let query = case["query"].as_str();
            let routes = if at.is_some() {
                routes_at(at)
            } else {
                routes()
            };
            let (status, body) = ask(routes, &cx, Method::GET, query, Some("Bearer word")).await;
            settle(&mut admin, &case["undo"]).await;
            let expected_answer = json!([expected[0], expected[1]]);
            assert_eq!(json!([status, body]), expected_answer, "{name}");
            let rows: String = sqlx::query_scalar(AssertSqlSafe(left.to_owned()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            let rows: Value = serde_json::from_str(&rows).unwrap();
            assert_eq!(rows, expected[3], "{name}");
            cases += 1;
        }
    }
    assert_eq!(cases, 72);
}
