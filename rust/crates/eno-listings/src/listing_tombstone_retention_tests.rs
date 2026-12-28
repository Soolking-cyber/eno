//! Expected values from `oracle/db.ts`: the TypeScript sweep on a throwaway database. Each case is the SQL that seeds it, the SQL that
//! reads what is left, and per run the answer and the rows TypeScript had.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const CASES: [&str; 3] = [
    include_str!("../tests/fixtures/area-cron-listing-tombstone-retention-1-db-0.jsonl"),
    include_str!("../tests/fixtures/area-cron-listing-tombstone-retention-1-db-1.jsonl"),
    include_str!("../tests/fixtures/area-cron-listing-tombstone-retention-1-db-2.jsonl"),
];
const HOST: &str = "https://sb.eno.vn";
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

fn cases(media: bool) -> Vec<Value> {
    let lines = CASES.iter().flat_map(|file| file.lines());
    lines
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|case| case["media"] == media)
        .collect()
}

fn throwaway() -> String {
    let url = std::env::var("ENO_LTR_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

fn cx(database: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([])),
    }
}

async fn run(sql: &mut PgConnection, statement: &str) {
    sqlx::raw_sql(AssertSqlSafe(statement))
        .execute(sql)
        .await
        .unwrap();
}

async fn text(sql: &mut PgConnection, query: &str) -> String {
    sqlx::query_scalar(AssertSqlSafe(query))
        .fetch_one(sql)
        .await
        .unwrap()
}

async fn same_as_typescript(media: bool) {
    let url = throwaway();
    let cx = cx(&url);
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let cases = cases(media);
    assert!(!cases.is_empty());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        for statement in case["seed"].as_array().unwrap() {
            run(&mut sql, statement.as_str().unwrap()).await;
        }
        let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
        for (nth, expected) in case["runs"].as_array().unwrap().iter().enumerate() {
            // With the slash a setting may end in.
            let result = sweep_listing_tombstone_retention(&cx, &format!("{HOST}/"), now)
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_string(&result).unwrap(),
                expected["result"].as_str().unwrap(),
                "{name}, run {nth}"
            );
            let dumps = case["dump"].as_array().unwrap().iter();
            for (query, rows) in dumps.zip(expected["rows"].as_array().unwrap()) {
                let left = text(&mut sql, query.as_str().unwrap()).await;
                assert_eq!(left, rows.as_str().unwrap(), "{name}, run {nth}");
            }
        }
        let forks = r#"SELECT count(*)::text FROM (SELECT "actorType", "prevHash", lag("rowHash") OVER (ORDER BY id) AS before
                       FROM compliance_audit) a WHERE "actorType" = 'system' AND "prevHash" IS DISTINCT FROM before"#;
        assert_eq!(text(&mut sql, forks).await, "0", "{name}");
    }
}

/// An audit row that cannot be written takes its batch back with it.
async fn a_batch_is_whole(url: &str) {
    let cx = cx(url);
    let mut sql = PgConnection::connect(url).await.unwrap();
    let case = cases(false)
        .into_iter()
        .find(|case| case["name"] == "media-only")
        .unwrap();
    for statement in case["seed"].as_array().unwrap() {
        run(&mut sql, statement.as_str().unwrap()).await;
    }
    run(
        &mut sql,
        "CREATE OR REPLACE FUNCTION refuse_audit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'no'; END $$;
         CREATE TRIGGER refuse_audit BEFORE INSERT ON compliance_audit FOR EACH ROW EXECUTE FUNCTION refuse_audit()",
    )
    .await;
    let dump = case["dump"][0].as_str().unwrap();
    let before = text(&mut sql, dump).await;
    let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
    let failed = sweep_listing_tombstone_retention(&cx, HOST, now).await;
    let after = text(&mut sql, dump).await;
    run(&mut sql, "DROP TRIGGER refuse_audit ON compliance_audit").await;
    assert!(failed.is_err());
    assert_eq!(after, before);
}

/// A service that stops blanks no further batch: what is due is `remaining`, for the next run.
async fn a_stopping_service_leaves_the_rest(url: &str) {
    let cx = cx(url);
    let mut sql = PgConnection::connect(url).await.unwrap();
    let case = cases(false)
        .into_iter()
        .find(|case| case["name"] == "media-only")
        .unwrap();
    for statement in case["seed"].as_array().unwrap() {
        run(&mut sql, statement.as_str().unwrap()).await;
    }
    let dump = case["dump"][0].as_str().unwrap();
    let before = text(&mut sql, dump).await;
    let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
    cx.db.stop_jobs();
    let result = sweep_listing_tombstone_retention(&cx, HOST, now)
        .await
        .unwrap();
    assert_eq!(
        (result.scrubbed, result.media_purged, result.held),
        (0, 0, 0)
    );
    assert!(result.remaining > 0);
    assert_eq!(text(&mut sql, dump).await, before);
}

/// One test, for the cases share the database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_typescript_does() {
    same_as_typescript(false).await;
    a_batch_is_whole(&throwaway()).await;
    a_stopping_service_leaves_the_rest(&throwaway()).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn queues_the_files_typescript_does() {
    same_as_typescript(true).await;
}

#[test]
fn the_boundaries_are_strict() {
    let now = DbTime::from_millis(1_906_502_400_000).unwrap();
    let row = |images: &str, video: Option<&str>, transacted| Candidate {
        id: "x".to_owned(),
        updated_at: now,
        images: images.to_owned(),
        video: video.map(str::to_owned),
        transacted,
    };
    let ago = |days: i64, ms: i64| DbTime::from_millis(now.millis() - days * DAY_MS - ms).unwrap();
    let found = |row: &Candidate, at| {
        due(row, Some(at), now).map(|due| (due.retention_days, due.media_only))
    };
    let bare = row("[]", None, false);
    assert_eq!(found(&bare, ago(366, 0)), None);
    assert_eq!(found(&bare, ago(366, 1)), Some((366, false)));
    for media in [row("[ ]", None, false), row("", Some("v"), false)] {
        assert_eq!(found(&media, ago(350, 0)), None);
        assert_eq!(found(&media, ago(350, 1)), Some((350, true)));
    }
    assert_eq!(found(&row("", Some(""), false), ago(351, 0)), None);
    assert_eq!(
        found(&row("null", None, true), ago(1096, 0)),
        Some((350, true))
    );
    assert_eq!(found(&row("[]", None, true), ago(1096, 0)), None);
    assert_eq!(
        found(&row("[]", None, true), ago(1096, 1)),
        Some((1096, false))
    );
    // Without an audit row the row's own date counts.
    assert!(due(&bare, None, now).is_none());
}
