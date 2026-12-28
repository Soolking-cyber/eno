//! `budget.rs`, `config.rs`, `avatar.rs` and `audit.rs` on real rows, against what the TypeScript answered on the same ones (`oracle/db.ts`).
//!
//! `CLASSROOM_1_DB="$(fleetdb shared-lib_classroom-1)"`: it is emptied. One test at a time: `--test-threads=1`.
//! `CLASSROOM_1_ROLE`: the build logs in as this role, which `oracle/run.sh` gives the rights in `oracle/grants.toml` and no others.

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use uuid::Uuid;

use super::tests::as_json;
use super::*;
use crate::audit::{classroom_audit, classroom_audit_alone};
use crate::avatar::{AvatarRow, teacher_for_classroom};
use crate::budget::budget_use;

const CASES: &str = include_str!("../tests/fixtures/shared-lib_classroom-1-db.jsonl");

async fn raw(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

struct Bench {
    cx: Cx,
    admin: PgConnection,
    /// The statements of the recording.
    sql: Value,
    cases: Vec<Value>,
}

impl Bench {
    async fn new() -> Self {
        let url = std::env::var("CLASSROOM_1_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = match std::env::var("CLASSROOM_1_ROLE") {
            Ok(role) => {
                let (_, server) = url.split_once('@').unwrap();
                DbConfig::new(&format!("postgresql://{role}@{server}")).unwrap()
            }
            Err(_) => DbConfig::new(&url).unwrap().role_check(RoleCheck::Off),
        };
        let staff = ("ADMIN_EMAILS".to_owned(), "staff@example.test".to_owned());
        let mut cases: Vec<Value> = CASES
            .lines()
            .map(|line| js_compat::json::parse(line).unwrap())
            .collect();
        Self {
            cx: Cx {
                db: Db::open(&config).unwrap(),
                fetch: Fetch::public().unwrap(),
                bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
                storage: None,
                config: Arc::new(Config::new([staff])),
            },
            admin: PgConnection::connect(&url).await.unwrap(),
            sql: cases.remove(0),
            cases,
        }
    }

    fn sql(&self, name: &str) -> String {
        self.sql[name].as_str().unwrap().to_owned()
    }

    fn take(&mut self, kind: &str) -> Vec<Value> {
        let cases = self.cases.iter().filter(|case| case["kind"] == kind);
        let cases: Vec<Value> = cases.cloned().collect();
        assert!(!cases.is_empty(), "{kind}");
        cases
    }

    async fn fill(&mut self, tables: &Value) {
        raw(&mut self.admin, "SET session_replication_role = replica").await;
        let clear = self.sql("clear");
        raw(&mut self.admin, &clear).await;
        for (table, rows) in tables.as_object().unwrap() {
            for row in rows.as_array().unwrap() {
                let columns = row.as_object().unwrap().keys();
                let columns: Vec<String> = columns.map(|c| format!("\"{c}\"")).collect();
                let columns = columns.join(", ");
                let sql = format!(
                    "INSERT INTO \"{table}\" ({columns}) SELECT {columns} FROM jsonb_populate_record(null::\"{table}\", $1::jsonb)"
                );
                self.with(&sql, row).await;
            }
        }
        raw(&mut self.admin, "SET session_replication_role = origin").await;
    }

    async fn with(&mut self, sql: &str, value: &Value) {
        let query = sqlx::query(AssertSqlSafe(sql.to_owned())).bind(value);
        query.execute(&mut self.admin).await.unwrap();
    }

    async fn switch(&mut self, row: &Value) {
        raw(&mut self.admin, "DELETE FROM classroom_config").await;
        if !row.is_null() {
            let sql = self.sql("row");
            self.with(&sql, row).await;
        }
    }

    async fn state(&mut self, sql: &str) -> Value {
        let query = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()));
        query.fetch_one(&mut self.admin).await.unwrap()
    }

    /// The switch as this case left it. `staff`: also for the modes that ask who is staff.
    async fn check_switch(&mut self, case: &Value, staff: bool) {
        reset_classroom_config_cache();
        let config = read_classroom_config(&self.cx.db).await;
        assert_eq!(as_json(&config), case["config"], "{case}");
        let fresh = classroom_sweep_is_fresh(&self.cx.db).await;
        assert_eq!(case["fresh"], fresh, "{case}");
        let asks_staff = matches!(config.mode, ClassroomMode::Staff | ClassroomMode::Allowlist);
        if asks_staff && config.swept_ok && !staff {
            return;
        }
        for open in case["open"].as_array().unwrap() {
            let id = Uuid::parse_str(open[0].as_str().unwrap()).unwrap();
            let (is, config) = classroom_open_for(&self.cx, id, true).await.unwrap();
            assert_eq!(open[1], is, "{case}");
            assert_eq!(as_json(&config), case["config"]);
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn minutes_are_counted_as_in_typescript() {
    let mut bench = Bench::new().await;
    let clock = bench.sql("clock");
    raw(&mut bench.admin, &clock).await;
    let cases = bench.take("budget");
    assert!(cases.len() > 15);
    for case in cases {
        bench.fill(&case["rows"]).await;
        raw(&mut bench.admin, "DELETE FROM fake.clock").await;
        let set = "INSERT INTO fake.clock SELECT ($1::jsonb #>> '{}')::timestamptz";
        bench.with(set, &case["now"]).await;
        let see = bench.sql("see");
        let teacher = case["teacher"].as_str().unwrap().to_owned();
        let used = bench.cx.db.transaction(move |tx| {
            Box::pin(async move {
                sqlx::query(AssertSqlSafe(see)).execute(&mut **tx).await?;
                budget_use(tx, &teacher).await
            })
        });
        let used = used.await.unwrap();
        let ours = json!({
            "dayMinutes": used.day_minutes,
            "monthMinutes": used.month_minutes,
            "teacherMonthMinutes": used.teacher_month_minutes,
        });
        assert_eq!(ours, case["use"], "{case}");
    }
}

async fn switch_cases(staff: bool) {
    let mut bench = Bench::new().await;
    let cases = bench.take("config");
    bench.fill(&cases[0]["people"]).await;
    for case in cases {
        bench.switch(&case["row"]).await;
        bench.check_switch(&case, staff).await;
    }
    for case in bench.take("broken") {
        raw(&mut bench.admin, case["breaks"].as_str().unwrap()).await;
        bench.check_switch(&case, staff).await;
        raw(&mut bench.admin, case["mends"].as_str().unwrap()).await;
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_switch_is_read_and_stamped_as_in_typescript() {
    switch_cases(false).await;

    let mut bench = Bench::new().await;
    let stamped = bench.sql("stamped");
    for case in bench.take("stamp") {
        bench.switch(&case["row"]).await;
        if !case["row"].is_null() {
            let old = "UPDATE classroom_config SET updated_at = '2026-01-01Z'";
            raw(&mut bench.admin, old).await;
        }
        stamp_classroom_sweep(&bench.cx.db).await.unwrap();
        assert_eq!(bench.state(&stamped).await, case["state"], "{case}");
    }

    // What was read holds until it is dropped.
    reset_classroom_config_cache();
    let before = read_classroom_config(&bench.cx.db).await;
    assert_eq!(before.mode, ClassroomMode::Staff);
    raw(&mut bench.admin, "UPDATE classroom_config SET mode = 'all'").await;
    let kept = read_classroom_config(&bench.cx.db).await;
    assert!(Arc::ptr_eq(&kept, &before));
    let (open, now) = classroom_open_for(&bench.cx, Uuid::nil(), true)
        .await
        .unwrap();
    assert!(open);
    assert_eq!(now.mode, ClassroomMode::All);
    reset_classroom_config_cache();
}

/// Another request stores an older row all the time; the switch was just set to off.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_fresh_read_never_takes_the_row_of_another_request() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let mut bench = Bench::new().await;
    raw(
        &mut bench.admin,
        "DELETE FROM classroom_config; INSERT INTO classroom_config (id, mode, swept_at) VALUES (1, 'off', now())",
    )
    .await;
    let older = Arc::new(ClassroomConfig {
        mode: ClassroomMode::All,
        swept_ok: true,
        ..ClassroomConfig::off(true)
    });
    let stop = Arc::new(AtomicBool::new(false));
    let other = std::thread::spawn({
        let stop = Arc::clone(&stop);
        move || {
            while !stop.load(Ordering::Relaxed) {
                *cache() = Some((Instant::now(), Arc::clone(&older)));
            }
        }
    });
    let mut admitted = 0;
    for _ in 0..1000 {
        let (open, _) = classroom_open_for(&bench.cx, Uuid::nil(), true)
            .await
            .unwrap();
        admitted += usize::from(open);
    }
    stop.store(true, Ordering::Relaxed);
    other.join().unwrap();
    reset_classroom_config_cache();
    assert_eq!(admitted, 0, "of 1000 fresh reads");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_switch_opens_for_staff_as_in_typescript() {
    switch_cases(true).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn teacher_and_tutor_are_read_as_in_typescript() {
    let mut bench = Bench::new().await;
    let case = bench.take("rows").remove(0);
    bench.fill(&case["rows"]).await;
    for pair in case["teachers"].as_array().unwrap() {
        let id = Uuid::parse_str(pair[0].as_str().unwrap()).unwrap();
        let teacher = teacher_for_classroom(&bench.cx.db, id).await.unwrap();
        let ours = teacher.map(|t| {
            json!({
                "id": t.id,
                "profileId": t.profile_id,
                "fullName": t.full_name,
                "photoUrl": t.photo_url,
                "nationality": t.nationality,
                "status": t.status,
            })
        });
        assert_eq!(json!(ours), pair[1]);
    }
    for pair in case["avatars"].as_array().unwrap() {
        let row: AvatarRow = sqlx::query_as(
            r#"SELECT id, name, "bestFor", "backgroundId", "ownVoiceId", persona, greeting, traits, voice, look, "libraryAvatarId",
                      "customStatus", "photoConsentAt", "createdAt", "updatedAt" FROM "ClassroomAvatar" WHERE id = $1"#,
        )
        .bind(pair[0].as_str().unwrap())
        .fetch_one(&mut bench.admin)
        .await
        .unwrap();
        // The text, so the order too.
        assert_eq!(js_compat::json::stringify(&row).unwrap(), pair[1]);
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_consent_is_recorded_as_in_typescript() {
    let mut bench = Bench::new().await;
    let case = bench.take("audit").remove(0);
    let text = |name: &str| case[name].as_str().unwrap().to_owned();
    raw(&mut bench.admin, &text("empty")).await;
    for record in case["records"].as_array().unwrap() {
        let (action, detail) = (record[0].as_str().unwrap(), record[1].clone());
        classroom_audit_alone(&bench.cx.db, &text("account"), action, detail)
            .await
            .unwrap();
    }
    let photo = "classroom.photo.consent";
    let other = text("other");
    let undone = bench.cx.db.transaction(move |tx| {
        Box::pin(async move {
            classroom_audit(tx, &other, photo, json!({ "a": 1 })).await?;
            Err::<(), DbError>(sqlx::Error::RowNotFound.into())
        })
    });
    assert!(undone.await.is_err());
    let other = text("other");
    let lock = bench.cx.db.transaction(move |tx| {
        Box::pin(async move {
            classroom_audit(tx, &other, photo, json!({ "a": 1 })).await?;
            let lock = sqlx::query_scalar("SELECT current_setting('lock_timeout')");
            Ok::<String, DbError>(lock.fetch_one(&mut **tx).await?)
        })
    });
    assert_eq!(lock.await.unwrap(), case["lock"]);
    assert_eq!(bench.state(&text("log")).await, case["state"]);

    // Somebody holds the log: nothing is saved, after a second.
    let hold = "BEGIN; SELECT pg_advisory_xact_lock(hashtext('compliance_audit'))";
    raw(&mut bench.admin, hold).await;
    let started = Instant::now();
    let done = classroom_audit_alone(&bench.cx.db, &text("account"), photo, json!({})).await;
    assert_eq!(
        done.unwrap_err().kind(),
        eno_db::DbErrorKind::LockNotAvailable
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    raw(&mut bench.admin, "ROLLBACK").await;
    assert_eq!(bench.state(&text("log")).await, case["state"]);
    raw(&mut bench.admin, &text("empty")).await;
}
