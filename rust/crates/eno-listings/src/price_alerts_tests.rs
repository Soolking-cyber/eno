//! `oracle/db.ts` recorded what `price-alerts.ts` answers and writes, step by step on one database.
#![allow(clippy::unwrap_used)]

use eno_db::{DbConfig, DbErrorKind, RoleCheck};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// The step, the account, on or off, the notice (or the row to put in); then the answer, the switch after it, the savers and the rows.
#[derive(Deserialize)]
struct Step(
    String,
    String,
    Option<bool>,
    Value,
    Value,
    Option<bool>,
    Option<[Vec<u32>; 4]>,
    Value,
);

/// `SHARED_LIB_39_DB="$(fleetdb shared-lib-39)"`: a throwaway database with the site's tables. It is emptied.
async fn database(setup: &[String]) -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_39_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in setup {
        sqlx::raw_sql(AssertSqlSafe(sql.clone()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    (Db::connect(&config).await.unwrap(), admin)
}

async fn savers(db: &Db, listing: &str, take: i64) -> Vec<u32> {
    let ids = price_alert_savers(db, listing, take).await.unwrap();
    ids.iter()
        .map(|id| id[id.len() - 2..].parse().unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_writes_as_typescript() {
    let mut lines = include_str!("../tests/fixtures/shared-lib-39-alerts.jsonl").lines();
    let setup: Vec<String> = serde_json::from_str(lines.next().unwrap()).unwrap();
    let state: String = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (db, mut admin) = database(&setup).await;
    let mut count = 0;
    for line in lines {
        let Step(op, profile, on, x, answer, read, saved, rows) =
            serde_json::from_str(line).unwrap();
        match op.as_str() {
            "end" => {
                let left: String = sqlx::query_scalar(AssertSqlSafe(state.clone()))
                    .fetch_one(&mut admin)
                    .await
                    .unwrap();
                let left: Vec<Value> = serde_json::from_str(&left).unwrap();
                assert_eq!(left, *rows.as_array().unwrap());
                assert!(left.len() > 60, "{}", left.len());
                continue;
            }
            "seed" => {
                sqlx::query(
                    r#"INSERT INTO compliance_audit ("actorType", action, "subjectType", "subjectId", detail, "rowHash")
                       VALUES ('user', $1, $2, $3, $4::text::jsonb, repeat('a', 64))"#,
                )
                .bind(x[0].as_str())
                .bind(x[1].as_str())
                .bind(&profile)
                .bind(x[2].as_str())
                .execute(&mut admin)
                .await
                .unwrap();
            }
            "set" => {
                let got = match set_price_alerts(&db, &profile, on.unwrap(), x.as_str()).await {
                    Ok(on) => json!(on),
                    Err(PriceAlertError::NoticeChanged) => json!("notice_changed"),
                    Err(PriceAlertError::Db(error)) => json!(format!("{error}")),
                };
                assert_eq!(got, answer, "{line}");
            }
            "read" => {}
            _ => unreachable!(),
        }
        assert_eq!(
            read_price_alerts(&db, &profile).await.unwrap(),
            read.unwrap(),
            "{line}"
        );
        let found = [
            savers(&db, "l1", 100).await,
            savers(&db, "l1", 2).await,
            savers(&db, "l2", 100).await,
            savers(&db, "nope", 100).await,
        ];
        assert_eq!(found, saved.unwrap(), "{line}");
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM compliance_audit")
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(json!(total), rows, "{line}");
        count += 1;
    }
    assert!(count > 150, "{count}");

    // Two at once are one line, and an account's lock holds up nobody else and gives up after three seconds.
    let (a, b) = ("account-a", "account-b");
    let shown = Some(PRICE_ALERT_NOTICE_VERSION);
    let (one, two) = tokio::join!(
        set_price_alerts(&db, a, true, shown),
        set_price_alerts(&db, a, true, shown)
    );
    assert!(one.unwrap() && two.unwrap());
    let written: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM compliance_audit WHERE "subjectId" = $1"#)
            .bind(a)
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(written, 1);
    sqlx::query("SELECT pg_advisory_lock(hashtext('saved.price_alerts'), hashtext($1))")
        .bind(a)
        .execute(&mut admin)
        .await
        .unwrap();
    assert!(set_price_alerts(&db, b, true, shown).await.unwrap());
    let begun = std::time::Instant::now();
    let refused = set_price_alerts(&db, a, false, None).await;
    let waited = begun.elapsed().as_millis();
    assert!((2_900..6_000).contains(&waited), "{waited}");
    assert!(
        matches!(&refused, Err(PriceAlertError::Db(error)) if error.kind() == DbErrorKind::LockNotAvailable),
        "{refused:?}"
    );
}

#[test]
fn only_an_on_under_the_words_of_today_counts() {
    let on = |action: &str, detail: Value| {
        let action = action.to_owned();
        Switch { action, detail }.is_on()
    };
    assert!(on(PRICE_ALERTS_ON, json!({ "notice": "2026-11-18" })));
    assert!(!on(PRICE_ALERTS_OFF, json!({ "notice": "2026-11-18" })));
    for detail in [
        json!({}),
        json!(null),
        json!({ "notice": 1 }),
        json!({ "notice": "2026-01-01" }),
        json!(["2026-11-18"]),
        json!("2026-11-18"),
    ] {
        assert!(!on(PRICE_ALERTS_ON, detail));
    }
}
