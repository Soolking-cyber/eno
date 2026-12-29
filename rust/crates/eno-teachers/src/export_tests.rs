//! `oracle/export.ts` ran `teacherExportOf` and `identityVerificationExportOf` on the same rows; the answers are compared as text.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use eno_db::{DbConfig, RoleCheck};
use eno_trust::compliance_declaration_text::declarations;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const P: &str = "00000000-0000-4000-8000-00000000abcd";

static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `AREA_ACCOUNT_1_DB` is `W/bin/fleetdb area-account-1`; its tables are emptied.
async fn database() -> (Db, PgConnection) {
    let url = std::env::var("AREA_ACCOUNT_1_DB").unwrap();
    let ours = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(ours, "not the throwaway database");
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let admin = PgConnection::connect(&url).await.unwrap();
    (Db::open(&config).unwrap(), admin)
}

async fn all(admin: &mut PgConnection, statements: &Value) {
    for sql in statements.as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

async fn put(admin: &mut PgConnection, table: &str, row: &Value) {
    let names = row.as_object().unwrap().keys();
    let names: Vec<String> = names.map(|name| format!(r#""{name}""#)).collect();
    let names = names.join(", ");
    let sql = format!(
        r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1)"#
    );
    let sql = sqlx::query(AssertSqlSafe(sql)).bind(row);
    sql.execute(&mut *admin).await.unwrap();
}

/// The fixture names the words of a declaration, which are long and the same each time.
fn shortened(mut text: String) -> String {
    for d in declarations() {
        let words = js_json::stringify(&Words {
            vi: &d.vi,
            en: &d.en,
        });
        text = text.replace(&words.unwrap(), &format!("{{{}}}", d.id));
    }
    text
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_copies_of_the_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = database().await;
    let whole = std::env::var("AREA_ACCOUNT_1_FULL").ok();
    let whole = whole.map(|dir| std::fs::read_to_string(format!("{dir}/export.jsonl")).unwrap());
    let kept = include_str!("../tests/fixtures/area-account-1-export.jsonl");
    let cases = whole.as_deref().unwrap_or(kept).lines();
    let cases: Vec<Value> = cases.map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(cases.len() >= 6);
    let me = Uuid::parse_str(P).unwrap();
    for (at, case) in cases.iter().enumerate() {
        all(&mut admin, &cases[0]["wipe"]).await;
        for table in case["rows"].as_array().unwrap() {
            for row in table[1].as_array().unwrap() {
                put(&mut admin, table[0].as_str().unwrap(), row).await;
            }
        }
        all(&mut admin, &case["after"]).await;
        let teacher = js_json::stringify(&teacher_export_of(&db, me).await.unwrap()).unwrap();
        assert_eq!(teacher, case["teacher"].as_str().unwrap(), "case {at}");
        let checks = identity_verification_export_of(&db, me).await.unwrap();
        let checks = shortened(js_json::stringify(&checks).unwrap());
        assert_eq!(checks, case["identity"].as_str().unwrap(), "case {at}");
    }
    println!("{} cases", cases.len());
}

/// TypeScript gives a new column by itself; here somebody has to add it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_column_of_the_table_is_given() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (_, mut admin) = database().await;
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns WHERE table_schema = 'public' AND table_name = 'TeacherProfile'",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert!(columns.len() > 60);
    let list = TEACHER_SQL.split(" FROM ").next().unwrap();
    let list = list.replace("::text", " ").replace(['"', ','], " ");
    let named: Vec<&str> = list.split_whitespace().collect();
    for column in columns {
        assert!(
            named.contains(&column.as_str()),
            "{column} is missing in the export"
        );
    }
}

/// A failed read is an error, never a copy with less in it.
#[tokio::test]
async fn without_a_database_there_is_no_copy() {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
    assert!(teacher_export_of(&db, Uuid::nil()).await.is_err());
    let checks = identity_verification_export_of(&db, Uuid::nil()).await;
    assert!(checks.is_err());
}

fn check(version: Option<&str>) -> IdentityExportRow {
    IdentityExportRow {
        tier: "basic".to_owned(),
        method: "document".to_owned(),
        status: "verified".to_owned(),
        submitted_at: DbTime::from_millis(1).unwrap(),
        decided_at: None,
        declaration_version: version.map(str::to_owned),
        declaration_hash: Some("h".to_owned()),
        declared_at: DbTime::from_millis(2),
        declaration_ip: Some("203.0.113.7".to_owned()),
    }
}

#[test]
fn the_words_are_those_of_the_version_that_was_affirmed() {
    let versions = [
        None,
        Some(""),
        Some("identity-v1"),
        Some("identity-v2"),
        Some("identity-v9"),
    ];
    let rows = identity_verification_export_rows(versions.map(check).to_vec());
    let rows = serde_json::to_value(&rows).unwrap();
    assert!(rows[0]["declaration"].is_null() && rows[1]["declaration"].is_null());
    for (at, id) in [(2, "identity-v1"), (3, "identity-v2")] {
        let known = declaration(id).unwrap();
        let words = json!({ "vi": known.vi, "en": known.en });
        assert_eq!(rows[at]["declaration"]["words"], words);
        assert_eq!(rows[at]["declaration"]["version"], id);
    }
    assert_ne!(
        rows[2]["declaration"]["words"],
        rows[3]["declaration"]["words"]
    );
    let unknown = json!({
        "version": "identity-v9", "declaredAt": "1970-01-01T00:00:00.002Z", "ip": "203.0.113.7", "hash": "h", "words": null
    });
    assert_eq!(rows[4]["declaration"], unknown);
}

#[test]
fn nothing_of_a_person_reaches_a_log() {
    let row = check(Some("identity-v2"));
    let shown = format!(
        "{row:?} {:?}",
        identity_verification_export_rows(vec![row.clone()])
    );
    assert!(!shown.contains("203.0.113.7"), "{shown}");
}
