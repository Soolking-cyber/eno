//! What the TypeScript answered (`oracle/pure.ts`, `oracle/db.ts`) against `kyc_identity.rs`.
#![allow(clippy::unwrap_used)]

use super::*;
use eno_base::edition::Edition;
use eno_db::{DbConfig, RoleCheck, Tx, sqlx::AssertSqlSafe};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::{Mutex, MutexGuard};

type RowCells = (
    String,
    String,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// The setting, the rows, the answer (tier, name, nationality, nationalities, residence, end, decision) and the warnings.
type History = (Option<String>, Vec<RowCells>, Option<Value>, Vec<String>);

fn moment(millis: Option<i64>) -> Option<DbTime> {
    millis.map(|millis| DbTime::from_millis(millis).unwrap())
}

fn row(cells: RowCells) -> IdentityRow {
    let (tier, status, decided, expires, name, nationality, country, source, document) = cells;
    IdentityRow {
        tier,
        status,
        decided_at: moment(decided),
        document_expires_at: moment(expires),
        full_name: name,
        nationality,
        residence_country: country,
        residence_source: source,
        document_type: document,
    }
}

/// `KYC_HISTORIES` names the full recording.
fn histories() -> Vec<History> {
    let text = std::env::var("KYC_HISTORIES").map_or_else(
        |_| include_str!("../tests/fixtures/shared-lib_kyc-1-histories.json").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let cases: Vec<History> = serde_json::from_str(&text).unwrap();
    assert!(cases.len() > 250);
    cases
}

/// Reads the setting and writes down the warnings as the oracle does.
fn listening<'a>(
    setting: Option<&'a str>,
    warned: &'a mut Vec<String>,
) -> impl FnOnce() -> BTreeSet<&'static str> + 'a {
    move || {
        sources_in(setting, |name| {
            warned.push(format!(
                "payments.address_source_ignored|{name}|{}",
                ADDRESS_SOURCES.join(",")
            ));
        })
    }
}

#[test]
fn residence_and_nationalities_are_those_of_the_typescript() {
    let mut seen = 0;
    for (i, (setting, rows, answer, warnings)) in histories().into_iter().enumerate() {
        let Some(answer) = answer else { continue };
        let rows: Vec<IdentityRow> = rows.into_iter().map(row).collect();
        let mut warned = Vec::new();
        let residence = residence_from(&rows, listening(setting.as_deref(), &mut warned));
        assert_eq!(
            json!([nationalities_in(&rows), residence]),
            json!([answer[3], answer[4]]),
            "history {i}"
        );
        assert_eq!(warned, warnings, "history {i}");
        seen += 1;
    }
    assert!(seen > 100);
}

#[test]
fn every_history_gets_the_answer_of_the_typescript() {
    // 2026-10-16T03:00:00Z
    let now = DbTime::from_millis(1_792_119_600_000).unwrap();
    let person = Uuid::from_u128(1);
    for (i, (setting, rows, answer, warnings)) in histories().into_iter().enumerate() {
        let rows: Vec<IdentityRow> = rows.into_iter().map(row).collect();
        let mut warned = Vec::new();
        let sources = listening(setting.as_deref(), &mut warned);
        let got = identity_from_rows(person, &rows, now, sources);
        let got = got.map(|v| {
            let millis = |t: Option<DbTime>| t.map(DbTime::millis);
            json!([
                v.tier,
                v.full_name,
                v.nationality,
                v.nationalities,
                v.residence_country,
                millis(v.document_expires_at),
                millis(v.verified_at)
            ])
        });
        assert_eq!(got, answer, "history {i}");
        assert_eq!(warned, warnings, "history {i}");
    }
}

#[test]
fn names_on_documents_match_as_in_the_typescript() {
    let cases: Vec<(Value, String, String)> = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_kyc-1-names.json"
    ))
    .unwrap();
    assert!(cases.len() > 100);
    for (evidence, shown, answer) in &cases {
        // What the statement of `identity_mark_facts` picks out, checked against Postgres in the test below.
        let part = |name| {
            let input = evidence.get("decisionInput")?;
            input.get(name)?.as_str()
        };
        let got = name_on_document(
            part("surname").unwrap_or_default(),
            part("givenNames").unwrap_or_default(),
            shown,
        );
        assert_eq!(name_word(got), answer, "{evidence} {shown}");
    }
}

fn name_word(name: NameFact) -> &'static str {
    match name {
        NameFact::Match => "match",
        NameFact::Mismatch => "mismatch",
        NameFact::None => "none",
    }
}

#[test]
fn a_name_never_reaches_a_log() {
    let identity = VerifiedIdentity {
        profile_id: Uuid::nil(),
        tier: "B".to_owned(),
        full_name: Some("ANNA".to_owned()),
        nationality: Some("GBR".to_owned()),
        nationalities: vec!["GBR".to_owned()],
        residence_country: None,
        document_expires_at: None,
        verified_at: None,
    };
    assert_eq!(format!("{identity:?}"), "VerifiedIdentity { .. }");
}

#[derive(Deserialize)]
struct Filled {
    /// The statements the oracle filled its database with; the second takes the profiles, the third the rows.
    fill: [String; 3],
    profiles: Value,
    rows: Value,
    asks: Vec<(String, Value, Value)>,
}

/// `KYC_DB="$(fleetdb shared-lib_kyc-1)"`: a throwaway database with the site's tables. It is emptied, so one test at a time.
async fn filled() -> (MutexGuard<'static, ()>, Db, Vec<(String, Value, Value)>) {
    static TURN: Mutex<()> = Mutex::const_new(());
    let turn = TURN.lock().await;
    let url = std::env::var("KYC_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let filled: Filled =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_kyc-1-db.json")).unwrap();
    let db = Db::connect(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off))
        .await
        .unwrap();
    let [empty, profiles, rows] = filled.fill;
    let written: Result<(), DbError> = db
        .transaction(move |tx: &mut Tx<'_>| {
            Box::pin(async move {
                sqlx::query(AssertSqlSafe(empty)).execute(&mut **tx).await?;
                for (sql, values) in [(profiles, filled.profiles), (rows, filled.rows)] {
                    sqlx::query(AssertSqlSafe(sql))
                        .bind(values.to_string())
                        .execute(&mut **tx)
                        .await?;
                }
                Ok(())
            })
        })
        .await;
    written.unwrap();
    (turn, db, filled.asks)
}

fn time(v: &Value) -> Option<DbTime> {
    moment(v.as_i64())
}

fn person(v: &Value) -> Uuid {
    Uuid::parse_str(v.as_str().unwrap()).unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn linked_accounts_are_those_of_the_typescript() {
    let (_turn, db, asks) = filled().await;
    let mut seen = 0;
    for (_, ask, answer) in asks.iter().filter(|(what, ..)| what == "linked") {
        let got = sanctioned_profiles_sharing_identity(&db, person(ask))
            .await
            .unwrap();
        assert_eq!(json!(got), *answer, "{ask}");
        seen += 1;
    }
    assert!(seen > 50);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_readers_answer_as_the_typescript() {
    let (_turn, db, asks) = filled().await;
    let cfg = KycConfig {
        edition: Edition::Marketplace,
        address_sources: None,
        person_before_business: None,
    };
    let mut seen = [0; 3];
    for (what, ask, answer) in &asks {
        match what.as_str() {
            "read" => {
                let id = person(ask);
                let got = read_verified_identity(&db, &cfg, id).await.unwrap();
                let owner = crate::kyc_person_gate::owner_person_verified(&db, &cfg, Some(id));
                assert_eq!(owner.await.unwrap(), got.is_some(), "{ask}");
                let got = got.map(|v| {
                    assert_eq!(v.profile_id, id);
                    json!([
                        v.tier,
                        v.full_name,
                        v.nationality,
                        v.nationalities,
                        v.residence_country,
                        v.document_expires_at,
                        v.verified_at
                    ])
                });
                assert_eq!(json!(got), *answer, "{ask}");
                seen[0] += 1;
            }
            "ids" => {
                let everybody: Vec<Uuid> = asks
                    .iter()
                    .filter(|(what, ..)| what == "read")
                    .flat_map(|(_, ask, _)| [person(ask); 2])
                    .collect();
                let now = time(&ask[0]).unwrap();
                let got = verified_profile_ids(&db, &everybody, now, time(&ask[1])).await;
                let got: BTreeSet<Uuid> = got.unwrap().into_iter().collect();
                assert_eq!(json!(got), *answer, "{ask}");
                seen[1] += 1;
            }
            "marks" => {
                let now = time(&ask[0]).unwrap();
                let entries: Vec<(Uuid, String)> = serde_json::from_value(ask[1].clone()).unwrap();
                let entries: Vec<(Uuid, &str)> =
                    entries.iter().map(|(id, name)| (*id, &**name)).collect();
                let got = identity_mark_facts(&db, &entries, now).await.unwrap();
                let people = asks.iter().filter(|(what, ..)| what == "read");
                let list: Vec<Value> = people
                    .map(|(_, ask, _)| {
                        let facts = got[&person(ask)];
                        let status = format!("{:?}", facts.status).to_lowercase();
                        json!([status, facts.resubmitted, name_word(facts.name)])
                    })
                    .collect();
                assert_eq!(json!(list), *answer);
                assert_eq!(got.len(), list.len());
                seen[2] += 1;
            }
            _ => {}
        }
    }
    assert!(seen[0] > 50 && seen[1] == 9 && seen[2] == 1);

    // Rows that a transaction has written are seen inside it.
    let new = Uuid::from_u128(77);
    let inside: Result<IdentityMarkFacts, DbError> = db
        .transaction(move |tx: &mut Tx<'_>| Box::pin(async move {
            sqlx::query(r#"INSERT INTO "Profile" ("id", "unsubscribeToken", "updatedAt") VALUES ($1, 't', now())"#)
                .bind(new).execute(&mut **tx).await?;
            sqlx::query(r#"INSERT INTO "identity_verifications" ("id", "profileId", "tier", "method", "status", "subjectHash") VALUES ('n', $1, 'B', 'm', 'pending', 'n')"#)
                .bind(new).execute(&mut **tx).await?;
            let facts = identity_mark_facts(&mut **tx, &[(new, "x")], DbTime::now()).await?;
            Ok(facts[&new])
        }))
        .await;
    let inside = inside.unwrap();
    assert_eq!(
        (inside.status, inside.resubmitted, inside.name),
        (VerificationStatus::Pending, true, NameFact::None)
    );
}
