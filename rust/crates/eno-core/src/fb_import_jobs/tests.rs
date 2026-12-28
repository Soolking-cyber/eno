#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::sqlx::{self, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};

use super::*;

/// The steps `oracle/jobs.ts` ran through `jobs.ts` and `known.ts`, with the rows each one left. Every file starts with a seed.
const RECORDED: [&str; 3] = [
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-jobs-1.jsonl"),
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-jobs-2.jsonl"),
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-jobs-3.jsonl"),
];
const DUMP: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-dump.sql");

/// The database of `fleetdb shared-lib_fb-import-1` in `ENO_FB_IMPORT_DB`. It is emptied.
async fn throwaway() -> (Db, PgConnection) {
    let url = std::env::var("ENO_FB_IMPORT_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let admin = PgConnection::connect(&url).await.unwrap();
    (Db::connect(&config).await.unwrap(), admin)
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

async fn state(admin: &mut PgConnection) -> Value {
    let text: String = sqlx::query_scalar(DUMP).fetch_one(admin).await.unwrap();
    serde_json::from_str(&text).unwrap()
}

async fn answer(db: &Db, op: &Value) -> Value {
    let now = DbTime::from_millis(1_749_988_800_000).unwrap();
    assert_eq!(now.to_string(), "2025-06-15T12:00:00.000Z");
    let text = |at: usize| op[at].as_str().unwrap();
    match text(0) {
        "create" => {
            let shas: Vec<String> = serde_json::from_value(op[3].clone()).unwrap();
            let profile = text(1).parse().unwrap();
            match create_import_job(db, profile, text(2), &shas)
                .await
                .unwrap()
            {
                Ok(_) => json!({ "ok": true }),
                Err(Active) => json!({ "ok": false, "reason": "active" }),
            }
        }
        "claim" => {
            let claimed = claim_import_job(db, now).await.unwrap().map(|mut job| {
                assert_eq!(job.lease_id.parse::<Uuid>().unwrap().get_version_num(), 4);
                job.lease_id = "L".to_owned();
                if job.job_id.len() > 20 {
                    job.job_id = "NEW".to_owned();
                }
                job
            });
            json!(claimed)
        }
        "report" => {
            let items: Vec<ReportedItem> = serde_json::from_value(op[3].clone()).unwrap();
            json!(
                add_reported_items(db, text(1), text(2), &items, now)
                    .await
                    .unwrap()
            )
        }
        "end" => {
            let end: JobEnd = serde_json::from_value(op[3].clone()).unwrap();
            json!(
                end_import_job(db, text(1), text(2), end, now)
                    .await
                    .unwrap()
            )
        }
        "sweep" => json!(sweep_import_jobs(db, now).await.unwrap()),
        "known" => json!(
            listings_from_facebook(db, text(1).parse().unwrap())
                .await
                .unwrap()
        ),
        other => panic!("{other}"),
    }
}

/// Both tests empty the same database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_the_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    let mut steps = 0;
    for line in RECORDED.iter().flat_map(|file| file.lines()) {
        let line: Value = serde_json::from_str(line).unwrap();
        if let Some(seed) = line["seed"].as_array() {
            for sql in seed {
                run(&mut admin, sql.as_str().unwrap()).await;
            }
            continue;
        }
        let got = answer(&db, &line["op"]).await;
        assert_eq!(got, line["answer"], "step {steps}: {}", line["op"][0]);
        assert_eq!(
            state(&mut admin).await,
            line["state"],
            "rows after step {steps}: {}",
            line["op"]
        );
        steps += 1;
    }
    assert_eq!(steps, 28);
}

/// Queued for more than a day: with a listing it goes to sorting, or stays when it moved lately; without one it is closed.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_queued_job_with_listings_is_not_closed_as_unread() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    for sql in [
        r#"TRUNCATE "FacebookImportItem", "FacebookImportJob", "Profile" CASCADE"#,
        r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ('00000000-0000-4000-8000-00000000000a', 't', now())"#,
        r#"INSERT INTO "FacebookImportJob" (id, "profileId", "fbName", "pictureShas", status, "createdAt", "updatedAt")
           SELECT id, '00000000-0000-4000-8000-00000000000a', 'n', '{}', 'queued', '2025-06-14T10:00:00', moved::timestamp
           FROM (VALUES ('full', '2025-06-14T10:00:00'), ('moving', '2025-06-15T11:00:00'), ('none', '2025-06-15T11:00:00')) v (id, moved)"#,
        r#"INSERT INTO "FacebookImportItem" (id, "jobId", "fbItemId", raw, status, "updatedAt")
           VALUES ('a', 'full', '1', '{}', 'raw', now()), ('b', 'moving', '2', '{}', 'raw', now())"#,
    ] {
        run(&mut admin, sql).await;
    }
    let swept = answer(&db, &json!(["sweep"])).await;
    assert_eq!(swept, json!({ "timedOut": 1, "deleted": 0, "unstuck": 0 }));
    let left: Vec<(String, String)> =
        sqlx::query_as(r#"SELECT id, status FROM "FacebookImportJob" ORDER BY id"#)
            .fetch_all(&mut admin)
            .await
            .unwrap();
    let left: Vec<(&str, &str)> = left.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    assert_eq!(
        left,
        [
            ("full", "sorting"),
            ("moving", "queued"),
            ("none", "unavailable")
        ]
    );
}

/// An overlapping report moved the same listing into this import first: the unique index refuses, and that is no failure.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_draft_already_moved_here_is_left_alone() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    for sql in [
        r#"TRUNCATE "FacebookImportItem", "FacebookImportJob", "Profile" CASCADE"#,
        r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ('00000000-0000-4000-8000-00000000000a', 't', now())"#,
        r#"INSERT INTO "FacebookImportJob" (id, "profileId", "fbName", "pictureShas", "updatedAt") VALUES ('old', '00000000-0000-4000-8000-00000000000a', 'n', '{}', now()), ('new', '00000000-0000-4000-8000-00000000000a', 'n', '{}', now())"#,
        r#"INSERT INTO "FacebookImportItem" (id, "jobId", "fbItemId", raw, status, price, "updatedAt") VALUES ('a', 'old', '12345', '{"priceAmount":"5000","currency":"VND"}', 'draft', 5000, now()), ('b', 'new', '12345', '{}', 'draft', 1, now())"#,
    ] {
        run(&mut admin, sql).await;
    }
    let before = state(&mut admin).await;
    let draft = WaitingDraft {
        id: "a".to_owned(),
        raw: r#"{"priceAmount":"5000","currency":"VND"}"#.to_owned(),
        price: Some(5000.0),
        reason: None,
    };
    let item = ReportedItem {
        fb_item_id: "12345".to_owned(),
        title: "t".to_owned(),
        description: None,
        price_amount: Some("4000".to_owned()),
        currency: Some("VND".to_owned()),
        location: None,
        condition: None,
        photos: Vec::new(),
    };
    keep_draft(&db, "new", &draft, &item).await.unwrap();
    assert_eq!(state(&mut admin).await, before);
}

/// A route answers from these, and a job may be spawned with them.
#[allow(dead_code)]
fn the_futures_are_send(db: &Db, now: DbTime, items: &[ReportedItem]) {
    fn send<T: Send>(_: T) {}
    send(create_import_job(db, Uuid::nil(), "", &[]));
    send(claim_import_job(db, now));
    send(add_reported_items(db, "", "", items, now));
    send(end_import_job(db, "", "", JobEnd::Error, now));
    send(sweep_import_jobs(db, now));
}
