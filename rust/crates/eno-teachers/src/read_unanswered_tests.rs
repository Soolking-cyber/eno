#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_core::cx::Config;
use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, MutexGuard};

use super::*;

/// 2026-10-12T08:00:00Z. The recordings write a time as milliseconds before it.
pub(crate) const NOW: i64 = 1_791_792_000_000;
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";

pub(crate) fn claim_time() -> DbTime {
    DbTime::from_millis(NOW + 7 * 60_000 + 1123).unwrap()
}

fn at(ago: &Value) -> Option<DbTime> {
    ago.as_i64()
        .map(|ago| DbTime::from_millis(NOW - ago).unwrap())
}

fn ago(at: Option<DbTime>) -> Value {
    json!(at.map(|at| NOW - at.millis()))
}

fn person(n: &Value) -> Uuid {
    let n = n.as_u64().unwrap();
    format!("00000000-0000-4000-8000-{n:012}").parse().unwrap()
}

fn number(person: Uuid) -> u32 {
    let text = person.to_string();
    text[text.len() - 2..].parse().unwrap()
}

pub(crate) fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn row(v: &Value) -> Option<ThreadLedger> {
    Some(ThreadLedger {
        emailed_at: at(&v[0])?,
        kind: v[1].as_str().unwrap().to_owned(),
    })
}

fn shown_row(row: Option<&ThreadLedger>) -> Value {
    json!(row.map(|row| json!([ago(Some(row.emailed_at)), row.kind])))
}

fn thread(id: String, teacher: &Value, message: &Value, last: &Value) -> ReadThread {
    ReadThread {
        conversation_id: id,
        person: person(teacher),
        message_at: at(message).unwrap(),
        row: row(last),
    }
}

fn shown_due(due: &[DueRead]) -> Value {
    let thread = |d: &DueRead| {
        let prev = shown_row(d.prev.as_ref());
        json!([d.conversation_id, ago(Some(d.message_at)), prev])
    };
    due.iter().map(thread).collect()
}

fn shown_plan(plan: &[PlannedReadEmail]) -> Value {
    let email = |e: &PlannedReadEmail| {
        let prev = ago(e.prev_last_email_at);
        json!([number(e.person), shown_due(&e.due), e.had_state, prev])
    };
    plan.iter().map(email).collect()
}

fn answer(what: &str, v: &Value) -> Value {
    match what {
        "kind" => json!(read_kind(
            DbTime::from_millis(v[0].as_i64().unwrap()).unwrap()
        )),
        "due" => json!(is_due(
            &thread("c0".to_owned(), &json!(1), &v[0], &v[1]),
            NOW
        )),
        "plan" => {
            let threads: Vec<_> = list(&v[0])
                .iter()
                .map(|t| thread(format!("c{}", t[0]), &t[1], &t[2], &t[3]))
                .collect();
            let states = list(&v[1]).iter().map(|s| {
                let state = EmailState {
                    last_email_at: at(&s[1]),
                    opted_out_at: at(&s[2]),
                };
                (person(&s[0]), state)
            });
            let times = list(&v[2]).iter().map(|s| {
                let times = list(&s[1]).iter().map(|ago| NOW - ago.as_i64().unwrap());
                (person(&s[0]), times.collect())
            });
            let now = NOW + v[3].as_i64().unwrap();
            let (states, times) = (states.collect(), times.collect());
            shown_plan(&plan_read_emails(&threads, &states, &times, now))
        }
        other => unreachable!("{other}"),
    }
}

/// Recorded by `oracle/pure.ts`, one case a line: the function, its arguments, the answer. `ENO_REPLY_REMINDERS_RULES` names the long one.
#[test]
fn as_the_typescript() {
    let more =
        std::env::var("ENO_REPLY_REMINDERS_RULES").map(|p| std::fs::read_to_string(p).unwrap());
    let lines = more.as_deref().unwrap_or(include_str!(
        "../tests/fixtures/area-cron-reply-reminders-1-rules.jsonl"
    ));
    let mut n = 0;
    for line in lines.lines() {
        let (what, args, want): (String, Value, Value) = serde_json::from_str(line).unwrap();
        assert_eq!(answer(&what, &args), want, "{line}");
        n += 1;
    }
    assert!(n > 500, "{n}");
}

pub(crate) struct Tables {
    /// They are emptied, so one test at a time.
    pub(crate) _turn: MutexGuard<'static, ()>,
    pub(crate) cx: Cx,
    pub(crate) admin: PgConnection,
    /// Of `oracle/db.ts`, one database a line. `ENO_REPLY_REMINDERS_WORLDS` names the long recording.
    pub(crate) worlds: Vec<Value>,
}

/// `ENO_REPLY_REMINDERS_DB` is the owner's address of a throwaway database (`fleetdb`). `ENO_REPLY_REMINDERS_LOGIN` is the login the code
/// itself runs with, made from `oracle/grants.toml`.
pub(crate) async fn tables() -> Tables {
    static TURN: Mutex<()> = Mutex::const_new(());
    let turn = TURN.lock().await;
    let url = std::env::var("ENO_REPLY_REMINDERS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let login = std::env::var("ENO_REPLY_REMINDERS_LOGIN");
    let login = login.map_or_else(
        |_| url.clone(),
        |name| url.replace("//postgres@", &format!("//{name}@")),
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let more =
        std::env::var("ENO_REPLY_REMINDERS_WORLDS").map(|p| std::fs::read_to_string(p).unwrap());
    let mut worlds: Vec<Value> = more
        .as_deref()
        .unwrap_or(include_str!(
            "../tests/fixtures/area-cron-reply-reminders-1-db.jsonl"
        ))
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    run(&mut admin, &worlds.remove(0)).await;
    Tables {
        _turn: turn,
        cx: cx(
            &login,
            &[("CRON_SECRET", "word"), ("RESEND_API_KEY", "none")],
        ),
        admin,
        worlds,
    }
}

/// With blocking switched on. Nobody in the recording is staff.
pub(crate) fn cx(database: &str, settings: &[(&str, &str)]) -> Cx {
    let gate = ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety");
    let settings = settings.iter().copied().chain([gate]);
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: eno_bridge::Bridge::new(NOWHERE, &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

pub(crate) async fn run(admin: &mut PgConnection, sql: &Value) {
    for statement in list(sql) {
        let statement = statement.as_str().unwrap().to_owned();
        admin.execute(AssertSqlSafe(statement)).await.unwrap();
    }
}

type StateRow = (Uuid, Option<DbTime>, Option<DbTime>, DbTime);
type LedgerRow = (String, Uuid, DbTime, String);

async fn stored(admin: &mut PgConnection) -> (Vec<StateRow>, Vec<LedgerRow>) {
    let states = sqlx::query_as(
        r#"SELECT "profileId", "lastEmailAt", "optedOutAt", "updatedAt" FROM public."TeacherMessageEmailState" ORDER BY "profileId""#,
    );
    let rows = sqlx::query_as(
        r#"SELECT "conversationId", "profileId", "emailedAt", kind FROM public."TeacherMessageEmailThread" ORDER BY "conversationId""#,
    );
    let states = states.fetch_all(&mut *admin).await.unwrap();
    (states, rows.fetch_all(admin).await.unwrap())
}

/// What the two tables hold.
pub(crate) async fn left(admin: &mut PgConnection) -> Value {
    let (states, rows) = stored(admin).await;
    let states: Value = states
        .iter()
        .map(|(p, last, out, changed)| {
            json!([number(*p), ago(*last), ago(*out), ago(Some(*changed))])
        })
        .collect();
    let rows: Value = rows
        .iter()
        .map(|(id, p, sent, kind)| json!([id, number(*p), ago(Some(*sent)), kind]))
        .collect();
    json!({ "states": states, "rows": rows })
}

/// `oracle/db.ts` did the same with the TypeScript functions on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_on_equal_rows() {
    let Tables {
        _turn,
        cx: ctx,
        mut admin,
        worlds,
    } = tables().await;
    let at = claim_time();
    let (mut claimed, mut lost) = (0, 0);
    for (n, world) in worlds.iter().enumerate() {
        run(&mut admin, &world["data"]).await;
        let threads = load_read_threads(&ctx, NOW).await.unwrap();
        let shown: Value = threads
            .iter()
            .map(|t| {
                let row = shown_row(t.row.as_ref());
                json!([
                    t.conversation_id,
                    number(t.person),
                    ago(Some(t.message_at)),
                    row
                ])
            })
            .collect();
        assert_eq!(shown, world["read"], "{n}");

        let people: Vec<Uuid> = (1..=9).map(|n| person(&json!(n))).collect();
        let times = crate::message_emails::load_emails_last_24h(&ctx.db, &people, NOW)
            .await
            .unwrap();
        let (states, _) = stored(&mut admin).await;
        let states = states
            .into_iter()
            .map(|(p, last_email_at, opted_out_at, _)| {
                let state = EmailState {
                    last_email_at,
                    opted_out_at,
                };
                (p, state)
            });
        let plan = plan_read_emails(&threads, &states.collect(), &times, NOW);
        assert_eq!(shown_plan(&plan), world["plan"], "{n}");

        run(&mut admin, &world["change"]).await;
        let mut claims = Vec::new();
        for email in &plan {
            claims.push(claim_read_email(&ctx, email, at).await.unwrap());
        }
        let shown: Value = claims
            .iter()
            .map(|c| json!(c.as_deref().map(shown_due)))
            .collect();
        assert_eq!(shown, world["claims"], "{n}");
        assert_eq!(left(&mut admin).await, world["claimed"], "{n}");
        claimed += claims.iter().flatten().count();
        lost += claims.iter().filter(|c| c.is_none()).count();

        // A table is away: an error, and nothing of the claim stays.
        run(&mut admin, &world["data"]).await;
        run(&mut admin, &world["away"]).await;
        let mut broken = Vec::new();
        for email in &plan {
            broken.push(match claim_read_email(&ctx, email, at).await {
                Ok(None) => json!(null),
                Ok(Some(_)) => json!("claimed"),
                Err(_) => json!("error"),
            });
        }
        run(&mut admin, &world["back"]).await;
        assert_eq!(json!(broken), world["broken"], "{n}");
        assert_eq!(left(&mut admin).await, world["brokenLeft"], "{n}");

        // Two claims of one email at the same moment: one wins what a claim alone got, the other gets nothing.
        run(&mut admin, &world["data"]).await;
        run(&mut admin, &world["change"]).await;
        let mut won = Vec::new();
        for email in &plan {
            let (one, two) = tokio::join!(
                claim_read_email(&ctx, email, at),
                claim_read_email(&ctx, email, at)
            );
            won.push([one.unwrap(), two.unwrap()].iter().flatten().count());
        }
        let alone: Vec<usize> = claims.iter().map(|c| c.iter().count()).collect();
        assert_eq!(won, alone, "{n}");
        assert_eq!(left(&mut admin).await, world["claimed"], "{n}");
    }
    assert!(claimed > 1 && lost > 1, "{claimed} {lost}");
}

/// `oracle/many.ts`: more threads than one run reads. What is unread does not count; an answered thread does, and is left out after.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn more_threads_than_a_run_reads() {
    let mut tables = tables().await;
    let recorded = include_str!("../tests/fixtures/area-cron-reply-reminders-1-many.json");
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    run(&mut tables.admin, &recorded["data"]).await;
    let threads = load_read_threads(&tables.cx, NOW).await.unwrap();
    let ids: Vec<&str> = threads.iter().map(|t| t.conversation_id.as_str()).collect();
    let ends = json!([ids.len(), ids.first(), ids.last()]);
    assert_eq!(
        ends,
        json!([recorded["count"], recorded["first"], recorded["last"]])
    );
    let hash = Sha256::digest(ids.join(","));
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(hash, recorded["sha256"]);
}

/// In the quiet hours nothing is asked: a database that is away does not matter. By day it does.
#[tokio::test]
async fn no_claim_in_the_quiet_hours() {
    let away = cx("postgresql://postgres@127.0.0.1:9/none", &[]);
    let email = PlannedReadEmail {
        person: person(&json!(1)),
        due: Vec::new(),
        had_state: false,
        prev_last_email_at: None,
    };
    let night = DbTime::from_millis(NOW + 7 * HOUR - 5 * 60_000).unwrap();
    assert_eq!(claim_read_email(&away, &email, night).await.unwrap(), None);
    let day = DbTime::from_millis(NOW).unwrap();
    assert!(claim_read_email(&away, &email, day).await.is_err());
}
