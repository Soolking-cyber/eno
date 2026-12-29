//! Tests of `zalo.rs`. The fixtures are recorded by `oracle/db.ts`: a seed, then calls with what TypeScript answered and left.
//!
//! `ENO_TEACHERS_11_DB="$(fleetdb shared-lib_teachers-11)"`: a throwaway database with the site's tables. `ENO_TEACHERS_11_APP`, when
//! set: another login to the same database for everything the code itself reads and writes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use eno_core::cx::Config;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::json;
use tokio::sync::{Mutex, MutexGuard};

use super::*;
use crate::test_people::{all_signed_in, own};

const PLAIN: [&str; 2] = [
    include_str!("../tests/fixtures/zalo_plain_1.jsonl"),
    include_str!("../tests/fixtures/zalo_plain_2.jsonl"),
];
const NUMBERS: [&str; 1] = [include_str!("../tests/fixtures/zalo_numbers_1.jsonl")];
const HOUR_MS: i64 = 3_600_000;

#[test]
fn the_school_is_named_as_type_script_names_it() {
    assert_eq!(school_name(Some("  A  "), Some("B")), "A");
    assert_eq!(school_name(Some(""), Some("B ")), "B");
    // Only an empty text falls through, not one of spaces.
    assert_eq!(school_name(Some("   "), Some("B")), NO_NAME);
    assert_eq!(school_name(None, None), NO_NAME);
    assert_eq!(school_name(Some("\u{feff}\u{a0}"), None), NO_NAME);
    let long = format!("{}😀", "x".repeat(79));
    assert_eq!(
        school_name(Some(&long), None),
        format!("{}\u{fffd}", "x".repeat(79))
    );
    let cut = format!("{} y", "x".repeat(79));
    assert_eq!(
        school_name(Some(&cut), None),
        format!("{} ", "x".repeat(79))
    );
}

#[test]
fn a_stamp_matches_only_the_stored_instant() {
    let at = DbTime::from_millis(1_790_000_000_123);
    let text = json!(at.unwrap().to_string());
    assert!(same_stamp(Some(&text), at));
    assert!(same_stamp(None, None));
    assert!(same_stamp(Some(&Value::Null), None));
    assert!(!same_stamp(None, at));
    assert!(!same_stamp(Some(&Value::Null), at));
    assert!(!same_stamp(Some(&text), None));
    assert!(!same_stamp(Some(&json!("")), at));
    assert!(!same_stamp(Some(&json!("yesterday")), at));
    assert!(!same_stamp(Some(&json!(1_790_000_000_123_i64)), at));
}

#[test]
fn three_places_and_no_queue() {
    let slots = RevealSlots::default();
    let held: Vec<_> = (0..3).map(|_| slots.take().unwrap()).collect();
    assert!(slots.clone().take().is_none());
    drop(held);
    assert!(slots.take().is_some());
}

struct World {
    /// The tables are emptied, so one test at a time.
    _turn: MutexGuard<'static, ()>,
    cx: Cx,
    admin: PgConnection,
    dump: String,
    steps: Vec<(Value, String)>,
}

async fn world(files: &[&str]) -> World {
    static TURN: Mutex<()> = Mutex::const_new(());
    let turn = TURN.lock().await;
    let url = std::env::var("ENO_TEACHERS_11_DB").unwrap();
    let app = std::env::var("ENO_TEACHERS_11_APP").unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
            "not a throwaway database"
        );
    }
    let db = DbConfig::new(&app).unwrap().role_check(RoleCheck::Off);
    let settings = [
        ("IDENTITY_HASH_PEPPER", "test-pepper"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
    ];
    let cx = Cx {
        db: Db::connect(&db).await.unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    all_signed_in(&mut admin).await;
    let text = files.concat();
    let mut lines = text.lines();
    let empty: String = serde_json::from_str(lines.next().unwrap()).unwrap();
    let seed: Vec<String> = serde_json::from_str(lines.next().unwrap()).unwrap();
    let dump: String = serde_json::from_str(lines.next().unwrap()).unwrap();
    for sql in std::iter::once(empty).chain(seed) {
        run(&mut admin, sql).await;
    }
    // The recordings also sweep at hours that are still to come.
    let functions = include_str!("../../../../scripts/rust-login-timers.sql")
        .lines()
        .filter(|line| !line.ends_with("-- the clock"))
        .collect::<Vec<_>>()
        .join("\n");
    let functions = sqlx::raw_sql(AssertSqlSafe(functions));
    functions.execute(&mut admin).await.unwrap();
    World {
        _turn: turn,
        cx,
        admin,
        dump,
        steps: lines.map(|l| serde_json::from_str(l).unwrap()).collect(),
    }
}

async fn run(admin: &mut PgConnection, sql: String) {
    sqlx::query(AssertSqlSafe(sql))
        .execute(admin)
        .await
        .unwrap();
}

/// What changes with the day of the run, as `norm` of the oracle writes it.
fn norm(v: Value) -> Value {
    match v {
        Value::String(s) => {
            let stamp = s.len() == 24
                && s.starts_with("20")
                && s.ends_with('Z')
                && s.as_bytes()[10] == b'T';
            if stamp && s.ends_with("T17:00:00.000Z") {
                json!("{reset}")
            } else if stamp && s.as_str() >= "2021" {
                json!("{now}")
            } else {
                Value::String(s)
            }
        }
        Value::Array(a) => a.into_iter().map(norm).collect(),
        Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| (k, norm(v))).collect()),
        other => other,
    }
}

fn saved(result: Result<CoverZaloState, SaveZaloError>) -> Value {
    match result {
        Ok(state) => serde_json::to_value(state).unwrap(),
        Err(error) => json!({"error": error.message().unwrap_or_else(|| panic!("{error:?}"))}),
    }
}

async fn replay(files: &[&str]) {
    let mut w = world(files).await;
    let slots = RevealSlots::default();
    let mut last = std::collections::HashMap::new();
    for (i, (step, expected)) in std::mem::take(&mut w.steps).into_iter().enumerate() {
        let text = |n: usize| step[n].as_str();
        let id = |n: usize| Uuid::parse_str(step[n].as_str().unwrap()).unwrap();
        let db = &w.cx.db;
        let answer = match text(0).unwrap() {
            "sql" => {
                run(&mut w.admin, text(1).unwrap().to_owned()).await;
                Value::Null
            }
            "read" => {
                let state = serde_json::to_value(read_cover_zalo(db, own(id(1))).await.unwrap());
                let state = state.unwrap();
                last.insert(id(1), state["base"].clone());
                state
            }
            "save" => {
                let mut raw = step[2].clone();
                if raw.get("base") == Some(&json!("LAST")) {
                    raw["base"] = last[&id(1)].clone();
                }
                saved(save_cover_zalo(db, own(id(1)), &raw, text(3)).await)
            }
            "stand" => {
                let standing =
                    zalo_standing(&w.cx, id(1), text(2).unwrap(), text(3), DbTime::now()).await;
                serde_json::to_value(standing.unwrap()).unwrap()
            }
            op @ ("reveal" | "late") => {
                let back = if op == "late" { 48 * HOUR_MS } else { 0 };
                let now = DbTime::from_millis(DbTime::now().millis() - back).unwrap();
                let listing = text(2).unwrap();
                let shown = reveal_zalo(&w.cx, &slots, id(1), listing, text(3), now).await;
                serde_json::to_value(shown.unwrap()).unwrap()
            }
            "withdraw" => {
                let (profile_id, teacher) = (id(1), text(2).unwrap().to_owned());
                let ip = text(4).map(str::to_owned);
                let (cover_open, by_sweep) = (step[3] == true, step[5] == true);
                let done: Result<bool, DbError> = db
                    .transaction(move |tx| {
                        Box::pin(async move {
                            let a = WithdrawZalo {
                                profile_id,
                                teacher_profile_id: &teacher,
                                cover_open,
                                actor_ip: ip.as_deref(),
                                by_sweep,
                            };
                            let wait = "SELECT current_setting('lock_timeout')";
                            let before: String =
                                sqlx::query_scalar(wait).fetch_one(&mut **tx).await?;
                            let done = withdraw_zalo_for_cover_off(tx, a).await?;
                            let after: String =
                                sqlx::query_scalar(wait).fetch_one(&mut **tx).await?;
                            assert_eq!(before, after, "the wait is put back");
                            Ok(done)
                        })
                    })
                    .await;
                json!(done.unwrap())
            }
            "sweep" => {
                let later = DbTime::now().millis() + step[1].as_i64().unwrap() * HOUR_MS;
                let swept = sweep_zalo(db, DbTime::from_millis(later).unwrap()).await;
                serde_json::to_value(swept.unwrap()).unwrap()
            }
            "rows" => {
                let rows: String = sqlx::query_scalar(AssertSqlSafe(w.dump.clone()))
                    .fetch_one(&mut w.admin)
                    .await
                    .unwrap();
                serde_json::from_str(&rows).unwrap()
            }
            other => panic!("{other}"),
        };
        assert_eq!(norm(answer).to_string(), expected, "step {i}: {step}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn standing_reveal_switch_off_and_sweep_as_type_script() {
    replay(&PLAIN).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn switching_a_number_on_as_type_script() {
    replay(&NUMBERS).await;
}

async fn count(w: &mut World, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&mut w.admin)
        .await
        .unwrap()
}

const TODAYS: &str = r#"SELECT count(*) FROM "TeacherZaloReveal" WHERE "day" > '2021'"#;
const BELLS: &str = r#"SELECT count(*) FROM "Notification""#;

fn school(n: u32) -> Uuid {
    Uuid::parse_str(&format!("00000000-0000-4000-8000-{n:012}")).unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_school_tapping_twice_at_once_gets_one_number() {
    let mut w = world(&PLAIN).await;
    let slots = RevealSlots::default();
    let now = DbTime::now();
    let tap = |listing| reveal_zalo(&w.cx, &slots, school(1), listing, None, now);
    let (a, b) = tokio::join!(tap("l-tp-a"), tap("l-tp-b"));
    let both = [a.unwrap().unwrap(), b.unwrap().unwrap()];
    let shown = both.iter().filter(|r| matches!(r, RevealResult::Ok { .. }));
    assert_eq!(shown.count(), 1);
    assert!(both.iter().any(|r| matches!(
        r,
        RevealResult::Refused {
            reason: ZaloReason::Limit,
            ..
        }
    )));
    assert_eq!(count(&mut w, TODAYS).await, 1);
    assert_eq!(count(&mut w, BELLS).await, 1);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn with_every_place_taken_a_tap_is_busy_and_counts_nothing() {
    let mut w = world(&PLAIN).await;
    let slots = RevealSlots::default();
    let held: Vec<_> = (0..3).map(|_| slots.take().unwrap()).collect();
    let tap = reveal_zalo(&w.cx, &slots, school(1), "l-tp-a", None, DbTime::now()).await;
    let Some(RevealResult::Refused {
        reason, standing, ..
    }) = tap.unwrap()
    else {
        panic!("not refused");
    };
    assert_eq!(reason, ZaloReason::Busy);
    assert_eq!(
        (standing.available, standing.used, standing.reason),
        (true, 0, None)
    );
    assert_eq!(count(&mut w, TODAYS).await, 0);
    drop(held);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn without_its_bell_a_reveal_is_not_kept() {
    let mut w = world(&PLAIN).await;
    let slots = RevealSlots::default();
    let refuse = r#"ALTER TABLE "Notification" ADD CONSTRAINT no_bell CHECK (false) NOT VALID"#;
    run(&mut w.admin, refuse.to_owned()).await;
    let tap = reveal_zalo(&w.cx, &slots, school(1), "l-tp-a", None, DbTime::now()).await;
    let undo = r#"ALTER TABLE "Notification" DROP CONSTRAINT no_bell"#;
    run(&mut w.admin, undo.to_owned()).await;
    assert!(tap.is_err());
    assert_eq!(count(&mut w, TODAYS).await, 0);
    assert!(
        (0..3)
            .map(|_| slots.take())
            .collect::<Vec<_>>()
            .iter()
            .all(Option::is_some)
    );
}
