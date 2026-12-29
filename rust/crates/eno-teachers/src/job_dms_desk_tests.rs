//! The recordings of `oracle/db.ts`, and the database that the tests of `job_dms_consent.rs` share.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;

use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use tokio::sync::{Mutex, MutexGuard};

use super::*;

pub(crate) fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

pub(crate) fn millis(value: &Value) -> DbTime {
    DbTime::from_millis(value.as_i64().unwrap()).unwrap()
}

/// One recorded step.
pub(crate) struct Case {
    pub(crate) call: String,
    pub(crate) args: Value,
    answer: Value,
    left: Value,
    /// Holds the teacher's lock while a `locked…` step runs.
    other: Option<PgConnection>,
}

/// Runs a recording step by step on `JOB_DMS_1_DB="$(fleetdb shared-lib_teachers_job-dms-1)"`: first the statements that make a step's rows,
/// then the step, and then every table must hold what TypeScript left in it. It empties the tables, so one recording at a time.
/// With `JOB_DMS_1_LOGIN`, another login of the same database, the steps run as that one (`oracle/login.sql`).
pub(crate) struct Replay {
    _turn: MutexGuard<'static, ()>,
    pub(crate) cx: Cx,
    pub(crate) admin: PgConnection,
    url: String,
    head: Value,
    steps: std::vec::IntoIter<Value>,
}

impl Replay {
    pub(crate) async fn new(recorded: &str) -> Self {
        static TURN: Mutex<()> = Mutex::const_new(());
        let turn = TURN.lock().await;
        let url = std::env::var("JOB_DMS_1_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
            "not a throwaway database"
        );
        let login = std::env::var("JOB_DMS_1_LOGIN").unwrap_or_else(|_| url.clone());
        assert_eq!(login.split('@').nth(1), url.split('@').nth(1));
        let config = DbConfig::new(&login).unwrap().role_check(RoleCheck::Off);
        let mut admin = PgConnection::connect(&url).await.unwrap();
        crate::test_people::all_signed_in(&mut admin).await;
        let mut lines = recorded
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        Self {
            _turn: turn,
            cx: Cx {
                db: Db::connect(&config).await.unwrap(),
                fetch: eno_fetch::Fetch::public().unwrap(),
                bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
                storage: None,
                config: Arc::default(),
            },
            admin,
            url,
            head: lines.next().unwrap(),
            steps: lines.collect::<Vec<_>>().into_iter(),
        }
    }

    pub(crate) async fn next(&mut self) -> Option<Case> {
        let step = self.steps.next()?;
        for number in step[0].as_array().unwrap() {
            let number = usize::try_from(number.as_u64().unwrap()).unwrap();
            let sql = self.head["statements"][number].as_str().unwrap();
            let sql = AssertSqlSafe(sql.to_owned());
            self.admin.execute(sql).await.unwrap();
        }
        let call = step[1].as_str().unwrap().to_owned();
        let mut other = None;
        if call.starts_with("locked") {
            let mut conn = PgConnection::connect(&self.url).await.unwrap();
            conn.execute("BEGIN").await.unwrap();
            sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
                .bind(format!("teacher-job-dm:{}", step[2][0].as_str().unwrap()))
                .execute(&mut conn)
                .await
                .unwrap();
            other = Some(conn);
        }
        if let Some(id) = step[2][0].as_str().and_then(|id| id.parse().ok()) {
            crate::test_people::sign_in(&mut self.admin, id).await;
        }
        Some(Case {
            call,
            args: step[2].clone(),
            answer: step[3].clone(),
            left: step[4].clone(),
            other,
        })
    }

    pub(crate) async fn compare(&mut self, case: &Case, got: &Value) {
        let Case { call, args, .. } = case;
        assert_eq!(got, &case.answer, "{call} {args}");
        let sql = self.head["state"].as_str().unwrap().to_owned();
        let left: String = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        let tables = self.head["tables"].as_array().unwrap();
        let recorded = case.left.as_array().unwrap();
        assert_eq!(tables.len(), recorded.len());
        for (table, number) in tables.iter().zip(recorded) {
            let table = table.as_str().unwrap();
            let number = usize::try_from(number.as_u64().unwrap()).unwrap();
            let expected = &self.head["rows"][number];
            assert_eq!(&left[table], expected, "{table} after {call} {args}");
        }
        assert_eq!(case.other.is_some(), call.starts_with("locked"));
    }
}

fn is_cuid(id: &str) -> bool {
    let mut chars = id.chars();
    id.len() == 25
        && chars.next() == Some('c')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// What the stand-in for `push.ts` was given.
fn pushed(teacher: &Value) -> Value {
    let text = |text: PushText| match text {
        PushText::Pair { vi, en } => json!({ "vi": vi, "en": en }),
        PushText::Plain(text) => json!(text),
    };
    let push = push_for("{ID}");
    json!([{ "to": teacher, "title": text(push.title), "body": push.body.map(text), "url": push.url, "tag": push.tag }])
}

async fn bells(cx: &Cx) -> i64 {
    sqlx::query_scalar(r#"SELECT count(*) FROM "Notification""#)
        .fetch_one(&cx.db)
        .await
        .unwrap()
}

async fn sent(cx: &Cx, a: &Value) -> Value {
    let text = |n: usize| a[n].as_str().unwrap().to_owned();
    let jobs = a[6].as_array().unwrap().iter().map(|job| SentJob {
        key: job["key"].as_str().unwrap().to_owned(),
        score: i32::try_from(job["score"].as_i64().unwrap()).unwrap(),
        reasons: serde_json::from_value(job["reasons"].clone()).unwrap(),
    });
    let m = JobDm {
        teacher: uuid(&a[0]),
        operator: uuid(&a[1]),
        kind: if a[2] == "jobs" {
            DmKind::Jobs
        } else {
            DmKind::Cover
        },
        day: text(3),
        text: text(4),
        replies_read_at: millis(&a[5]),
        jobs: jobs.collect(),
    };
    let before = bells(cx).await;
    match send_job_dm(cx, m).await {
        Err(_) => json!("THROWS"),
        Ok(SendOutcome::NotSent(NotSent::Held)) => json!("held"),
        Ok(SendOutcome::NotSent(NotSent::Duplicate)) => json!("duplicate"),
        Ok(SendOutcome::Sent {
            conversation_id,
            message_id,
        }) => {
            let rang = bells(cx).await > before;
            json!([
                if is_cuid(&conversation_id) {
                    "NEW"
                } else {
                    &conversation_id
                },
                is_cuid(&message_id),
                if rang { pushed(&a[0]) } else { json!([]) }
            ])
        }
    }
}

fn settings(own: &Value, rental: &Value) -> Config {
    let set = [
        ("JOBS_DESK_OPERATOR_EMAIL", own),
        ("RENTAL_CHECK_OPERATOR_EMAIL", rental),
    ];
    Config::new(
        set.into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value.as_str()?.to_owned()))),
    )
}

fn or_throws(done: Result<bool, Error>) -> Value {
    done.map_or_else(|_| json!("THROWS"), |changed| json!(changed))
}

/// See [`Replay`].
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn messages_and_answers_as_the_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib_teachers_job-dms-1-desk.jsonl");
    let mut replay = Replay::new(recorded).await;
    let cx = replay.cx.clone();
    let db = &cx.db;
    let mut compared = 0;
    while let Some(case) = replay.next().await {
        let a = &case.args;
        let thread = || a[2].as_str().unwrap();
        let got = match case.call.as_str() {
            "send" | "lockedSend" => sent(&cx, a).await,
            "pause" => {
                let (reply_at, now) = (millis(&a[3]), millis(&a[4]));
                or_throws(
                    pause_job_dms(db, uuid(&a[0]), uuid(&a[1]), thread(), reply_at, now).await,
                )
            }
            "stop" => {
                let (reply_at, now) = (millis(&a[3]), millis(&a[4]));
                or_throws(honour_stop(db, uuid(&a[0]), uuid(&a[1]), thread(), reply_at, now).await)
            }
            "resume" => json!(
                resume_job_dms(db, uuid(&a[0]), millis(&a[1]))
                    .await
                    .unwrap()
            ),
            "operator" => {
                let cfg = settings(&a[0], &a[1]);
                let id = resolve_jobs_operator_profile_id(db, &cfg).await.unwrap();
                json!([jobs_operator_email(&cfg), id])
            }
            call => panic!("{call}"),
        };
        replay.compare(&case, &got).await;
        compared += 1;
    }
    assert_eq!(compared, 153);
}

#[test]
fn what_counts_as_not_sent() {
    let of = |code: DeskError| abort_reason(&code);
    assert_eq!(of(DeskError::Held), Some(NotSent::Held));
    let gone = DbError::from(sqlx::Error::RowNotFound);
    assert_eq!(of(gone.into()), None);
}
