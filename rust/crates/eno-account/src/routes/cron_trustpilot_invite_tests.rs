//! Expected values from `oracle/route.ts`: the TypeScript route without a database, then as it is on a throwaway database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-trustpilot-invite-1-gate.jsonl");
const WORDS: &str = include_str!("../../tests/fixtures/area-cron-trustpilot-invite-1-words.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/area-cron-trustpilot-invite-1-db.jsonl");
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const NO_DATABASE: &str = "postgresql://postgres@127.0.0.1:9/none";
const WORD: &str = "Bearer word";

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

/// A service with these settings, and the desks as the server reads them: an empty value is not an unset one.
fn site(database: &str, env: &[(&str, &str)]) -> (Cx, EditionScope) {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let edition = EditionConfig::from_env(|name| {
        if name == "NEXT_PUBLIC_ENO_EDITION" {
            return Some("marketplace".to_owned());
        }
        let set = env.iter().find(|(key, _)| *key == name);
        set.map(|(_, value)| (*value).to_owned())
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &edition);
    let values = env
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    let cx = Cx {
        db,
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(values)),
    };
    (cx, scope)
}

async fn ask(
    (cx, scope): &(Cx, EditionScope),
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
    let service = any_service(routes(scope.clone()).with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn only_the_timer_starts_a_run() {
    let (mut cases, mut started) = (0, 0);
    for case in lines(GATE) {
        let secret = case["secret"].as_str().map(|word| ("CRON_SECRET", word));
        let site = site(NO_DATABASE, secret.as_slice());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let (status, body) = ask(&site, Method::GET, query, header).await;
        let recorded = (
            case["status"].as_u64().unwrap(),
            case["body"].as_str().unwrap(),
        );
        let runs = !case["call"].is_null();
        // Where TypeScript asked its database, there is none here.
        let expected = if runs {
            (500, r#"{"error":"internal_error"}"#)
        } else {
            recorded
        };
        assert_eq!((u64::from(status), body.as_str()), expected, "{case}");
        match (recorded.0, read_dry_run(query.unwrap_or_default())) {
            (401, _) | (400, None) => {}
            (200, Some(dry)) => {
                let call = if dry { "count null" } else { "send 200" };
                assert_eq!(case["call"], call, "{case}");
            }
            (_, read) => panic!("{read:?} {case}"),
        }
        cases += 1;
        started += usize::from(runs);
    }
    assert_eq!(cases, 158);
    assert!(started > 30, "{started}");
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let site = site(NO_DATABASE, &[("CRON_SECRET", "word")]);
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&site, method.clone(), None, Some(WORD)).await;
        assert_eq!(got, (status, String::new()), "{method}");
    }
}

#[test]
fn the_answers_of_typescript() {
    let mut cases = 0;
    for case in lines(WORDS).filter(|case| case["n"].is_u64()) {
        let n = case["n"].as_i64().unwrap();
        let answers = [counted(n), sent(n.unsigned_abs())];
        for (answer, name) in answers.iter().zip(["dry", "run"]) {
            let answer = js_compat::json::stringify(answer).unwrap();
            assert_eq!(answer, case[name].as_str().unwrap());
            assert!(answer.len() < 200, "{answer}");
        }
        cases += 1;
    }
    assert_eq!(cases, 7);
}

/// One address is read from the process itself, and setting a variable of this process is unsafe: the test starts itself again.
#[tokio::test]
async fn the_excluded_addresses_of_typescript() {
    const NAME: &str =
        "routes::cron_trustpilot_invite::tests::the_excluded_addresses_of_typescript";
    const CHILD: &str = "ENO_TRUSTPILOT_ENVIRONMENT";
    const RENTAL: &str = "RENTAL_CHECK_OPERATOR_EMAIL";
    let cases: Vec<Value> = lines(WORDS)
        .filter(|case| case["env"].is_object())
        .collect();
    if let Ok(number) = std::env::var(CHILD) {
        let case = &cases[number.parse::<usize>().unwrap()];
        let env: Vec<(&str, &str)> = case["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str().unwrap()))
            .collect();
        let (cx, scope) = site(NO_DATABASE, &env);
        assert_eq!(json!(excluded(&cx.config, &scope)), case["excluded"]);
        return;
    }
    for (number, case) in cases.iter().enumerate() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child
            .args([NAME, "--exact"])
            .env(CHILD, number.to_string())
            .env_remove(RENTAL);
        if let Some(rental) = case["env"][RENTAL].as_str() {
            child.env(RENTAL, rental);
        }
        let said = child.output().unwrap();
        let said = String::from_utf8_lossy(&said.stdout);
        // A name that matches nothing would pass too.
        assert!(said.contains("1 passed"), "{case} {said}");
    }
    assert_eq!(cases.len(), 24);
}

/// The line goes to the stderr of the process, so the test starts itself again and reads it there.
#[tokio::test]
async fn an_error_is_logged_when_the_caller_has_left() {
    const NAME: &str =
        "routes::cron_trustpilot_invite::tests::an_error_is_logged_when_the_caller_has_left";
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
    let database = format!("postgresql://postgres@{address}/none");
    let site = site(&database, &[("CRON_SECRET", "word")]);
    let call = ask(&site, Method::GET, None, Some(WORD));
    let answer = tokio::time::timeout(Duration::from_millis(300), call).await;
    assert!(answer.is_err());
    left.send(()).unwrap();
    assert!(site.0.db.shutdown(Duration::from_secs(20)).await);
}

/// Both database tests empty the same tables: one at a time, until its connection ends.
async fn alone(database: &str) -> PgConnection {
    let mut admin = PgConnection::connect(database).await.unwrap();
    sqlx::raw_sql("SELECT pg_advisory_lock(1)")
        .execute(&mut admin)
        .await
        .unwrap();
    admin
}

async fn settle(admin: &mut PgConnection, sql: &Value) {
    let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

async fn left(admin: &mut PgConnection, sql: &str) -> Value {
    let rows: String = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(admin)
        .await
        .unwrap();
    serde_json::from_str(&rows).unwrap()
}

/// `ENO_TRUSTPILOT_INVITE_DB="$(fleetdb …)"`; its tables are emptied. `ENO_TRUSTPILOT_INVITE_CASES`: another recording, unpacked.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    let database = std::env::var("ENO_TRUSTPILOT_INVITE_DB").unwrap();
    assert!(
        database.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let recording = std::env::var("ENO_TRUSTPILOT_INVITE_CASES").map_or_else(
        |_| RUNS.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let site = site(
        &database,
        &[
            ("CRON_SECRET", "word"),
            ("ADMIN_EMAILS", "Boss@Example.com,,ops@example.com"),
        ],
    );
    let mut admin = alone(&database).await;
    let mut recorded = lines(&recording);
    let first = recorded.next().unwrap();
    let left_sql = first["left"].as_str().unwrap();
    let (mut cases, mut answers, mut invited) = (0, 0, 0);
    let usual = json!(["dry", "run", "dry", "run"]);
    for case in recorded {
        let name = &case["name"];
        for sql in first["clear"].as_array().unwrap() {
            settle(&mut admin, sql).await;
        }
        sqlx::query("SELECT fleet_world($1)")
            .bind(&case["world"])
            .execute(&mut admin)
            .await
            .unwrap();
        if let Some(open) = case["open"].as_i64() {
            let count = count_trustpilot_invites(&site.0.db, &[]).await.unwrap();
            assert_eq!(count, open, "{name}");
        }
        let steps = case.get("steps").unwrap_or(&usual).as_array().unwrap();
        let mut expected = case["answers"].as_array().unwrap().iter();
        for step in steps {
            let query = match step.as_str() {
                Some("dry") => Some("dryRun=1"),
                Some(_) => None,
                None => {
                    settle(&mut admin, &step["sql"]).await;
                    continue;
                }
            };
            let expected = expected.next().unwrap();
            let (status, body) = ask(&site, Method::GET, query, Some(WORD)).await;
            assert_eq!(
                json!([status, body]),
                json!([expected[0], expected[1]]),
                "{name}"
            );
            if let Some(rows) = expected.get(3).filter(|rows| rows.is_array()) {
                assert_eq!(left(&mut admin, left_sql).await, *rows, "{name}");
            }
            let body: Value = serde_json::from_str(&body).unwrap();
            invited += body["invited"].as_i64().unwrap_or_default();
            answers += 1;
        }
        assert!(expected.next().is_none(), "{name}");
        cases += 1;
    }
    println!("{cases} cases, {answers} answers, {invited} invited");
    assert!(cases >= 32 && invited > 600, "{cases} {invited}");
}

/// Several runs at the same moment: every account gets one bell, and the runs together count each account once.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn runs_at_once_ask_nobody_twice() {
    let database = std::env::var("ENO_TRUSTPILOT_INVITE_DB").unwrap();
    assert!(
        database.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let site = site(&database, &[("CRON_SECRET", "word")]);
    let mut admin = alone(&database).await;
    let mut recorded = lines(RUNS);
    let first = recorded.next().unwrap();
    let many = recorded
        .find(|case| case["name"] == "203, together")
        .unwrap();
    for _ in 0..5 {
        for sql in first["clear"].as_array().unwrap() {
            settle(&mut admin, sql).await;
        }
        let world = many["steps"].as_array().unwrap();
        for step in world.iter().filter(|step| step.is_object()) {
            settle(&mut admin, &step["sql"]).await;
        }
        let run = || ask(&site, Method::GET, None, Some(WORD));
        let (a, b, c, d) = tokio::join!(run(), run(), run(), run());
        let mut sum = 0;
        for (status, body) in [a, b, c, d] {
            assert_eq!(status, 200, "{body}");
            let body: Value = serde_json::from_str(&body).unwrap();
            sum += body["invited"].as_i64().unwrap();
        }
        let bells = r#"SELECT json_build_array(count(*), count(DISTINCT "recipientId"))::text FROM "Notification" WHERE type = 'trustpilot_invite'"#;
        assert_eq!(left(&mut admin, bells).await, json!([sum, sum]));
        // The first 200, and whoever came after them may have found the last three.
        assert!((200..=203).contains(&sum), "{sum}");
        assert_eq!(
            left(&mut admin, r#"SELECT count(*)::text FROM "Notification""#).await,
            json!(2 * sum)
        );
    }
}
