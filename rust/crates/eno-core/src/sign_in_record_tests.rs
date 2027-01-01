//! `sign_in_record.rs` against what `oracle/signin.ts` recorded: the TypeScript, through its own Prisma client, on the same steps.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::{DbConfig, RoleCheck};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// 2026-12-13T01:02:03.456Z, the clock of the recording.
const NOW: i64 = 1_797_123_723_456;
const LAST_OF_9999: i64 = 253_402_300_799_999;

#[test]
fn a_token_names_the_session_the_typescript_reads_from_it() {
    let now = DbTime::from_millis(NOW).unwrap();
    let mut compared = 0;
    for line in include_str!("../tests/fixtures/shared-lib-52-sessions.jsonl").lines() {
        let [claims, mut expected]: [Value; 2] = serde_json::from_str(line).unwrap();
        // A year beyond 9999 is a `Date` in JavaScript whose write fails; here there is none to write.
        if expected[2].as_i64().is_some_and(|ms| ms > LAST_OF_9999) {
            expected[2] = Value::Null;
        }
        let got = session_of(&claims, now).map(|s| {
            json!([
                s.session_id,
                s.profile_id,
                s.signed_in_at.map(DbTime::millis)
            ])
        });
        assert_eq!(json!(got), expected, "{line}");
        compared += 1;
    }
    assert!(compared > 400, "{compared}");
}

#[test]
fn only_a_real_address_is_one() {
    let cases: Vec<(String, Option<String>)> = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-52-addresses.json"
    ))
    .unwrap();
    for (text, expected) in cases {
        // Node takes an address with a zone, and Postgres then refuses it.
        let expected = expected.filter(|ip| !ip.contains('%'));
        let expected = expected.map(|ip| ip.parse::<IpAddr>().unwrap());
        assert_eq!(address_of(&text), expected, "{text}");
    }
    assert_eq!(address_of("off-edge"), None);
    assert_eq!(address_of("anon"), None);
}

#[test]
fn a_session_is_claimed_once_and_a_pause_stops_all() {
    let mut noted = Noted::default();
    assert!(noted.claim("a", 5));
    assert!(!noted.claim("a", 5));
    noted.sessions.remove("a");
    noted.paused_until = 60_000;
    assert!(!noted.claim("a", 59_999) && !noted.claim("b", 59_999));
    assert!(noted.claim("a", 60_000));
}

#[test]
fn what_was_noted_is_forgotten_when_full() {
    let mut noted = Noted::default();
    for n in 0..NOTED_MAX {
        assert!(noted.claim(&n.to_string(), 0));
    }
    assert!(!noted.claim("0", 0));
    assert!(noted.claim("new", 0));
    assert_eq!(noted.sessions.len(), 1);
    assert!(noted.claim("0", 0));
}

async fn left(admin: &mut PgConnection, sql: &str) -> Value {
    let rows = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.to_owned()))
        .fetch_one(admin)
        .await;
    rows.map_or_else(
        |_| json!("no table"),
        |text| serde_json::from_str(&text).unwrap(),
    )
}

/// One database for both tests, and it is emptied: one at a time.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Postgres works longer than a write may take. A lock does not get here: Postgres itself ends the wait for one after 10 seconds.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_write_that_takes_too_long_is_given_up() {
    let _turn = TURN.lock().await;
    let url = std::env::var("SHARED_LIB_52_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded = include_str!("../tests/fixtures/shared-lib-52-steps.json");
    let head: Value = serde_json::from_str(recorded.lines().next().unwrap()).unwrap();
    for sql in head["setup"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let functions = include_str!("../../../../scripts/rust-login-sign-in.sql");
    sqlx::raw_sql(functions).execute(&mut admin).await.unwrap();
    let slow = "CREATE FUNCTION slow_record() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(17); RETURN NEW; END $$;
        CREATE TRIGGER slow BEFORE INSERT ON public.sign_in_record FOR EACH ROW EXECUTE FUNCTION slow_record()";
    sqlx::raw_sql(slow).execute(&mut admin).await.unwrap();

    let record = SignInRecord::new(db.clone(), &Config::default());
    let session = Uuid::from_u128(3).to_string();
    let claims = json!({ "session_id": session, "sub": Uuid::from_u128(1).to_string(), "iat": 7 });
    let reference = session_of(&claims, DbTime::now()).unwrap();
    let ip = address_of("203.0.113.1");
    let start = std::time::Instant::now();
    record.note_session(&claims, ip);
    assert!(record.noted().sessions.contains(&session));
    let error = write(&db, SIGN_IN, &reference, ip).await.unwrap_err();
    assert!(matches!(error, WriteError::TooSlow), "{error}");
    assert!(start.elapsed() < WRITE_LIMIT + Duration::from_secs(2));
    // The failure pauses the record, and the session may be written again after it.
    for _ in 0..50 {
        if record.noted().paused_until > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    {
        let noted = record.noted();
        assert!(noted.paused_until > DbTime::now().millis() + PAUSE_MS / 2);
        assert!(!noted.sessions.contains(&session));
    }
    let quick = "DROP FUNCTION slow_record() CASCADE";
    sqlx::raw_sql(quick).execute(&mut admin).await.unwrap();
    record.noted().paused_until = 0;
    record.note_session(&claims, ip);
    assert!(db.shutdown(Duration::from_secs(20)).await);
    let rows = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM public.sign_in_record");
    assert_eq!(rows.fetch_one(&mut admin).await.unwrap(), 1);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_steps_leave_the_same_rows() {
    let _turn = TURN.lock().await;
    let url = std::env::var("SHARED_LIB_52_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut recorded = include_str!("../tests/fixtures/shared-lib-52-steps.json").lines();
    let head: Value = serde_json::from_str(recorded.next().unwrap()).unwrap();
    for sql in head["setup"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let functions = include_str!("../../../../scripts/rust-login-sign-in.sql");
    sqlx::raw_sql(functions).execute(&mut admin).await.unwrap();
    let state = head["state"].as_str().unwrap();
    let fresh = || SignInRecord::new(db.clone(), &Config::default());
    let mut record = fresh();
    let mut compared = 0;
    for line in recorded {
        let case: Value = serde_json::from_str(line).unwrap();
        let step = &case["step"];
        let ip = step[2].as_str().and_then(address_of);
        let mut answer = Value::Null;
        let paused = record.noted().paused_until;
        match step[0].as_str().unwrap() {
            "sql" => {
                let sql = AssertSqlSafe(step[1].as_str().unwrap().to_owned());
                sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
            }
            "fresh" => record = fresh(),
            "in" => record.note_session(&step[1], ip),
            "out" => record.note_sign_out(&step[1], ip),
            "sweep" => {
                let swept = sweep_sign_in_records(db.one_write()).await;
                answer = swept.map_or_else(|_| json!("error"), |n| json!(n));
            }
            "export" => {
                let profile = step[1].as_str().unwrap().parse().unwrap();
                answer = match sign_in_export_of(&db, profile).await {
                    Err(_) => json!("error"),
                    Ok(mut export) => {
                        let ended = export.sessions.iter().any(|s| s.ended_seen_at.is_some());
                        for session in &mut export.sessions {
                            let at = &mut session.ended_seen_at;
                            *at = at.and(Some(OffsetDateTime::UNIX_EPOCH));
                        }
                        let text = serde_json::to_string(&export).unwrap();
                        assert_eq!(text.contains("1970-01-01T00:00:00.000Z"), ended);
                        json!(text.replace("1970-01-01T00:00:00.000Z", "now"))
                    }
                };
            }
            other => panic!("{other}"),
        }
        assert_eq!(answer, case["answer"], "{line}");
        // A note is written after the call: long enough for one that must not come, longer for one that must.
        if matches!(step[0].as_str(), Some("in" | "out")) {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        let mut got = left(&mut admin, state).await;
        // A failure is logged and starts a pause.
        let logged = case["logged"] != 0;
        let failed = |record: &SignInRecord| record.noted().paused_until > paused;
        for _ in 0..50 {
            if got == case["left"] && failed(&record) == logged {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            got = left(&mut admin, state).await;
        }
        assert_eq!(got, case["left"], "{line}");
        assert_eq!(failed(&record), logged, "{line}");
        compared += 1;
    }
    assert_eq!(compared, 50);

    // The emergency stop, and several requests at once.
    let off = Config::new([("SIGN_IN_RECORD".to_owned(), "0".to_owned())]);
    let off = SignInRecord::new(db.clone(), &off);
    let claims = |n: u8| json!({ "session_id": Uuid::from_u128(n.into()).to_string(), "sub": Uuid::from_u128(1).to_string(), "iat": 7 });
    let ip = address_of("203.0.113.1");
    off.note_session(&claims(1), ip);
    off.note_sign_out(&claims(1), ip);
    assert!(off.noted().sessions.is_empty());
    let record = fresh();
    for _ in 0..5 {
        record.note_session(&claims(2), ip);
    }
    assert!(db.shutdown(Duration::from_secs(5)).await);
    let rows = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM sign_in_record WHERE profile_id = '00000000-0000-0000-0000-000000000001'",
    );
    assert_eq!(rows.fetch_one(&mut admin).await.unwrap(), 1);
}
