#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

/// The first line of the fixture; every other line is a [`Case`]. TypeScript wrote them on an empty database.
#[derive(Deserialize)]
struct World {
    now: i64,
    /// Prints the notifications that are left.
    state: String,
    base: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    sql: Vec<String>,
    undo: Vec<String>,
    /// What the push answers for a profile, 1 for the others; a word is a failure.
    push: HashMap<Uuid, Value>,
    /// Seller, conversation, listing, kind, reminder: one notice instead of a run.
    notify: Option<(Uuid, String, String, String, bool)>,
    runs: u32,
    answers: Vec<Value>,
    pushes: Vec<Value>,
    left: Vec<Value>,
}

/// Keeps what was sent.
#[derive(Default)]
struct Phone {
    answers: HashMap<Uuid, Value>,
    sent: Mutex<Vec<Value>>,
}

impl Push for Phone {
    fn send_to_profile(
        &self,
        profile: Uuid,
        payload: PushPayload,
    ) -> BoxFuture<'_, Result<u32, Error>> {
        Box::pin(async move {
            self.sent.lock().unwrap().push(json!([profile, payload]));
            match self.answers.get(&profile) {
                None => Ok(1),
                Some(Value::Number(n)) => Ok(u32::try_from(n.as_u64().unwrap()).unwrap()),
                Some(_) => Err(Error::Other("push".into())),
            }
        })
    }
}

/// The rows alone; the gate and the staff rule belong to `user_blocks`.
async fn blocked(db: &Db, a: Uuid, b: Uuid) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ForumUserBlock" WHERE ("blockerProfileId" = $1 AND "blockedProfileId" = $2)
            OR ("blockerProfileId" = $2 AND "blockedProfileId" = $1))"#,
    )
    .bind(a)
    .bind(b)
    .fetch_one(db)
    .await?)
}

/// A long list as TypeScript recorded it: how many, the first and the last.
fn short(list: Vec<Value>, recorded: &[Value]) -> Vec<Value> {
    if recorded.first().is_some_and(Value::is_number) {
        let ends = [list.first().cloned(), list.last().cloned()];
        std::iter::once(json!(list.len()))
            .chain(ends.into_iter().flatten())
            .collect()
    } else {
        list
    }
}

/// `ENO_LIB9_DB="$(fleetdb shared-lib-9)"`. The database is emptied. `ENO_LIB9_APP`: the login of the service that `oracle/role.sh` makes, for
/// everything the code itself reads and writes.
async fn databases() -> (Db, PgConnection) {
    let url = std::env::var("ENO_LIB9_DB").unwrap();
    let app = std::env::var("ENO_LIB9_APP").unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
    }
    let config = DbConfig::new(&app).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    (db, PgConnection::connect(&url).await.unwrap())
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_pushes_and_rows_as_typescript() {
    let (db, mut admin) = databases().await;
    let full = std::env::var("ENO_LIB9_FULL")
        .ok()
        .map(|dir| std::fs::read_to_string(format!("{dir}/reminders.jsonl")).unwrap());
    let mut lines = full
        .as_deref()
        .unwrap_or(include_str!(
            "../tests/fixtures/shared-lib-9-reminders.jsonl"
        ))
        .lines();
    let world: World = serde_json::from_str(lines.next().unwrap()).unwrap();
    let now = DbTime::from_millis(world.now).unwrap();
    let mut count = 0;
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        for sql in world.base.iter().chain(&case.sql) {
            run(&mut admin, sql).await;
        }
        let phone = Phone {
            answers: case.push,
            ..Phone::default()
        };
        let mut answers = Vec::new();
        for _ in 0..case.runs {
            answers.push(match &case.notify {
                None => json!(remind(&db, &phone, now, |a, b| blocked(&db, a, b)).await),
                Some((seller, conversation_id, listing_id, kind, reminder)) => {
                    let notice = DealRequestNotice {
                        seller_profile_id: *seller,
                        conversation_id,
                        listing_id,
                        kind,
                    };
                    notify_deal_request(&db, &phone, notice, *reminder)
                        .await
                        .map_or(json!("throws"), |n| json!(n))
                }
            });
        }
        for sql in &case.undo {
            run(&mut admin, sql).await;
        }
        let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(world.state.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let left: Vec<Value> = serde_json::from_str(&left).unwrap();
        assert_eq!(answers, case.answers, "{}", case.name);
        let sent = phone.sent.into_inner().unwrap();
        assert_eq!(short(sent, &case.pushes), case.pushes, "{}", case.name);
        assert_eq!(short(left, &case.left), case.left, "{}", case.name);
        count += 1;
    }
    assert!(count > 30, "{count}");
}

async fn run(connection: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(connection).await.unwrap();
}

/// The block check of `user_blocks`: nothing is blocked while the switch `ugc-safety` is off, and never with staff on a side.
/// `oracle/blocks.ts` ran the TypeScript.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_block_counts_only_with_the_switch_on_and_without_staff() {
    #[derive(Deserialize)]
    struct Start {
        now: i64,
        rows: Vec<String>,
    }
    let (db, mut admin) = databases().await;
    let mut lines = include_str!("../tests/fixtures/shared-lib-9-blocks.jsonl").lines();
    let start: Start = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut runs = 0;
    for line in lines {
        let (env, answer, chats, pushes): (HashMap<String, String>, Value, Vec<String>, usize) =
            serde_json::from_str(line).unwrap();
        for sql in &start.rows {
            run(&mut admin, sql).await;
        }
        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(env)),
        };
        let phone = Phone::default();
        let now = DbTime::from_millis(start.now).unwrap();
        let count = send_deal_request_reminders(&cx, &phone, now).await;
        let left: Vec<String> =
            sqlx::query_scalar(r#"SELECT "conversationId" FROM "Notification" ORDER BY 1"#)
                .fetch_all(&mut admin)
                .await
                .unwrap();
        assert_eq!((json!(count), left), (answer, chats), "{line}");
        assert_eq!(phone.sent.into_inner().unwrap().len(), pushes, "{line}");
        runs += 1;
    }
    assert_eq!(runs, 4);
}

/// A handler's work must be able to change threads.
#[test]
fn a_run_can_be_spawned() {
    fn spawnable<F: Future + Send>(_: impl Fn(Cx, Phone) -> F) {}
    spawnable(|cx, phone| async move {
        send_deal_request_reminders(&cx, &phone, DbTime::now()).await;
    });
}
