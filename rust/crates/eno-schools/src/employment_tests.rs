//! `employment.ts` against TypeScript's answers. The statements run inside the worlds of `awards_tests.rs`.

#![allow(clippy::unwrap_used, clippy::panic)]

use eno_core::cx::Config;
use eno_db::{Db, DbError};
use serde_json::{Value, json};

use super::*;
use crate::testkit::{Differences, cases, fixtures, int, str_of};

/// Built while the test runs: no key-shaped text in the repository.
pub(crate) fn config() -> Config {
    let secret = format!("test-secret-for-school-proof-{}", "0123456789abcdef");
    Config::new([(SECRET.to_owned(), secret)])
}

/// One recorded step of the database half.
pub(crate) async fn step(
    db: &Db,
    config: &Config,
    reviews_need_proof: bool,
    what: &str,
    i: &Value,
) -> Value {
    let failed = json!({ "error": true });
    match what {
        "claim" => {
            let hash = str_of(&i[0]).to_owned();
            let profile: Uuid = str_of(&i[1]).parse().unwrap();
            let claim = db
                .transaction(move |tx| {
                    Box::pin(async move { claim_proof_key(tx, &hash, profile).await })
                })
                .await;
            claim.map_or(failed, |claim: Claim| json!(claim))
        }
        "sweep" => {
            let ids: Option<Vec<String>> = serde_json::from_value(i[1].clone()).unwrap();
            let now = DbTime::from_millis(int(&i[0])).unwrap();
            sweep(db, reviews_need_proof, now, ids.as_deref())
                .await
                .map_or(failed, |counts| json!(counts))
        }
        "may" => json!(key_may_match(db, config).await.unwrap()),
        "matches" => json!(key_matches(db, config).await.unwrap()),
        "forget" => {
            forget_proof_key_check();
            Value::Null
        }
        "row" => {
            let rows: Vec<(i32, String)> =
                sqlx::query_as(r#"select id, fingerprint from "SchoolProofKeyCheck" order by id"#)
                    .fetch_all(db)
                    .await
                    .map_err(DbError::from)
                    .unwrap();
            rows.into_iter()
                .map(|(id, fingerprint)| json!({ "id": id, "fingerprint": fingerprint }))
                .collect()
        }
        other => panic!("{other}"),
    }
}

#[test]
fn profiles_as_typescript() {
    let mut d = Differences::default();
    for case in cases(&fixtures!("linkedin-0", "linkedin-1", "linkedin-2")) {
        let got = json!(normalise_linked_in(str_of(&case[1])));
        d.check(&case[1], &got, &case[2]);
    }
    d.done();
}

#[test]
fn hashes_as_typescript() {
    let config = config();
    let mut d = Differences::default();
    for case in cases(&fixtures!("hmac")) {
        let got = proof_hash(&config, "linkedin", str_of(&case[1])).unwrap();
        d.check(&case[1], &json!(got), &case[2]);
    }
    d.done();
    assert!(proof_configured(&config));
    let short = Config::new([(SECRET.to_owned(), "x".repeat(31))]);
    assert!(!proof_configured(&short) && !proof_configured(&Config::default()));
    assert!(proof_hash(&short, "linkedin", "a").is_err());
}

#[test]
fn a_challenge_is_two_groups_of_four() {
    for _ in 0..200 {
        let code = new_challenge().unwrap();
        let (a, b) = code.split_once('-').unwrap();
        assert_eq!((a.len(), b.len()), (4, 4), "{code}");
        assert!(
            a.bytes().chain(b.bytes()).all(|c| ALPHABET.contains(&c)),
            "{code}"
        );
    }
}
