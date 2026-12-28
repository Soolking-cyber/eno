#![allow(clippy::unwrap_used)]

use eno_db::DbConfig;
use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use serde_json::{Value, json};

use super::*;

/// 2026-10-12T08:00:00Z. The recordings write a time as milliseconds before it.
const NOW: i64 = 1_791_792_000_000;

fn at(ago: &Value) -> Option<DbTime> {
    ago.as_i64()
        .map(|ago| DbTime::from_millis(NOW - ago).unwrap())
}

fn ago(at: Option<DbTime>) -> Value {
    json!(at.map(|at| NOW - at.millis()))
}

fn person(n: &Value) -> Uuid {
    let n: u64 = n.to_string().trim_matches('"').parse().unwrap();
    format!("00000000-0000-4000-8000-{n:012}").parse().unwrap()
}

fn number(person: Uuid) -> u32 {
    let text = person.to_string();
    text[text.len() - 2..].parse().unwrap()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap().to_owned()
}

fn window(v: &Value) -> Vec<SchoolRow> {
    let row = |m: &Value| SchoolRow {
        created_at: at(&m[0]).unwrap(),
        deleted_at: at(&m[1]),
    };
    list(v).iter().map(row).collect()
}

fn ledger(v: &Value) -> Option<ThreadLedger> {
    Some(ThreadLedger {
        emailed_at: at(&v[0])?,
        kind: text(&v[1]),
    })
}

fn state(v: &Value) -> Option<EmailState> {
    v.is_array().then(|| EmailState {
        last_email_at: at(&v[0]),
        opted_out_at: at(&v[1]),
    })
}

fn moments(v: &Value) -> HashSet<i64> {
    list(v)
        .iter()
        .map(|ago| NOW - ago.as_i64().unwrap())
        .collect()
}

fn stage(stage: Option<Stage>) -> u8 {
    stage.map_or(0, |stage| stage as u8)
}

fn audience(v: &Value) -> Audience {
    match v.as_str().unwrap() {
        "teacher" => Audience::Teacher,
        "seller" => Audience::Seller,
        other => unreachable!("{other}"),
    }
}

fn due(threads: &[PlannedThread]) -> Value {
    let row = |r: &ThreadLedger| json!([ago(Some(r.emailed_at)), r.kind]);
    let thread = |t: &PlannedThread| {
        json!([
            t.conversation_id,
            t.stage as u8,
            t.prev.as_ref().map(row),
            ago(Some(t.anchor))
        ])
    };
    threads.iter().map(thread).collect()
}

fn planned(plan: &[PlannedEmail]) -> Value {
    let email = |e: &PlannedEmail| {
        let audience = match e.audience {
            Audience::Teacher => "teacher",
            Audience::Seller => "seller",
        };
        json!([
            audience,
            number(e.person),
            due(&e.due),
            e.thread_ids,
            e.had_state,
            ago(e.prev_last_email_at)
        ])
    };
    plan.iter().map(email).collect()
}

fn answer(what: &str, v: &Value) -> Value {
    match what {
        "quiet" => json!(quiet_soon(v[0].as_i64().unwrap())),
        "kind" => {
            let (stage_of, anchor) = parse_kind(v[0].as_str().unwrap());
            json!([stage(stage_of), anchor.map(DbTime::millis)])
        }
        "kindFor" => {
            let stages = [Stage::First, Stage::Second, Stage::Third];
            let stage = stages[usize::try_from(v[0].as_u64().unwrap()).unwrap() - 1];
            json!(kind_for(
                stage,
                DbTime::from_millis(v[1].as_i64().unwrap()).unwrap()
            ))
        }
        "episode" => {
            let last = match v[2].as_u64() {
                Some(3) => Stage::Third,
                _ => Stage::Second,
            };
            let episode = episode_of(&window(&v[0]), ledger(&v[1]).as_ref(), NOW, last);
            json!(episode.map(|e| json!([ago(Some(e.anchor)), stage(e.stage)])))
        }
        "may" => {
            let times = v[1].is_array().then(|| moments(&v[1]));
            json!(may_email(state(&v[0]).as_ref(), times.as_ref(), NOW))
        }
        "plan" => {
            let threads: Vec<_> = list(&v[0])
                .iter()
                .map(|t| UnreadThread {
                    conversation_id: text(&t[0]),
                    person: person(&t[1]),
                    unread: 1,
                    window: window(&t[2]),
                })
                .collect();
            let rows = list(&v[1]).iter();
            let rows = rows
                .map(|r| (text(&r[0]), ledger(&r[1]).unwrap()))
                .collect();
            let states = list(&v[2]).iter().map(|s| {
                let state = state(&json!([s[1], s[2]])).unwrap();
                (person(&s[0]), state)
            });
            let times = list(&v[3]).iter().map(|s| (person(&s[0]), moments(&s[1])));
            let now = NOW + v[4].as_i64().unwrap();
            let states = states.collect();
            planned(&plan_message_emails(
                &threads,
                &rows,
                &states,
                &times.collect(),
                now,
                audience(&v[5]),
            ))
        }
        "result" => {
            let count = |name: &str| u32::try_from(v[0][name].as_u64().unwrap()).unwrap();
            let size = |name: &str| usize::try_from(v[0][name].as_u64().unwrap_or(0)).unwrap();
            let run = RunTotals {
                teachers: size("teachers"),
                sent: count("sent"),
                failed: count("failed"),
                invalid: count("invalid"),
                unknown: count("unknown"),
                skipped: count("skipped"),
                stopped: v[0]["stopped"].as_str().map(str::to_owned),
                left: size("left"),
            };
            json!(serde_json::to_string(&message_email_result(&run)).unwrap())
        }
        "gap" => json!(crate::notify::is_quiet_gap(
            at(&v[0]),
            DbTime::from_millis(NOW).unwrap()
        )),
        other => unreachable!("{other}"),
    }
}

/// Recorded by `oracle/pure.ts`, one case a line: the function, its arguments, the answer.
#[test]
fn as_the_typescript() {
    let more = std::env::var("ENO_TEACHERS_5_EMAILS").map(|p| std::fs::read_to_string(p).unwrap());
    let lines = more.as_deref().unwrap_or(include_str!(
        "../tests/fixtures/shared-lib_teachers-5-emails.jsonl"
    ));
    let mut n = 0;
    for line in lines.lines() {
        let (what, args, want): (String, Value, Value) = serde_json::from_str(line).unwrap();
        assert_eq!(answer(&what, &args), want, "{line}");
        n += 1;
    }
    assert!(n > 500, "{n}");
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    for statement in list(sql) {
        admin.execute(AssertSqlSafe(text(statement))).await.unwrap();
    }
}

fn threads(threads: &[UnreadThread]) -> Value {
    let row = |m: &SchoolRow| match m.deleted_at {
        None => json!([ago(Some(m.created_at))]),
        deleted => json!([ago(Some(m.created_at)), ago(deleted)]),
    };
    let thread = |t: &UnreadThread| {
        let window: Value = t.window.iter().map(row).collect();
        json!([t.conversation_id, number(t.person), t.unread, window])
    };
    threads.iter().map(thread).collect()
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

async fn left(admin: &mut PgConnection) -> Value {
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

/// `oracle/emails-db.ts` did the same with the TypeScript functions on the same rows. `ENO_TEACHERS_5_DB` is the owner's address of the
/// database; the functions run with the rights of `oracle/grants.toml` and no more. `ENO_TEACHERS_5_WORLDS` names the long recording.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_on_equal_rows() {
    let url = std::env::var("ENO_TEACHERS_5_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let login = url.replace("//postgres@", "//eno_rust_teachers_5@");
    assert_ne!(login, url);
    let db = Db::open(&DbConfig::new(&login).unwrap()).unwrap();
    // Nobody in the recording is staff.
    let settings = [("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety")];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let ctx = Cx {
        db: db.clone(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: std::sync::Arc::new(eno_core::cx::Config::new(settings)),
    };
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let more = std::env::var("ENO_TEACHERS_5_WORLDS").map(|p| std::fs::read_to_string(p).unwrap());
    let mut lines = more
        .as_deref()
        .unwrap_or(include_str!(
            "../tests/fixtures/shared-lib_teachers-5-emails-db.jsonl"
        ))
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    run(&mut admin, &lines.next().unwrap()).await;
    let at = DbTime::from_millis(NOW + 7 * MINUTE + 1123).unwrap();
    let (mut claimed, mut lost) = (0, 0);
    for (n, world) in lines.enumerate() {
        run(&mut admin, &world["data"]).await;
        let skip: Vec<String> = serde_json::from_value(world["skip"].clone()).unwrap();
        let teachers = load_unread_threads(&ctx, Audience::Teacher, &[])
            .await
            .unwrap();
        let sellers = load_unread_threads(&ctx, Audience::Seller, &[])
            .await
            .unwrap();
        let skipped = load_unread_threads(&ctx, Audience::Seller, &skip)
            .await
            .unwrap();
        assert_eq!(threads(&teachers), world["read"]["teacher"], "{n}");
        assert_eq!(threads(&sellers), world["read"]["seller"], "{n}");
        assert_eq!(threads(&skipped), world["read"]["skipped"], "{n}");

        let people: Vec<Uuid> = (1..=9).map(|n| person(&json!(n))).collect();
        let times = load_emails_last_24h(&db, &people, NOW).await.unwrap();
        assert!(
            load_emails_last_24h(&db, &[], NOW)
                .await
                .unwrap()
                .is_empty()
        );
        let mut sent: Vec<(u32, Vec<i64>)> = times
            .iter()
            .map(|(p, times)| (number(*p), times.iter().map(|t| NOW - t).collect()))
            .collect();
        sent.iter_mut().for_each(|(_, times)| times.sort_unstable());
        sent.sort_unstable();
        assert_eq!(json!(sent), world["sent"], "{n}");

        let (states, rows) = stored(&mut admin).await;
        let states = states
            .into_iter()
            .map(|(p, last_email_at, opted_out_at, _)| {
                (
                    p,
                    EmailState {
                        last_email_at,
                        opted_out_at,
                    },
                )
            });
        let states = states.collect();
        let rows = rows.into_iter();
        let rows = rows.map(|(id, _, emailed_at, kind)| (id, ThreadLedger { emailed_at, kind }));
        let rows = rows.collect();
        let mut plan =
            plan_message_emails(&teachers, &rows, &states, &times, NOW, Audience::Teacher);
        plan.extend(plan_message_emails(
            &sellers,
            &rows,
            &states,
            &times,
            NOW,
            Audience::Seller,
        ));
        assert_eq!(planned(&plan), world["plan"], "{n}");

        run(&mut admin, &world["change"]).await;
        let mut claims = Vec::new();
        for email in &plan {
            claims.push(claim_message_email(&ctx, email, at).await.unwrap());
        }
        let shown: Value = claims
            .iter()
            .map(|c| {
                json!(
                    c.as_ref()
                        .map(|c| json!([c.counts, c.unread_threads, due(&c.applied)]))
                )
            })
            .collect();
        assert_eq!(shown, world["claims"], "{n}");
        assert_eq!(left(&mut admin).await, world["claimed"], "{n}");
        claimed += claims.iter().flatten().count();
        lost += claims.iter().filter(|c| c.is_none()).count();

        run(&mut admin, &world["later"]).await;
        for (i, (email, claim)) in plan.iter().zip(&claims).enumerate() {
            let Some(claim) = claim.as_ref().filter(|_| i % 3 != 1) else {
                continue;
            };
            let applied = claim.applied.iter();
            let applied: Vec<_> = applied
                .map(|t| (t.conversation_id.clone(), t.prev.clone()))
                .collect();
            release_message_email(&db, email.person, email.prev_last_email_at, at, &applied)
                .await
                .unwrap();
        }
        assert_eq!(left(&mut admin).await, world["released"], "{n}");

        run(&mut admin, &world["data"]).await;
        run(&mut admin, &world["away"]).await;
        let mut broken = Vec::new();
        for email in &plan {
            broken.push(match claim_message_email(&ctx, email, at).await {
                Ok(None) => json!(null),
                Ok(Some(_)) => json!("claimed"),
                Err(_) => json!("error"),
            });
        }
        run(&mut admin, &world["back"]).await;
        assert_eq!(json!(broken), world["broken"], "{n}");
        assert_eq!(left(&mut admin).await, world["brokenLeft"], "{n}");

        // Two claims of one email at the same moment (`oracle/race.ts`: the TypeScript does the same): one wins what a claim alone got, the
        // other gets nothing.
        run(&mut admin, &world["data"]).await;
        run(&mut admin, &world["change"]).await;
        let mut won = Vec::new();
        for email in &plan {
            let (one, two) = tokio::join!(
                claim_message_email(&ctx, email, at),
                claim_message_email(&ctx, email, at)
            );
            won.push([one.unwrap(), two.unwrap()].iter().flatten().count());
        }
        let alone: Vec<usize> = claims.iter().map(|c| c.iter().count()).collect();
        assert_eq!(won, alone, "{n}");
        assert_eq!(left(&mut admin).await, world["claimed"], "{n}");

        // In the quiet hours nothing is asked: a database that is away does not matter.
        if let Some(email) = plan.first() {
            let away = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
            let night = DbTime::from_millis(NOW + 7 * HOUR - 5 * MINUTE).unwrap();
            let away = Cx {
                db: Db::open(&away).unwrap(),
                ..ctx.clone()
            };
            let none = claim_message_email(&away, email, night).await;
            assert_eq!(none.unwrap(), None);
        }
    }
    assert!(claimed > 10 && lost > 2, "{claimed} {lost}");
}
