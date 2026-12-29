//! Expected values from `oracle/db.ts`: the TypeScript route on made-up states of a throwaway database, one a line, with its answer and
//! what was left; from `oracle/gate.ts` who may start a run and what the query does. `ENO_CRON_RETENTION_DB="$(fleetdb area-cron-teacher-draft-retention-1)"`.
#![allow(clippy::unwrap_used)]

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, Executor, PgConnection};
use serde_json::Value;

use super::*;
use crate::read_unanswered::tests::cx;

const NO_DATABASE: &str = "postgresql://postgres@127.0.0.1:9/none";
/// Two files for their size; the first starts with the two lines of setup.
const CASES: [&str; 2] = [
    include_str!("../../tests/fixtures/area-cron-teacher-draft-retention-1-a.jsonl"),
    include_str!("../../tests/fixtures/area-cron-teacher-draft-retention-1-b.jsonl"),
];

/// The setup and the seed, then `[CRON_SECRET, query, authorization, status, body, drafts left of one]` a line.
const GATE: &str =
    include_str!("../../tests/fixtures/area-cron-teacher-draft-retention-1-gate.jsonl");

async fn ask(cx: &Cx, method: Method, query: &str, secret: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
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

/// Whatever starts a sweep fails: there is no database.
#[tokio::test]
async fn who_may_start_a_run() {
    let with_secret = cx(NO_DATABASE, &[("CRON_SECRET", "word")]);
    let without_secret = cx(NO_DATABASE, &[]);
    let word = Some("Bearer word");
    let forbidden = (401, r#"{"error":"forbidden"}"#);
    for (cx, method, secret, want) in [
        (&with_secret, Method::GET, None, forbidden),
        (&with_secret, Method::GET, Some("word"), forbidden),
        (&with_secret, Method::GET, Some("bearer word"), forbidden),
        (&with_secret, Method::GET, Some("Bearer words"), forbidden),
        (&without_secret, Method::GET, Some("Bearer "), forbidden),
        (
            &with_secret,
            Method::GET,
            word,
            (500, r#"{"error":"internal_error"}"#),
        ),
        (&with_secret, Method::HEAD, word, (405, "")),
        (&with_secret, Method::HEAD, None, (405, "")),
        (&with_secret, Method::OPTIONS, word, (204, "")),
        (&with_secret, Method::POST, word, (405, "")),
        (&with_secret, Method::DELETE, word, (405, "")),
    ] {
        let (status, body) = ask(cx, method.clone(), "", secret).await;
        assert_eq!((status, body.as_str()), want, "{method} {secret:?}");
    }
}

/// ⛔ A request for a dry run deletes nothing. Here whoever is let through gets the 500 of a database that is not there; with one, the
/// answer and the drafts left are the TypeScript's.
#[tokio::test]
async fn a_dry_run_is_refused() {
    knock_all(NO_DATABASE, None).await;
}

async fn knock_all(url: &str, mut admin: Option<&mut PgConnection>) {
    let mut lines = GATE
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let sql = lines.next().unwrap();
    if let Some(admin) = admin.as_deref_mut() {
        execute(admin, &sql["setup"]).await;
    }
    let mut cases = 0;
    for case in lines {
        let settings = [("CRON_SECRET", case[0].as_str().unwrap_or_default())];
        let cx = cx(url, &settings);
        if let Some(admin) = admin.as_deref_mut() {
            execute(admin, &sql["seed"]).await;
        }
        let query = case[1].as_str().unwrap();
        let (status, body) = ask(&cx, Method::GET, query, case[2].as_str()).await;
        if let Some(admin) = admin.as_deref_mut() {
            assert_eq!(status, case[3], "{case}");
            assert_eq!(without_the_time(&body), case[4], "{case}");
            let left: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "TeacherDraft""#)
                .fetch_one(admin)
                .await
                .unwrap();
            assert_eq!(left, case[5], "{case}");
        } else if case[3] == 200 {
            assert_eq!(status, 500, "{case}");
        } else {
            assert_eq!(status, case[3], "{case}");
            assert_eq!(body, case[4], "{case}");
        }
        cases += 1;
    }
    assert_eq!(cases, 114);
}

async fn execute(admin: &mut PgConnection, statements: &Value) {
    for statement in statements.as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        admin.execute(AssertSqlSafe(statement)).await.unwrap();
    }
}

fn without_the_time(body: &str) -> String {
    let Some((head, tail)) = body.split_once(r#""checkedAt":""#) else {
        return body.to_owned();
    };
    // `2026-12-25T08:45:12.345Z`
    let (at, rest) = tail.split_at(24);
    assert!(at.ends_with('Z') && at.as_bytes()[19] == b'.', "{at}");
    format!(r#"{head}"checkedAt":"?{rest}"#)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_state_as_the_typescript() {
    let url = std::env::var("ENO_CRON_RETENTION_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let cx = cx(&url, &[("CRON_SECRET", "word")]);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = CASES
        .iter()
        .flat_map(|part| part.lines())
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let setup = lines.next().unwrap();
    let reset = lines.next().unwrap();
    execute(&mut admin, &setup).await;
    let mut cases = 0;
    for case in lines {
        let name = case["name"].as_str().unwrap();
        execute(&mut admin, &reset).await;
        execute(&mut admin, &case["seed"]).await;
        let mut holder = PgConnection::connect(&url).await.unwrap();
        if case["holdAudit"] == true {
            holder.execute("BEGIN").await.unwrap();
            holder
                .execute("SELECT pg_advisory_xact_lock(hashtext('compliance_audit'))")
                .await
                .unwrap();
        }
        let (status, body) = ask(&cx, Method::GET, "", Some("Bearer word")).await;
        holder.close().await.unwrap();
        let query = case["query"].as_str().unwrap().to_owned();
        let left: String = sqlx::query_scalar(AssertSqlSafe(query))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        execute(&mut admin, &case["after"]).await;
        assert_eq!(
            u64::from(status),
            case["status"].as_u64().unwrap(),
            "{name}"
        );
        assert_eq!(without_the_time(&body), case["body"], "{name}");
        assert_eq!(left, case["left"].as_str().unwrap(), "{name}");
        cases += 1;
    }
    assert_eq!(cases, 13);

    // Which of two failures is the one in the log.
    for case in CASES.iter().flat_map(|part| part.lines()).skip(2) {
        let case: Value = serde_json::from_str(case).unwrap();
        let Some(first) = case["first"].as_str() else {
            continue;
        };
        execute(&mut admin, &reset).await;
        execute(&mut admin, &case["seed"]).await;
        // The busy audit log needs its holder again; the others fail by their triggers or a missing table.
        if case["holdAudit"] != true {
            let error = sweep(&cx.db).await.err().unwrap();
            assert_eq!(error.sqlstate().as_deref(), Some(first), "{}", case["name"]);
        }
        execute(&mut admin, &case["after"]).await;
    }

    knock_all(&url, Some(&mut admin)).await;
}
