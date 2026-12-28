#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{future::Future, sync::Mutex};

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const FIXTURES: [&str; 2] = [
    include_str!("../tests/fixtures/area-site-stats-1-db.jsonl"),
    include_str!("../tests/fixtures/area-site-stats-1-db-2.jsonl"),
];

pub(crate) fn run<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(work)
}

/// The browser shapes TypeScript gave to the browsers of the scenario.
static COARSE: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn recorded_coarse(ua: &str) -> String {
    let known = COARSE.lock().unwrap();
    let found = known.iter().find(|(u, _)| u == ua);
    found.map(|(_, shape)| shape.clone()).unwrap()
}

fn test_log(_: ErrorInfo, context: Map<String, Value>) {
    LOGGED
        .lock()
        .unwrap()
        .push(Value::Object(context).to_string());
}

/// The scenario's own browsers: one crawler.
const TEST: Shared = Shared {
    bot: |ua| ua.contains("Googlebot"),
    coarse: recorded_coarse,
    log: test_log,
};

pub(crate) fn database() -> String {
    let url = std::env::var("ENO_SITE_STATS_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    url
}

pub(crate) fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

/// Every step TypeScript ran, on an equal database: the same answer and the same rows left.
async fn replay(shared: Shared, url: &str) -> (usize, Vec<String>) {
    let db = open(url);
    let mut sql = PgConnection::connect(url).await.unwrap();
    let (mut calls, mut wrong) = (0, Vec::new());
    let (mut scope, mut snapshot, mut name) = (None, String::new(), String::new());
    for line in FIXTURES.iter().flat_map(|fixture| fixture.lines()) {
        let step: Value = serde_json::from_str(line).unwrap();
        if let Some(head) = step.get("head") {
            let env = |key: &str| head["env"][key].as_str().map(str::to_owned);
            let config = EditionConfig::from_env(env).unwrap();
            scope = Some(EditionScope::new(db.clone(), &config));
            text(&head["snapshot"]).clone_into(&mut snapshot);
            text(&head["name"]).clone_into(&mut name);
        } else if let Some(statement) = step.get("sql") {
            sqlx::raw_sql(AssertSqlSafe(text(statement).to_owned()))
                .execute(&mut sql)
                .await
                .unwrap();
        } else {
            calls += 1;
            let call = &step["call"];
            let (ip, ua) = (text(&call[0]), text(&call[1]));
            let entry = (ua.to_owned(), text(&step["coarse"]).to_owned());
            COARSE.lock().unwrap().push(entry);
            let scope = scope.as_ref().unwrap();
            let count = call[2].as_bool().unwrap();
            let got = record_with(shared, &db, scope, ip, ua, count).await;
            let got = format!(
                r#"{{"visits":{},"now":{},"members":{},"sellers":{}}}"#,
                got.visits, got.now, got.members, got.sellers
            );
            let mut rows: String = sqlx::query_scalar(AssertSqlSafe(snapshot.clone()))
                .fetch_one(&mut sql)
                .await
                .unwrap();
            if step["loose"].as_bool().unwrap() {
                rows = loosened(&rows);
            }
            if got != text(&step["out"]) || rows != text(&step["rows"]) {
                wrong.push(format!("{name} {calls}: {got} {rows}\n  {line}"));
            }
        }
    }
    (calls, wrong)
}

/// Digests of a random salt, as `x`.
fn loosened(rows: &str) -> String {
    rows.split("marketplace:")
        .enumerate()
        .map(|(i, part)| match part.get(64..) {
            Some(rest) if i > 0 && part[..64].bytes().all(|b| b.is_ascii_hexdigit()) => {
                format!("x{rest}")
            }
            _ => part.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("marketplace:")
}

fn scenario(shared: Shared) {
    let url = database();
    run(async {
        let (calls, wrong) = replay(shared, &url).await;
        assert_eq!(calls, 4 * 19);
        assert!(wrong.is_empty(), "{} wrong: {:#?}", wrong.len(), wrong);
    });
}

/// One test function: both scenarios empty the same tables.
#[test]
#[ignore = "needs a throwaway database"]
fn the_numbers_and_rows_of_typescript() {
    scenario(TEST);
    let logged = LOGGED.lock().unwrap().clone();
    assert_eq!(logged, [r#"{"op":"site-stats.cache-write"}"#; 2]);
    crate::routes::site_stats::tests::the_route_on_a_database();
}

#[test]
#[ignore = "needs a throwaway database"]
fn the_numbers_and_rows_through_the_shared_units() {
    scenario(SHARED);
}
