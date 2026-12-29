//! The route and the sweep against what the TypeScript route answered, and left, on the same rows (`oracle/db.ts`).
//!
//! `CLASSROOM_SWEEP_DB="$(fleetdb area-cron-classroom-sweep-1)"`: it is emptied. `CLASSROOM_SWEEP_ROLE`: the route logs in as this
//! role, which `oracle/run.sh` gives the rights in `oracle/grants.toml` and those of the units it calls.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::cron_classroom_sweep::routes;

const PATH: &str = "/api/cron/classroom-sweep";
const GATE: &str = include_str!("../tests/fixtures/area-cron-classroom-sweep-1-gate.jsonl");
const NAMED: &str = include_str!("../tests/fixtures/area-cron-classroom-sweep-1-db.jsonl");
const RANDOM: &str = include_str!("../tests/fixtures/area-cron-classroom-sweep-1-random.jsonl");

/// The steps that failed, for the tests to read.
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(super) fn note(op: &str) {
    FAILED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(op.to_owned());
}

fn taken() -> Vec<String> {
    std::mem::take(&mut *FAILED.lock().unwrap_or_else(PoisonError::into_inner))
}

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
}

fn cx(database: &DbConfig, secret: Option<&str>) -> Cx {
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(database).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap();
    cx(&config.role_check(RoleCheck::Off), secret)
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
        // Where TypeScript ran the sweep, it fails here: it has no database.
        let runs = case["body"] == "RUN";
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
    assert_eq!((cases, started), (131, 16));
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

fn database() -> (String, DbConfig) {
    let url = std::env::var("CLASSROOM_SWEEP_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = match std::env::var("CLASSROOM_SWEEP_ROLE") {
        Ok(role) => {
            let (_, server) = url.split_once('@').unwrap();
            DbConfig::new(&format!("postgresql://{role}@{server}")).unwrap()
        }
        Err(_) => DbConfig::new(&url).unwrap().role_check(RoleCheck::Off),
    };
    (url, config)
}

async fn raw(admin: &mut PgConnection, sql: &str) {
    if !sql.is_empty() {
        let sql = AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(admin).await.unwrap();
    }
}

/// A statement of the recording: the head of an INSERT by its number, and `~seconds~` for that long before now.
fn statement(head: &Value, part: &Value) -> String {
    let n = part[0].as_i64().unwrap();
    let mut sql = usize::try_from(n).map_or_else(
        |_| String::new(),
        |n| head["heads"][n].as_str().unwrap().to_owned(),
    );
    let at = head["at"].as_str().unwrap();
    for (i, piece) in part[1].as_str().unwrap().split('~').enumerate() {
        if i % 2 == 0 {
            sql.push_str(piece);
        } else {
            sql.push_str(&format!("{at}{piece})"));
        }
    }
    sql
}

/// One test for all that needs the database: it is emptied for every case.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answer_and_the_rows_are_as_typescript() {
    let (url, config) = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // The full recording, unpacked from `oracle/full/db.jsonl.gz`, in place of the two fixtures.
    let full = std::env::var("CLASSROOM_SWEEP_FULL").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let (named, random) = full.as_deref().map_or((NAMED, RANDOM), |full| (full, ""));
    let mut named = lines(named);
    let head = named.next().unwrap();
    let mut seen = 0;
    for case in named.chain(lines(random)) {
        let name = &case["name"];
        raw(&mut admin, "SET session_replication_role = replica").await;
        raw(&mut admin, head["clear"].as_str().unwrap()).await;
        for part in case["fill"].as_array().unwrap() {
            raw(&mut admin, &statement(&head, part)).await;
        }
        raw(&mut admin, "SET session_replication_role = origin").await;
        let damage = case["damage"].as_str().unwrap();
        raw(&mut admin, head["damage"][damage][0].as_str().unwrap()).await;
        // A pool of its own: nothing prepared before the damage.
        let cx = cx(&config, Some("word"));
        taken();
        let got = ask(&cx, Method::GET, None, Some("Bearer word")).await;
        raw(&mut admin, head["damage"][damage][1].as_str().unwrap()).await;

        let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
        assert_eq!(
            got,
            (status, case["body"].as_str().unwrap().to_owned()),
            "{name}"
        );
        // The other two ops of the TypeScript log, `classroom.config` and `route.unhandled`, are not steps.
        let logged: Vec<&str> = case["logged"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .filter(|op| op.starts_with("classroom.sweep."))
            .collect();
        assert_eq!(taken(), logged, "{name}");
        let dump = AssertSqlSafe(head["dump"][damage].as_str().unwrap().to_owned());
        let after: String = sqlx::query_scalar(dump)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(
            js_compat::json::parse(&after).unwrap(),
            case["after"],
            "{name}"
        );
        assert!(cx.db.shutdown(Duration::from_secs(5)).await);
        seen += 1;
    }
    assert!(seen > 45, "{seen}");
    locks_are_waited_for(&mut admin, &config).await;
}

/// The budget lock and the session's own, as `session_end` takes them: the sweep ends nothing while another holds one.
async fn locks_are_waited_for(admin: &mut PgConnection, config: &DbConfig) {
    for key in ["eno-classroom-budget", "eno-classroom-session:s1"] {
        raw(admin, "SET session_replication_role = replica").await;
        raw(
            admin,
            r#"DELETE FROM "ClassroomSession";
               INSERT INTO "ClassroomSession" (id, "avatarId", "testerId", "endsAt", "reservedMinutes")
               VALUES ('s1', 'av', '11111111-1111-4111-8111-111111111111', (now() AT TIME ZONE 'UTC') - interval '1 hour', 10)"#,
        )
        .await;
        raw(admin, "SET session_replication_role = origin").await;
        raw(
            admin,
            &format!("BEGIN; SELECT pg_advisory_xact_lock(hashtextextended('{key}', 0))"),
        )
        .await;
        let cx = cx(config, None);
        let other = cx.clone();
        let sweep = tokio::spawn(async move { sweep_classroom(&other, false).await });
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(!sweep.is_finished(), "{key}");
        raw(admin, "COMMIT").await;
        assert_eq!(sweep.await.unwrap().unwrap().ended, 1, "{key}");
        assert!(cx.db.shutdown(Duration::from_secs(5)).await);
    }
}
