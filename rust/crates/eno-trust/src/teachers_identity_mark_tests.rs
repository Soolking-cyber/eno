//! What the TypeScript answered (`oracle/pure.ts`, `oracle/db.ts`) against `teachers_identity_mark.rs` and `teachers_identity_mark_card.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::kyc_identity::{IdentityMarkFacts, NameFact};
use crate::teachers_identity_mark::{mark_shown_for, mark_shown_on_card, mark_state_of};
use eno_base::compliance_account_state::VerificationStatus;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use tokio::sync::{Mutex, MutexGuard};

type Matrix = (
    String,
    bool,
    String,
    Option<String>,
    bool,
    Option<i64>,
    Value,
    bool,
    bool,
);

#[test]
fn every_state_as_the_typescript_has_it() {
    let lines = include_str!("../tests/fixtures/shared-lib_teachers-2-mark.jsonl").lines();
    let mut seen = 0;
    for line in lines {
        let (status, resubmitted, name, full_name, on, withdrawn, state, hidden, _): Matrix =
            serde_json::from_str(line).unwrap();
        let status = match status.as_str() {
            "unverified" => VerificationStatus::Unverified,
            "pending" => VerificationStatus::Pending,
            "verified" => VerificationStatus::Verified,
            "rejected" => VerificationStatus::Rejected,
            "expired" => VerificationStatus::Expired,
            "revoked" => VerificationStatus::Revoked,
            other => unreachable!("{other}"),
        };
        let name = match name.as_str() {
            "match" => NameFact::Match,
            "mismatch" => NameFact::Mismatch,
            _ => NameFact::None,
        };
        let m = MarkInput {
            profile_id: Uuid::nil(),
            full_name,
            identity_mark_on: on,
            identity_mark_withdrawn_at: withdrawn.map(|ms| DbTime::from_millis(ms).unwrap()),
        };
        let facts = IdentityMarkFacts {
            status,
            resubmitted,
            name,
        };
        assert_eq!(json!(mark_state_of(&m, &facts)), state, "{line}");
        assert_eq!(mark_hidden(&m), hidden, "{line}");
        seen += 1;
    }
    assert_eq!(seen, 720);
}

#[test]
fn a_name_never_reaches_a_log() {
    let m = MarkInput {
        profile_id: Uuid::nil(),
        full_name: Some("Anna".to_owned()),
        identity_mark_on: true,
        identity_mark_withdrawn_at: None,
    };
    assert_eq!(format!("{m:?}"), "MarkInput { .. }");
}

/// `TEACHERS_2_DB="$(fleetdb shared-lib_teachers-2)"`: a throwaway database with the site's tables. It is emptied, so one test at a time.
/// `TEACHERS_2_APP`: the login of the service (`oracle/role.sh`).
async fn filled() -> (MutexGuard<'static, ()>, Db, PgConnection, Value) {
    static TURN: Mutex<()> = Mutex::const_new(());
    let turn = TURN.lock().await;
    let url = std::env::var("TEACHERS_2_DB").unwrap();
    let app = std::env::var("TEACHERS_2_APP").unwrap_or_else(|_| url.clone());
    for url in [&url, &app] {
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
    }
    let recorded: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-2-cards.json"
    ))
    .unwrap();
    let config = DbConfig::new(&app).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    refill(&mut admin, &recorded).await;
    (turn, db, admin, recorded)
}

/// As `fill` of `oracle/db.ts`.
async fn refill(admin: &mut PgConnection, recorded: &Value) {
    let empty = recorded["empty"].as_str().unwrap().to_owned();
    sqlx::query(AssertSqlSafe(empty))
        .execute(&mut *admin)
        .await
        .unwrap();
    for part in recorded["seed"].as_array().unwrap() {
        let table = part[0].as_str().unwrap();
        let columns: Vec<String> = part[1]
            .as_object()
            .unwrap()
            .keys()
            .map(|name| format!(r#""{name}""#))
            .collect();
        let columns = columns.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns}
               FROM jsonb_array_elements($2::text::jsonb) r, jsonb_populate_record(NULL::"{table}", $1::text::jsonb || r)"#
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(part[1].to_string())
            .bind(part[2].to_string())
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

async fn marks(admin: &mut PgConnection, recorded: &Value) -> Value {
    let sql = recorded["MARKS"].as_str().unwrap().to_owned();
    let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_all(admin)
        .await
        .unwrap();
    rows.iter()
        .map(|row| serde_json::from_str::<Value>(row).unwrap())
        .collect()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn values_and_orphans_as_the_typescript_leaves_them() {
    let (_turn, db, mut admin, recorded) = filled().await;
    let clearable = count_orphan_marks(&db).await.unwrap();
    let mut cleared = clear_orphan_marks(&db).await.unwrap();
    cleared.sort();
    let after = count_orphan_marks(&db).await.unwrap();
    assert!(clearable > 5);
    let left = marks(&mut admin, &recorded).await;
    assert_eq!(
        json!([clearable, cleared, after, left]),
        recorded["orphans"]
    );

    refill(&mut admin, &recorded).await;
    let listings = recorded["seed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part[0] == "Listing")
        .unwrap();
    let mut wrote = Vec::new();
    for listing in listings[2].as_array().unwrap().iter().take(40) {
        let id = listing.get("id").unwrap_or(&listings[1]["id"]);
        let id = id.as_str().unwrap();
        for shown in [true, true, false, false, true] {
            let id = id.to_owned();
            let changed: Result<bool, DbError> = db
                .transaction(move |tx| {
                    Box::pin(async move { write_mark_card(tx, &id, shown).await })
                })
                .await;
            wrote.push(changed.unwrap());
        }
    }
    assert_eq!(json!(wrote), recorded["wrote"]);
    assert_eq!(marks(&mut admin, &recorded).await, recorded["wroteLeft"]);
}

fn at(ms: &Value) -> DbTime {
    DbTime::from_millis(ms.as_i64().unwrap()).unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_teacher_as_the_typescript_judges_them() {
    let (_turn, db, mut admin, recorded) = filled().await;
    let teachers: Vec<MarkInput> = sqlx::query_as(
        r#"SELECT "profileId", "fullName", "identityMarkOn", "identityMarkWithdrawnAt" FROM "TeacherProfile" ORDER BY "profileId""#,
    )
    .fetch_all(&db)
    .await
    .unwrap();
    assert!(teachers.len() > 80);
    let (now, later) = (at(&recorded["now"]), at(&recorded["later"]));
    let mut live = Vec::new();
    for m in &teachers {
        let card: Option<String> = sqlx::query_scalar(
            r#"SELECT l."identityMarkNotice" FROM "Listing" l JOIN "TeacherProfile" tp ON tp."listingId" = l."id" WHERE tp."profileId" = $1"#,
        )
        .bind(m.profile_id)
        .fetch_optional(&db)
        .await
        .unwrap()
        .flatten();
        let today = Some(IDENTITY_MARK_NOTICE_VERSION);
        live.push(json!([
            mark_state(&db, m, now).await.unwrap(),
            mark_shown_for(&db, m, now).await.unwrap(),
            mark_shown_on_card(&db, m, card.as_deref(), now)
                .await
                .unwrap(),
            mark_shown_on_card(&db, m, today, later).await.unwrap(),
        ]));
    }
    assert_eq!(json!(live), recorded["live"]);

    let everybody: Vec<Uuid> = teachers
        .iter()
        .map(|m| m.profile_id)
        .chain([Uuid::from_u128(1)])
        .collect();
    for (run, sync) in recorded["syncs"].as_array().unwrap().iter().enumerate() {
        let mut out = Vec::new();
        for person in &everybody {
            let synced = sync_mark_card(&db, *person, at(&sync[0])).await.unwrap();
            out.push(synced.map(|s| {
                let mut line = vec![json!(s.listing_id)];
                if run == 0 {
                    line.push(json!(s.districts));
                }
                line.extend([
                    json!(s.changed),
                    json!(s.shown),
                    json!(s.reason),
                    json!(s.hidden),
                ]);
                line
            }));
        }
        assert_eq!(json!(out), sync[1], "run {run}");
        assert_eq!(marks(&mut admin, &recorded).await, sync[2], "run {run}");
    }
}

/// The key is the one of the teacher's saves in both apps.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_sync_waits_for_a_save() {
    let (_turn, db, mut admin, _) = filled().await;
    let person: Uuid = sqlx::query_scalar(r#"SELECT "id" FROM "Profile" ORDER BY "id" LIMIT 1"#)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    let mut save = admin.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('teacher:' || $1::text))")
        .bind(person)
        .execute(&mut *save)
        .await
        .unwrap();
    let sync = sync_mark_card(&db, person, DbTime::now());
    let waited = tokio::time::timeout(std::time::Duration::from_millis(400), sync).await;
    assert!(waited.is_err());
}
