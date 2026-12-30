//! Each case was run by `src/lib/handle.ts` on equal rows: its answers, the rows left and what it logged are the fixture.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::Mutex;

use eno_db::sqlx::{Connection, PgConnection, Row};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};

use super::*;

static LOGGED: Mutex<Vec<String>> = Mutex::new(Vec::new());

const STAND: Rules = Rules {
    log: |_, ctx| {
        LOGGED
            .lock()
            .unwrap()
            .push(ctx["op"].as_str().unwrap().to_owned());
    },
};

fn owner(v: &Value) -> HandleOwner {
    match v["profileId"].as_str() {
        Some(id) => HandleOwner::Profile(Uuid::parse_str(id).unwrap()),
        None => HandleOwner::Seller(v["sellerId"].as_str().unwrap().to_owned()),
    }
}

/// Random digits are written "#", as in the recording.
fn norm(h: &str) -> String {
    if let Some((head, tail)) = h.rsplit_once('_')
        && tail.len() == 4
        && tail.bytes().all(|c| c.is_ascii_digit())
    {
        return format!("{head}_####");
    }
    if h.len() == 3 && h.starts_with('u') && h[1..].bytes().all(|c| c.is_ascii_digit()) {
        return "u##".to_owned();
    }
    h.to_owned()
}

async fn op(db: &Db, op: &Value) -> Value {
    let uuid = |v: &Value| v.as_str().map(|s| Uuid::parse_str(s).unwrap());
    match op[0].as_str().unwrap() {
        "claim" => match claim_handle(db, &owner(&op[1]), op[2].as_str().unwrap()).await {
            Ok(h) => json!({ "ok": h }),
            Err(HandleError::Db(_)) => json!({ "err": "db" }),
            Err(e) => json!({ "err": e.to_string() }),
        },
        "holders" => {
            let mut got = subdomain_key_holders(db, op[1].as_str().unwrap())
                .await
                .unwrap();
            got.sort();
            json!(got)
        }
        "auto" => json!(auto_with(STAND, db, &owner(&op[1]), op[2].as_str()).await),
        "consolidate" => {
            let seller = op[1].as_str().unwrap();
            consolidate_with(STAND, db, seller, op[2].as_str(), uuid(&op[3])).await;
            Value::Null
        }
        "revert" => {
            let profile = uuid(&op[1]).unwrap();
            revert_with(STAND, db, profile, op[2].as_str(), op[3].as_str()).await;
            Value::Null
        }
        other => panic!("{other}"),
    }
}

/// `SHARED_LIB_19_DB="$(fleetdb shared-lib-19)"`: a throwaway database with the site's tables. It is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let url = std::env::var("SHARED_LIB_19_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut count = 0;
    for line in include_str!("../../tests/fixtures/shared-lib-19-handle-db.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        for sql in case["setup"].as_array().unwrap() {
            let sql = sql.as_str().unwrap().to_owned();
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut admin)
                .await
                .unwrap();
        }
        LOGGED.lock().unwrap().clear();
        let mut answers = Vec::new();
        for one in case["ops"].as_array().unwrap() {
            answers.push(op(&db, one).await);
        }
        let name = &case["name"];
        assert_eq!(json!(answers), case["answers"], "{name}");
        let mut rows: Vec<(String, Option<String>, Option<String>)> =
            sqlx::query(r#"SELECT "handle", "profileId"::text, "sellerId" FROM "Handle""#)
                .fetch_all(&mut admin)
                .await
                .unwrap()
                .iter()
                .map(|r| (norm(r.get(0)), r.get(1), r.get(2)))
                .collect();
        rows.sort();
        assert_eq!(json!(rows), case["rows"], "{name}");
        assert_eq!(json!(*LOGGED.lock().unwrap()), case["logs"], "{name}");
        count += 1;
    }
    sqlx::raw_sql(r#"DROP TRIGGER IF EXISTS t ON "Handle""#)
        .execute(&mut admin)
        .await
        .unwrap();
    assert!(count >= 30, "{count}");
}
