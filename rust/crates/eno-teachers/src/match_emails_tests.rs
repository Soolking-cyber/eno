//! Expected values are TypeScript's (`oracle/pure.ts`, `oracle/db.ts`). `IMPORT_FULL=<file>` runs a full recording.
#![allow(clippy::unwrap_used)]

use eno_db::DbConfig;
use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use js_compat::json::{parse, stringify};
use serde_json::json;

use super::*;

const RECORDED: [&str; 3] = [
    include_str!("../tests/fixtures/shared-lib_teachers-3-rest-1.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-rest-2.jsonl"),
    include_str!("../tests/fixtures/shared-lib_teachers-3-rest-3.jsonl"),
];

/// As JSON text, so that the order of the keys counts.
#[track_caller]
fn same<T: Serialize + ?Sized>(got: &T, want: &Value, line: &str) {
    assert_eq!(stringify(got).unwrap(), stringify(want).unwrap(), "{line}");
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn time(v: &Value) -> Option<DbTime> {
    v.as_i64().and_then(DbTime::from_millis)
}

fn row() -> PendingMatchRow {
    PendingMatchRow {
        id: "m".to_owned(),
        score: 1,
        reasons: json!([]),
        created_at: DbTime::from_millis(0).unwrap(),
        teacher_profile_id: Some("t".to_owned()),
        match_email_opt_in_at: None,
        listing_id: "cl1".to_owned(),
        title: " A “job” ".to_owned(),
        city: None,
        affiliate_url: None,
        attributes: None,
    }
}

/// Its row is `[id, score, createdAt, teacher, consent, title, attributes]`.
fn plan(case: &Value) -> Value {
    let rows = case["in"][0].as_array().unwrap().iter();
    let rows = rows.map(|r| PendingMatchRow {
        id: text(&r[0]).unwrap(),
        score: i32::try_from(r[1].as_i64().unwrap()).unwrap(),
        created_at: time(&r[2]).unwrap(),
        teacher_profile_id: text(&r[3]),
        match_email_opt_in_at: time(&r[4]),
        title: text(&r[5]).unwrap(),
        attributes: text(&r[6]),
        ..row()
    });
    let cooling: HashSet<String> = serde_json::from_value(case["in"][1].clone()).unwrap();
    plan_json(&plan_match_emails(rows.collect(), &cooling))
}

fn plan_json(plan: &MatchEmailPlan) -> Value {
    let teachers = plan.teachers.iter().map(|t| {
        let ids: Vec<&str> = t.matches.iter().map(|m| m.id.as_str()).collect();
        json!([t.teacher_profile_id, ids])
    });
    json!({ "teachers": teachers.collect::<Vec<_>>(), "counts": plan.counts })
}

fn job_json(job: &Result<TeacherMatchJob, NullAttributes>) -> Value {
    match job {
        Ok(j) => json!({
            "title": j.title, "city": j.city, "pay": j.pay, "url": j.url,
            "applyAtSource": j.apply_at_source, "reasons": j.reasons,
        }),
        Err(NullAttributes) => json!("TypeError"),
    }
}

fn run(recording: &str) -> usize {
    let mut count = 0;
    for line in recording.lines() {
        let case = parse(line).unwrap();
        let (given, want) = (&case["in"], &case["out"]);
        match case["f"].as_str().unwrap() {
            "visa" => same(&is_visa_worded(given.as_str().unwrap()), want, line),
            "plan" => same(&plan(&case), want, line),
            "job" => {
                let row = PendingMatchRow {
                    reasons: given[0].clone(),
                    attributes: text(&given[1]),
                    affiliate_url: text(&given[2]),
                    city: text(&given[3]),
                    ..row()
                };
                same(
                    &job_json(&match_email_job(&row, "https://eno.vn")),
                    want,
                    line,
                );
            }
            "result" => {
                let n = |key: &str| usize::try_from(given[key].as_u64().unwrap()).unwrap();
                let got = match_email_result(RunCounts {
                    teachers: n("teachers"),
                    sent: n("sent"),
                    failed: n("failed"),
                    unknown: n("unknown"),
                    skipped: n("skipped"),
                    stopped: text(&given["stopped"]),
                    left: n("left"),
                });
                same(&got, want, line);
                assert!(stringify(&got).unwrap().len() < 200, "{line}");
            }
            "constants" => {
                let rules = json!([
                    MATCH_EMAIL_RULES_VERSION,
                    MAX_TEACHERS,
                    JOBS_PER_EMAIL,
                    COOLDOWN_MS,
                    FRESH_MS,
                    MAX_ROWS
                ]);
                same(&rules, &want["rules"], line);
            }
            _ => continue,
        }
        count += 1;
    }
    count
}

#[test]
fn as_the_typescript() {
    assert_eq!(RECORDED.map(run).iter().sum::<usize>(), 211);
}

#[test]
#[ignore = "needs IMPORT_FULL, the unpacked full recording"]
fn a_full_recording() {
    let file = std::env::var("IMPORT_FULL").unwrap();
    assert!(run(&std::fs::read_to_string(file).unwrap()) > 5_000);
}

async fn send(admin: &mut PgConnection, sql: &Value) {
    for statement in sql.as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        admin.execute(AssertSqlSafe(statement)).await.unwrap();
    }
}

fn row_json(m: &PendingMatchRow) -> Value {
    json!([
        m.id,
        m.score,
        m.reasons,
        m.created_at,
        m.teacher_profile_id,
        m.match_email_opt_in_at,
        m.listing_id,
        m.title,
        m.city,
        m.affiliate_url,
        m.attributes
    ])
}

/// `oracle/db.ts` ran the same reads, and the claim of the cron route, with the TypeScript functions on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_reads_and_the_claim_on_equal_rows() {
    let url = std::env::var("ENO_TEACHERS_3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    // The functions run with the rights of `oracle/grants.toml` and no more; `role.mjs --apply` made the login.
    let login = url.replace("//postgres@", "//eno_rust_teachers_3@");
    assert_ne!(login, url);
    let db = Db::open(&DbConfig::new(&login).unwrap()).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-3-db.json"
    ))
    .unwrap();
    let now = time(&recorded["now"]).unwrap();

    send(&mut admin, &recorded["seed"]).await;
    let cooling = load_cooling(&db, now).await.unwrap();
    let mut sorted: Vec<&String> = cooling.iter().collect();
    sorted.sort();
    assert_eq!(json!(sorted), recorded["cooling"]);
    for (cooling, key) in [(&HashSet::new(), "all"), (&cooling, "rows")] {
        let rows = load_pending_match_rows(&db, now, cooling).await.unwrap();
        let got: Vec<Value> = rows.iter().map(row_json).collect();
        assert_eq!(json!(got), recorded[key], "{key}");
    }
    let rows = load_pending_match_rows(&db, now, &cooling).await.unwrap();
    let plan = plan_match_emails(rows, &cooling);
    assert_eq!(plan_json(&plan), recorded["plan"]);

    // The claim of the route, with the consent the plan saw and with another one.
    let every: Vec<String> = serde_json::from_value(recorded["ids"].clone()).unwrap();
    for (n, grant) in recorded["grants"].as_array().unwrap().iter().enumerate() {
        let mut q = QueryBuilder::new(r#"UPDATE public."TeacherJobMatch" m SET "emailedAt" = "#);
        q.push_bind(now)
            .push(" WHERE m.id = ANY(")
            .push_bind(every.clone())
            .push(") AND ");
        push_mailable_where(&mut q, now, time(grant));
        q.push(" RETURNING m.id");
        let mut claimed: Vec<String> = db
            .transaction(move |tx| {
                Box::pin(async move {
                    Ok::<_, DbError>(q.build_query_scalar().fetch_all(&mut **tx).await?)
                })
            })
            .await
            .unwrap();
        claimed.sort();
        assert_eq!(json!(claimed), recorded["claimed"][n], "grant {n}");
    }

    // The re-read of the recipients.
    let mut q = QueryBuilder::new(r#"SELECT t.id FROM public."TeacherProfile" t WHERE "#);
    push_mailable_teacher(&mut q);
    q.push(" ORDER BY t.id");
    let mailable: Vec<String> = q.build_query_scalar().fetch_all(&db).await.unwrap();
    assert_eq!(json!(mailable), recorded["mailable"]);

    // More rows than one run reads: the limit is reached and said.
    send(&mut admin, &recorded["many"]).await;
    let rows = load_pending_match_rows(&db, now, &HashSet::new())
        .await
        .unwrap();
    assert_eq!(rows.len(), MAX_ROWS);
    let ends = json!([rows[0].id, rows[MAX_ROWS - 1].id]);
    assert_eq!(ends, recorded["ends"]);
    let plan = plan_match_emails(rows, &HashSet::new());
    assert_eq!(plan_json(&plan)["counts"], recorded["manyCounts"]);
}
