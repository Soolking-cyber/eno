#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};

use super::*;
use crate::{
    dm_lock::teacher_dm_lock,
    test_people::{all_signed_in, own, sign_in},
};

#[test]
fn a_week_less_twelve_hours() {
    let at = |text: &str| {
        #[allow(clippy::cast_possible_truncation)]
        DbTime::from_millis(js_compat::date::parse(text).unwrap() as i64).unwrap()
    };
    assert_eq!(
        iso(week_ago(at("2026-10-28T02:00:00.000Z"))).unwrap(),
        "2026-10-21T14:00:00.000Z"
    );
}

#[test]
fn the_answers_as_json() {
    let yes = Confirmed {
        confirmed_at: "x".to_owned(),
        cover: false,
    };
    assert_eq!(
        serde_json::to_string(&yes).unwrap(),
        r#"{"ok":true,"confirmedAt":"x","cover":false}"#
    );
    assert_eq!(
        serde_json::to_string(&CheckInView::default()).unwrap(),
        r#"{"teacher":false,"live":false,"hidden":false,"jobTypes":[],"coverOpen":false,"coverSlots":[],"confirmedAt":null}"#
    );
    assert_eq!(
        serde_json::to_string(&CronCount::default()).unwrap(),
        r#"{"notified":0,"pushed":0}"#
    );
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    for statement in sql.as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        admin.execute(AssertSqlSafe(statement)).await.unwrap();
    }
}

/// One row as a JSON array, as `oracle/db.ts` reads it.
async fn rows(admin: &mut PgConnection, sql: &'static str) -> Value {
    let rows: Vec<String> = sqlx::query_scalar(sql).fetch_all(admin).await.unwrap();
    rows.iter()
        .map(|row| serde_json::from_str::<Value>(row).unwrap())
        .collect()
}

async fn left(admin: &mut PgConnection) -> Value {
    let bells = r#"SELECT jsonb_build_array("recipientId"::text, type, title, body, url, read,
                "actorName" IS NULL AND "conversationId" IS NULL AND "listingId" IS NULL, id LIKE 'n%',
                abs(extract(epoch FROM (now() AT TIME ZONE 'UTC') - "createdAt")) < 120)::text
           FROM public."Notification" ORDER BY "recipientId"::text, "createdAt", id"#;
    let changed = r#"SELECT jsonb_build_array(tp."profileId"::text,
                to_char(l."availabilityConfirmedAt", 'YYYY-MM-DD"T"HH24:MI:SS.MS'),
                to_char(tp."coverConfirmedAt", 'YYYY-MM-DD"T"HH24:MI:SS.MS'),
                l."updatedAt" > '2026-11-01', tp."updatedAt" > '2026-11-01', l.status, tp.status)::text
           FROM public."TeacherProfile" tp LEFT JOIN public."Listing" l ON l.id = tp."listingId" ORDER BY tp."profileId"::text"#;
    json!({ "bells": rows(admin, bells).await, "changed": rows(admin, changed).await })
}

/// The answer "yes" has the time of the database; TypeScript's was the `now` of the recording. Any time since `began` becomes that one.
fn as_recorded(mut value: Value, began: DbTime, now: DbTime) -> Value {
    match &mut value {
        Value::Array(all) => {
            for one in all {
                *one = as_recorded(one.take(), began, now);
            }
        }
        Value::Object(all) => {
            for one in all.values_mut() {
                *one = as_recorded(one.take(), began, now);
            }
        }
        Value::String(text) => {
            let zone = if text.ends_with('Z') { "Z" } else { "" };
            let time = js_compat::date::parse(&format!("{}Z", text.trim_end_matches('Z')));
            #[allow(clippy::cast_precision_loss)]
            if text.contains('T') && time.is_ok_and(|time| time >= began.millis() as f64) {
                *text = iso(now).unwrap().trim_end_matches('Z').to_owned() + zone;
            }
        }
        _ => {}
    }
    value
}

fn answer(result: &Result<Confirmed, CheckInError>) -> Value {
    match result {
        Ok(yes) => json!(yes),
        Err(error) => json!({ "ok": false, "error": error.as_str() }),
    }
}

/// `oracle/db.ts` ran the same steps with the TypeScript functions on the same rows.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_on_equal_rows() {
    let url = std::env::var("ENO_TEACHERS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    // The functions run with the rights of `oracle/grants.toml` and no more; `role.mjs --apply` made the login.
    let login = std::env::var("ENO_TEACHERS_1_LOGIN");
    let login = login.unwrap_or_else(|_| url.replace("//postgres@", "//eno_rust_teachers_1@"));
    let mut config = DbConfig::new(&login).unwrap();
    if login == url {
        config = config.role_check(RoleCheck::Off);
    }
    let db = Db::open(&config).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    all_signed_in(&mut admin).await;
    let recorded: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-1-db.json"
    ))
    .unwrap();
    let now = DbTime::from_millis(recorded["now"].as_i64().unwrap()).unwrap();
    let people: Vec<Uuid> = serde_json::from_value(recorded["people"].clone()).unwrap();
    assert!(people.len() > 30);
    for person in &people {
        sign_in(&mut admin, *person).await;
    }

    run(&mut admin, &recorded["seed"]).await;
    let mut views = Vec::new();
    for person in &people {
        views.push(check_in_view(&db, own(*person)).await.unwrap());
    }
    assert_eq!(json!(views), recorded["views"]);
    let sent = [
        send_teacher_check_ins(&db, now).await.unwrap(),
        send_teacher_check_ins(&db, now).await.unwrap(),
    ];
    assert_eq!(json!(sent), recorded["sent"]);
    assert_eq!(left(&mut admin).await, recorded["afterSend"]);
    let mut claimed = Vec::new();
    for person in &people {
        claimed.push(claim_and_ask(&db, *person, now).await.unwrap());
    }
    assert_eq!(json!(claimed), recorded["claimed"]);

    run(&mut admin, &recorded["seed"]).await;
    let (mut claimed, mut confirmed) = (Vec::new(), Vec::new());
    for person in &people {
        claimed.push(claim_and_ask(&db, *person, now).await.unwrap());
    }
    assert_eq!(json!(claimed), recorded["claimedFirst"]);
    let began = DbTime::from_millis(DbTime::now().millis() - 5000).unwrap();
    for person in &people {
        confirmed.push(answer(
            &confirm_teacher_check_in(&db, own(*person)).await.unwrap(),
        ));
    }
    let confirmed = as_recorded(json!(confirmed), began, now);
    assert_eq!(confirmed, recorded["confirmed"]);
    let after = as_recorded(left(&mut admin).await, began, now);
    assert_eq!(after, recorded["afterYes"]);
    let mut views = Vec::new();
    for person in &people {
        views.push(check_in_view(&db, own(*person)).await.unwrap());
    }
    let views = as_recorded(json!(views), began, now);
    assert_eq!(views, recorded["viewsAfter"]);

    // One bell that cannot be written does not stop the others.
    run(&mut admin, &recorded["seed"]).await;
    run(&mut admin, &recorded["refuse"]).await;
    let sent = send_teacher_check_ins(&db, now).await;
    let bells = left(&mut admin).await["bells"].as_array().unwrap().len();
    run(&mut admin, &recorded["allow"]).await;
    assert_eq!(json!(sent.unwrap()), recorded["withOneFailure"]);
    assert_eq!(json!(bells), recorded["bellsWithFailure"]);

    // More than one run asks: the oldest first, and the id decides between equals.
    run(&mut admin, &recorded["many"]).await;
    let sent = send_teacher_check_ins(&db, now).await.unwrap();
    assert_eq!(json!(sent), recorded["sentMany"]);
    let waiting = r#"SELECT to_jsonb(p.id::text)::text FROM public."Profile" p
        WHERE NOT EXISTS (SELECT 1 FROM public."Notification" n WHERE n."recipientId" = p.id) ORDER BY p.id::text"#;
    assert_eq!(rows(&mut admin, waiting).await, recorded["waiting"]);

    // Two runs at once: still one bell each.
    run(&mut admin, &recorded["seed"]).await;
    let (one, two) = tokio::join!(
        send_teacher_check_ins(&db, now),
        send_teacher_check_ins(&db, now)
    );
    let both = one.unwrap().notified + two.unwrap().notified;
    assert_eq!(json!(both), recorded["sent"][0]["notified"]);
    assert_eq!(
        left(&mut admin).await["bells"],
        recorded["afterSend"]["bells"]
    );

    // The key of the message lock.
    let person = people[0];
    let keys: Vec<String> = db
        .transaction(move |tx| {
            Box::pin(async move {
                teacher_dm_lock(tx, person).await?;
                Ok::<_, DbError>(
                    sqlx::query_scalar(
                        "SELECT classid::text || ':' || objid::text || ':' || objsubid::text FROM pg_locks
                          WHERE locktype = 'advisory' AND pid = pg_backend_pid()",
                    )
                    .fetch_all(&mut **tx)
                    .await?,
                )
            })
        })
        .await
        .unwrap();
    assert_eq!(json!(keys), recorded["lockKey"]);
}
