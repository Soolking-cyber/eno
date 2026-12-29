//! `carry.rs` against what TypeScript answered (`oracle/pure.ts`) and left in the table (`oracle/db.ts`).
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use eno_db::{DbConfig, RoleCheck};
use js_compat::base64;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::emails_sign_in_link::tests::{recorded, sha256};

#[test]
fn shapes_and_values_as_in_typescript() {
    let fixture = include_str!("../tests/fixtures/area-auth-2-carry.jsonl");
    let (mut shapes, mut read, mut refused) = (0, 0, 0);
    for case in recorded("carry", fixture) {
        let text = case[1].as_str().unwrap_or_default();
        let value = match case[0].as_str().unwrap() {
            "size" => {
                let text = "A".repeat(usize::try_from(case[1].as_u64().unwrap()).unwrap());
                let got = json!([is_carry_token(&text), is_carry_value(&text)]);
                assert_eq!(got, json!([case[2], case[3]]), "{case}");
                continue;
            }
            shape @ ("token" | "value") => {
                let allowed = match shape {
                    "token" => is_carry_token(text),
                    _ => is_carry_value(text),
                };
                assert_eq!(json!(allowed), case[2], "{case}");
                shapes += 1;
                continue;
            }
            "json" => base64::encode_url(text.as_bytes()),
            "raw" => text.to_owned(),
            other => panic!("{other}"),
        };
        let got = canonical_carry(&value);
        let Some(want) = case[2].as_str() else {
            assert_eq!(got, None, "{case}");
            refused += 1;
            continue;
        };
        let got = got.unwrap_or_else(|| panic!("{case}"));
        // What is stored is what the form itself would write.
        assert_eq!(canonical_carry(&got).as_ref(), Some(&got), "{case}");
        let got = String::from_utf8(base64::decode_lenient(&got)).unwrap();
        assert!(want == got || want == sha256(&got), "{case}\n{got}");
        read += 1;
    }
    assert!(
        shapes > 60 && read > 100 && refused > 15,
        "{shapes} {read} {refused}"
    );
}

/// The service's login on a throwaway database: the three functions, and no right on the table.
const LOGIN: &str = "DO $do$ BEGIN
  IF to_regrole('eno_rust_carry_test') IS NULL THEN CREATE ROLE eno_rust_carry_test LOGIN NOINHERIT NOSUPERUSER NOBYPASSRLS; END IF;
END $do$;
GRANT USAGE ON SCHEMA public TO eno_rust_carry_test;
GRANT EXECUTE ON FUNCTION public.kv_get(text), public.kv_set(text, jsonb, integer, boolean), public.carry_drop(text) TO eno_rust_carry_test";

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

/// `AUTH_2_DB="$(fleetdb area-auth-2)"`: a throwaway database with the site's tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let url = std::env::var("AUTH_2_DB").unwrap();
    assert!(
        url.contains("postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(
        &mut admin,
        include_str!("../../../../scripts/rust-login-sign-in-helpers.sql"),
    )
    .await;
    run(&mut admin, LOGIN).await;
    run(&mut admin, "DELETE FROM kv_store WHERE key LIKE 'carry:%'").await;
    let login = url.replace("postgres@", "eno_rust_carry_test@");
    let config = DbConfig::new(&login).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let direct = sqlx::query("SELECT key FROM kv_store").execute(&db).await;
    assert!(direct.is_err(), "the login must not read the table");

    let steps = include_str!("../tests/fixtures/area-auth-2-carry-steps.jsonl").lines();
    let mut steps = steps.map(|line| serde_json::from_str::<Value>(line).unwrap());
    let left = steps.next().unwrap()["left"].as_str().unwrap().to_owned();
    let mut count = 0;
    for case in steps {
        let step = |at: usize| case["step"][at].as_str().unwrap();
        let (token, value) = (step(1), step(2));
        let got = match step(0) {
            "sql" => {
                run(&mut admin, token).await;
                Value::Null
            }
            "put" => json!(put_carry(&db, token, value).await.unwrap()),
            "read" => json!(read_carry(&db, token).await.unwrap()),
            "drop" => json!(drop_carry(&db, token).await.unwrap()),
            other => panic!("{other}"),
        };
        assert_eq!(got, case["got"], "{case}");
        let rows = sqlx::query_scalar(AssertSqlSafe(left.clone()));
        let rows: String = rows.fetch_one(&mut admin).await.unwrap();
        let rows: Value = serde_json::from_str(&rows).unwrap();
        assert_eq!(rows, case["left"], "{case}");
        count += 1;
    }
    assert!(count >= 55, "{count}");
}

#[tokio::test]
async fn a_database_that_is_down_is_an_error() {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
    let token = "T".repeat(43);
    assert!(put_carry(&db, &token, "x").await.is_err());
    assert!(read_carry(&db, &token).await.is_err());
    assert!(drop_carry(&db, &token).await.is_err());
}
