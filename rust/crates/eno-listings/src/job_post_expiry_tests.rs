//! Expected values from `oracle/lib.ts`: `expireAwayJobPosts`, `sendApplyByNotices` and `recomputeResponseRates` on a throwaway database.
//! One test for the three, because they run one after the other on the same rows.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use eno_base::edition::EditionConfig;
use eno_core::edition_scope::EditionScope;
use eno_db::{DbConfig, RoleCheck};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

use super::*;
use crate::apply_by_notice::send_apply_by_notices;
use crate::response_rate::recompute_response_rates;

const CASES: &str = concat!(
    include_str!("../tests/fixtures/area-cron-daily-reminders-1-lib-0.jsonl"),
    include_str!("../tests/fixtures/area-cron-daily-reminders-1-lib-1.jsonl"),
    include_str!("../tests/fixtures/area-cron-daily-reminders-1-lib-2.jsonl"),
);

/// The fixtures with their long words written out.
pub(crate) fn written_out(cases: &str) -> String {
    let words = include_str!("../tests/fixtures/area-cron-daily-reminders-1-words.json");
    let words: Vec<(String, String)> = serde_json::from_str(words).unwrap();
    words.iter().fold(cases.to_owned(), |cases, (short, long)| {
        let long = serde_json::to_string(long).unwrap();
        cases.replace(short, &long[1..long.len() - 1])
    })
}

/// `DUMP` of `oracle/lib.ts`.
const DUMP: &str = r#"SELECT coalesce(string_agg(x, E'\n' ORDER BY x COLLATE "C"), '') AS x FROM (
  SELECT row_to_json(n)::text AS x FROM (SELECT id, "recipientId", type, title, body, "actorName", "conversationId", "listingId", url, read FROM "Notification") n
  UNION ALL SELECT row_to_json(l)::text FROM (SELECT id, status, "updatedAt" > now() - interval '5 minutes' AS new FROM "Listing" WHERE status = 'expired') l
  UNION ALL SELECT row_to_json(s)::text FROM (SELECT id, "responseRate", "responseTime", "responseMetricAt" > now() - interval '5 minutes' AS new FROM "Seller" WHERE "responseMetricAt" IS NOT NULL OR "responseRate" <> 100 OR "responseTime" <> 'within an hour') s) y"#;

#[derive(Default)]
struct Fake {
    pages_fail: bool,
    pages: Mutex<Vec<Purge>>,
    calls: Mutex<Vec<(&'static str, String)>>,
}

impl Elsewhere for Fake {
    async fn refresh(&self, pages: Purge) -> Result<(), BridgeError> {
        self.pages.lock().unwrap().push(pages);
        if self.pages_fail {
            return Err(BridgeError::Refused(400));
        }
        Ok(())
    }

    async fn reindex(&self, id: &str) {
        self.calls.lock().unwrap().push(("index", id.to_owned()));
    }

    async fn tell_partners(&self, id: &str) {
        self.calls.lock().unwrap().push(("partner", id.to_owned()));
    }
}

async fn run(db: &Db, step: &Value) -> (Value, Fake) {
    let now = DbTime::from_millis(step["now"].as_i64().unwrap()).unwrap();
    let fake = Fake {
        pages_fail: step["failPath"] != "",
        ..Fake::default()
    };
    let result = match step["do"].as_str().unwrap() {
        "notices" => {
            let edition = EditionConfig::from_env(|name| {
                let value = match name {
                    "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
                    "HIDDEN_DESK_OWNER_EMAILS" => "desk@example.test",
                    _ => return None,
                };
                Some(value.to_owned())
            });
            let scope = EditionScope::new(db.clone(), &edition.unwrap());
            match scope.scoped_listing(None, false).await {
                Ok(scope) => {
                    let done = send_apply_by_notices(db, &scope, now).await.unwrap();
                    json!({ "notified": done.notified, "due": done.due })
                }
                Err(_) => json!("throws"),
            }
        }
        "expiry" => match expire(db, &fake, now).await {
            Ok(mut ids) => {
                ids.sort();
                json!(ids)
            }
            Err(_) => json!("throws"),
        },
        _ => json!(recompute_response_rates(db).await.unwrap()),
    };
    (result, fake)
}

/// The pages, the index and the partners. Where a page refresh fails, the rest is done (see
/// [`expire_away_job_posts`]).
fn same_calls(step: &Value, fake: Fake, name: &str) {
    let mut calls: Vec<&Value> = step["calls"].as_array().unwrap().iter().collect();
    // By listing, as here. The home page and the jobs come last there too.
    calls.sort_by_key(|call| match call[0].as_str().unwrap() {
        "page" => match call[1].as_str().unwrap() {
            "/" => (1, String::new()),
            "/c/jobs" => (2, String::new()),
            page => (0, page.replace("/listings/", "")),
        },
        "index" => (0, call[1].as_str().unwrap().to_owned()),
        _ => (0, call[2].as_str().unwrap().to_owned()),
    });
    let mut pages = Purge::default();
    let mut expected = Vec::new();
    for call in calls {
        let text = |at: usize| call[at].as_str().unwrap().to_owned();
        match call[0].as_str().unwrap() {
            "page" => pages.path(&text(1)),
            "index" => expected.push(("index", text(1))),
            _ => {
                assert_eq!(text(1), "listing.status_changed");
                assert_eq!(call[3], Value::Null);
                assert_eq!(call[4], json!({ "status": "expired" }));
                expected.push(("partner", text(2)));
            }
        }
    }
    let sent = fake.pages.into_inner().unwrap();
    assert_eq!(sent.len(), usize::from(!pages.is_empty()), "{name}");
    if let Some(sent) = sent.first() {
        assert_eq!(sent, &pages, "{name}");
    }
    assert_eq!(fake.calls.into_inner().unwrap(), expected, "{name}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn runs_as_typescript() {
    let url = std::env::var("ENO_FLEET_DB_URL").expect("ENO_FLEET_DB_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    // The pool takes prepared statements only.
    let mut seed = PgConnection::connect(&url).await.unwrap();
    let base = include_str!("../tests/fixtures/area-cron-daily-reminders-1-base.sql");
    // `CRON_DAILY_REMINDERS_FULL=<folder>` takes the unpacked full recording.
    let cases = match std::env::var("CRON_DAILY_REMINDERS_FULL") {
        Ok(folder) => written_out(&std::fs::read_to_string(format!("{folder}/lib.jsonl")).unwrap()),
        Err(_) => written_out(CASES),
    };
    let mut steps = 0;
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = case["name"].as_str().unwrap();
        sqlx::raw_sql(base).execute(&mut seed).await.unwrap();
        let mut before: Vec<&Value> = case["sql"].as_array().unwrap().iter().collect();
        for (at, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            before.extend(step["sql"].as_array().unwrap());
            for sql in before.drain(..) {
                let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
                sqlx::raw_sql(sql).execute(&mut seed).await.expect(name);
            }
            let name = format!("{name}, step {at}");
            let started = DbTime::now();
            let (result, fake) = run(&db, step).await;
            assert_eq!(result, step["result"], "{name}");
            same_calls(step, fake, &name);
            let dump: String = sqlx::query_scalar(DUMP).fetch_one(&mut seed).await.unwrap();
            if let Some(expected) = step["dump"].as_str() {
                assert_eq!(dump, expected, "{name}");
            } else {
                let sha = Sha256::digest(dump.as_bytes());
                let sha: String = sha.iter().map(|byte| format!("{byte:02x}")).collect();
                let first: String = dump.chars().take(600).collect();
                assert_eq!(sha, step["sha"], "{name}: {first}");
            }
            // The process's clock in UTC, not the pretended one.
            let old: i64 = sqlx::query_scalar(
                r#"SELECT count(*) FROM "Notification" WHERE title <> 'old' AND "createdAt" < $1 AND id = ANY(
                     SELECT id FROM "Notification" ORDER BY "createdAt" DESC LIMIT $2)"#,
            )
            .bind(started)
            .bind(result["notified"].as_i64().unwrap_or_default() * 2)
            .fetch_one(&mut seed)
            .await
            .unwrap();
            assert_eq!(old, 0, "{name}");
            steps += 1;
        }
    }
    assert!(steps > 80, "{steps}");

    // A stop: what waits is counted, and nobody is told.
    sqlx::raw_sql(base).execute(&mut seed).await.unwrap();
    let case = cases.lines().find(|line| line.contains("\"120 wait\""));
    let case: Value = serde_json::from_str(case.unwrap()).unwrap();
    for sql in case["sql"].as_array().unwrap() {
        let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut seed).await.unwrap();
    }
    db.stop_jobs();
    let (result, _) = run(&db, &case["steps"][0]).await;
    assert_eq!(result, json!({ "notified": 0, "due": 120 }));
}
