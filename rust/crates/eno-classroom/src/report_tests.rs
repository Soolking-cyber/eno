//! `report.rs` against what `oracle/db.ts` recorded: the TypeScript, through its own Prisma client, on the same rows.
//!
//! `AREA_CLASSROOM_3_DB="$(fleetdb area-classroom-3)"`: it is emptied. One test at a time: `--test-threads=1`.
//! `AREA_CLASSROOM_3_ROLE`: the code logs in as this role, which `oracle/probe.sh` gives the rights in `oracle/grants.toml` and no others.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::response::IntoResponse;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::config::reset_classroom_config_cache;
use crate::limits::tests::recorded;

/// The rows of a recording, one case after another.
pub(crate) struct Bench {
    pub cx: Cx,
    admin: PgConnection,
    sql: Value,
}

impl Bench {
    /// With the cases of `name`.
    pub(crate) async fn new(name: &str, sample: &str) -> (Self, Vec<Value>) {
        let url = std::env::var("AREA_CLASSROOM_3_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = match std::env::var("AREA_CLASSROOM_3_ROLE") {
            Ok(role) => {
                let (_, server) = url.split_once('@').unwrap();
                DbConfig::new(&format!("postgresql://{role}@{server}")).unwrap()
            }
            Err(_) => DbConfig::new(&url).unwrap().role_check(RoleCheck::Off),
        };
        let staff = ("ADMIN_EMAILS".to_owned(), "staff@example.test".to_owned());
        let mut cases = recorded(name, sample);
        let bench = Self {
            cx: Cx {
                db: Db::open(&config).unwrap(),
                fetch: Fetch::public().unwrap(),
                bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
                storage: None,
                config: Arc::new(Config::new([staff])),
            },
            admin: PgConnection::connect(&url).await.unwrap(),
            sql: cases.remove(0),
        };
        (bench, cases)
    }

    pub(crate) async fn raw(&mut self, sql: &str) {
        let sql = AssertSqlSafe(sql.to_owned());
        let done = sqlx::raw_sql(sql).execute(&mut self.admin).await;
        done.unwrap();
    }

    fn sql(&self, name: &str) -> String {
        self.sql[name].as_str().unwrap().to_owned()
    }

    async fn with(&mut self, sql: String, value: &Value) {
        let query = sqlx::query(AssertSqlSafe(sql)).bind(value);
        query.execute(&mut self.admin).await.unwrap();
    }

    pub(crate) async fn fill(&mut self, case: &Value) {
        self.raw("SET session_replication_role = replica").await;
        self.raw(&self.sql("clear")).await;
        for (table, rows) in case["rows"].as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let columns = row.as_object().unwrap().keys();
                let columns: Vec<String> = columns.map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let sql = format!(
                    "INSERT INTO \"{table}\" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::\"{table}\", $1::jsonb)"
                );
                self.with(sql, row).await;
            }
        }
        self.raw(&self.sql("expiry")).await;
        self.raw("SET session_replication_role = origin").await;
        if let Some(switch) = case.get("switch").filter(|switch| !switch.is_null()) {
            self.with(self.sql("switch"), switch).await;
        }
        reset_classroom_config_cache();
    }

    /// The rows as they are now.
    pub(crate) async fn state(&mut self) -> Value {
        let query = sqlx::query_scalar(AssertSqlSafe(self.sql("state")));
        let state: String = query.fetch_one(&mut self.admin).await.unwrap();
        js_compat::json::parse(&state).unwrap()
    }
}

/// As the route sends it.
pub(crate) fn sent(value: &impl Serialize) -> String {
    js_compat::json::stringify(value).unwrap()
}

pub(crate) fn time(value: &Value) -> DbTime {
    DbTime::from_millis(value.as_i64().unwrap()).unwrap()
}

/// `{ error, status }` as the oracle writes a refusal.
pub(crate) async fn refusal(error: ApiError) -> Value {
    let status = error.status.as_u16();
    let body = error.into_response().into_body();
    let body = axum::body::to_bytes(body, 1000).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    json!({ "error": body["error"], "status": status })
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn everybody_sees_what_they_see_in_typescript() {
    let sample = concat!(
        include_str!("../tests/fixtures/area-classroom-3-report.jsonl"),
        include_str!("../tests/fixtures/area-classroom-3-report-one.jsonl")
    );
    let (mut bench, cases) = Bench::new("report", sample).await;
    assert!(cases.len() > 5);
    for case in cases {
        bench.fill(&case).await;
        let db = &bench.cx.db;
        for (ask, want) in case["seen"].as_object().unwrap() {
            let (account, id) = ask.split_once(' ').unwrap();
            let account = Uuid::parse_str(account).unwrap();
            let ours = match session_for_viewer(db, id, account).await {
                Err(error) => refusal(error).await,
                Ok((s, viewer)) => {
                    let report = report_for(&s, viewer);
                    let talk = report.as_ref().map_or(1, |report| report.talk_seconds);
                    let report = report.map_or(json!("threw"), |r| {
                        js_compat::json::parse(&sent(&r)).unwrap()
                    });
                    let now = time(&case["now"]);
                    let seen = s.feedback.as_ref();
                    json!({
                        "viewer": viewer,
                        "report": report,
                        "previous": previous_scores(db, &s).await.unwrap(),
                        "celebrate": celebration_for(db, &s, viewer, talk, now).await.unwrap(),
                        "seen": seen.map(|f| [f.teacher_seen_at, f.learner_seen_at]),
                    })
                }
            };
            // Letter by letter: the order of the keys too.
            assert_eq!(sent(&ours), sent(want), "{ask} {}", case["rows"]);
        }
    }
    let nobody = session_for_viewer(&bench.cx.db, "s\0", Uuid::nil()).await;
    let nobody = refusal(nobody.err().unwrap()).await;
    assert_eq!(nobody["error"], "session_not_found");
}
