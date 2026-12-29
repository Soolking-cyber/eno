//! The recordings of `oracle/pure.ts` and `oracle/db.ts`: what TypeScript composed, planned, answered and left in the database.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};

use super::*;

const COPY: &str = include_str!("../tests/fixtures/zalo_invite_copy.jsonl");
const PLAN: &str = include_str!("../tests/fixtures/zalo_invite_plan.jsonl");
const RUNS: &str = include_str!("../tests/fixtures/zalo_invite_db.jsonl");
const MORE_RUNS: &str = include_str!("../tests/fixtures/zalo_invite_db_more.jsonl");
const PARTS: &str = include_str!("../tests/fixtures/zalo_invite_db_parts.jsonl");

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

#[test]
fn composes_as_typescript_does() {
    let mut cases = 0;
    // A name cut in the middle of a letter: TypeScript keeps half of it, and Postgres makes it U+FFFD.
    for line in COPY.lines() {
        let case = js_compat::json::parse_bytes(line.as_bytes()).unwrap();
        let got = compose_cover_zalo_invite(case[0].as_str(), case[1].as_bool().unwrap());
        assert_eq!(got.as_deref(), case[2].as_str(), "{case}");
        cases += 1;
    }
    assert_eq!(cases, 106);
    let words = words().unwrap();
    assert!(!words.title.is_empty() && !words.chat_body.is_empty() && !words.bell_body.is_empty());
}

fn consent_of(value: &Value) -> Option<JobDmConsent> {
    value.as_object().map(|_| JobDmConsent {
        opt_in: value["optIn"].as_bool().unwrap(),
        notice_version: value["noticeVersion"].as_str().map(str::to_owned),
        paused_at: (!value["pausedAt"].is_null()).then(DbTime::now),
    })
}

#[test]
fn plans_as_typescript_does() {
    let mut cases = 0;
    for case in lines(PLAN) {
        let consent = case[0].as_array().map(|c| JobDmConsent {
            opt_in: c[0].as_bool().unwrap(),
            notice_version: c[1].as_str().map(str::to_owned),
            paused_at: c[2].as_bool().unwrap().then(DbTime::now),
        });
        let got = plan_of(
            consent.as_ref(),
            case[1].as_bool().unwrap(),
            i32::try_from(case[2].as_i64().unwrap()).unwrap(),
            case[3].as_bool().unwrap(),
        );
        assert_eq!(
            format!("{got:?}").to_ascii_lowercase(),
            case[4].as_str().unwrap(),
            "{case}"
        );
        cases += 1;
    }
    assert_eq!(cases, 136);
}

/// 12:00 in Vietnam on 1 December 2026, where the clock of the recording stands.
const NOW: i64 = 1_796_101_200_000;

/// The question from which on it is quiet (0: by the clock), and how many were asked.
static QUIET_FROM: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicUsize = AtomicUsize::new(0);

fn frozen() -> DbTime {
    DbTime::from_millis(NOW).unwrap()
}

fn counted_quiet(at: DbTime) -> bool {
    match QUIET_FROM.load(Ordering::SeqCst) {
        0 => is_quiet(at.millis()),
        from => ASKED.fetch_add(1, Ordering::SeqCst) + 1 >= from,
    }
}

const TEST_CLOCK: Clock = Clock {
    now: frozen,
    quiet: counted_quiet,
};

fn time(value: &Value) -> DbTime {
    DbTime::from_millis(value.as_i64().unwrap()).unwrap()
}

fn uuid(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

fn operator() -> Uuid {
    Uuid::parse_str("00000000-0000-4000-8000-000000000080").unwrap()
}

fn candidate(value: &Value) -> Candidate {
    Candidate {
        teacher_profile_id: value["teacherProfileId"].as_str().unwrap().to_owned(),
        profile_id: uuid(&value["profileId"]),
        first_name: value["firstName"].as_str().map(str::to_owned),
        consent: consent_of(&value["consent"]),
    }
}

async fn call(cx: &Cx, name: &str, args: &Value) -> Result<String, Error> {
    let word = |result: SendResult| format!("\"{}\"", format!("{result:?}").to_ascii_lowercase());
    Ok(match name {
        "run" | "big" | "lockedrun" => {
            let (dry, now) = match name {
                "run" => (args[0].as_bool().unwrap(), time(&args[1])),
                "big" => (args[0].as_bool().unwrap(), frozen()),
                _ => (args[1].as_bool().unwrap(), frozen()),
            };
            let from = if name == "run" {
                args[2].as_u64().unwrap()
            } else {
                0
            };
            QUIET_FROM.store(usize::try_from(from).unwrap(), Ordering::SeqCst);
            ASKED.store(0, Ordering::SeqCst);
            serde_json::to_string(&run_with(cx, dry, now, TEST_CLOCK).await?)?
        }
        "chat" => word(
            invite_in_chat(
                cx,
                &candidate(&args[0]),
                operator(),
                time(&args[1]),
                time(&args[2]),
            )
            .await?,
        ),
        "bell" => word(
            invite_by_bell(&cx.db, &candidate(&args[0]), time(&args[1]), time(&args[2])).await?,
        ),
        "candidates" => {
            let seen: Vec<String> = args[1]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| id.as_str().unwrap().to_owned())
                .collect();
            let found = load_candidates(&cx.db, args[0].as_i64().unwrap(), &seen).await?;
            let found: Vec<Value> = found
                .iter()
                .map(|c| {
                    let consent = c
                        .consent
                        .as_ref()
                        .map(|k| json!([k.opt_in, k.notice_version, k.paused_at.is_some()]));
                    json!([c.teacher_profile_id, c.profile_id, c.first_name, consent])
                })
                .collect();
            serde_json::to_string(&found)?
        }
        other => panic!("unknown call {other}"),
    })
}

async fn replay(cx: &Cx, admin: &mut PgConnection, url: &str, recorded: &str) -> usize {
    let mut recorded = lines(recorded);
    let head = recorded.next().unwrap();
    let mut steps = 0;
    for (step, line) in recorded.enumerate() {
        for number in line[0].as_array().unwrap() {
            let number = usize::try_from(number.as_u64().unwrap()).unwrap();
            let sql = head["statements"][number].as_str().unwrap().to_owned();
            admin.execute(AssertSqlSafe(sql)).await.unwrap();
        }
        let (name, args) = (line[1].as_str().unwrap(), &line[2]);
        let mut other = None;
        if name == "lockedrun" {
            let mut conn = PgConnection::connect(url).await.unwrap();
            conn.execute("BEGIN").await.unwrap();
            sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
                .bind(format!("teacher-job-dm:{}", args[0].as_str().unwrap()))
                .execute(&mut conn)
                .await
                .unwrap();
            other = Some(conn);
        }
        let got = call(cx, name, args)
            .await
            .unwrap_or_else(|error| format!("{error}"));
        if let Some(mut conn) = other {
            conn.execute("ROLLBACK").await.unwrap();
        }
        assert_eq!(got, line[3].to_string(), "step {step}: {name} {args}");
        let big = name == "big";
        let query = head[if big { "counts" } else { "state" }]
            .as_str()
            .unwrap()
            .to_owned();
        let left: String = sqlx::query_scalar(AssertSqlSafe(query))
            .fetch_one(&mut *admin)
            .await
            .unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        if big {
            assert_eq!(left, line[4], "step {step}: {name} {args}");
        } else {
            let tables = head["tables"].as_array().unwrap();
            for (table, row) in tables.iter().zip(line[4].as_array().unwrap()) {
                let row = usize::try_from(row.as_u64().unwrap()).unwrap();
                let table = table.as_str().unwrap();
                assert_eq!(
                    left[table], head["rows"][row],
                    "{table} after step {step}: {name} {args}"
                );
            }
        }
        steps += 1;
    }
    steps
}

/// `ZALO_INVITE_1_DB="$(fleetdb area-cron-cover-zalo-invite-1)"`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn leaves_the_database_as_typescript_does() {
    let url = std::env::var("ZALO_INVITE_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let cx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::default(),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let runs = replay(&cx, &mut admin, &url, RUNS).await;
    let more = replay(&cx, &mut admin, &url, MORE_RUNS).await;
    let parts = replay(&cx, &mut admin, &url, PARTS).await;
    assert_eq!(runs + more + parts, 147);

    // A stop of the service ends the run before the next teacher, and the lock is free again.
    let head = lines(RUNS).next().unwrap();
    for number in lines(RUNS).nth(1).unwrap()[0].as_array().unwrap() {
        let number = usize::try_from(number.as_u64().unwrap()).unwrap();
        let sql = head["statements"][number].as_str().unwrap().to_owned();
        admin.execute(AssertSqlSafe(sql)).await.unwrap();
    }
    QUIET_FROM.store(0, Ordering::SeqCst);
    cx.db.stop_jobs();
    let cut = run_with(&cx, false, frozen(), TEST_CLOCK).await;
    assert!(matches!(cut, Err(Error::Other(_))), "{cut:?}");
    let held: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM kv_store WHERE key = 'job-dms:run') + (SELECT count(*) FROM \"Notification\")",
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(held, 0);
}
