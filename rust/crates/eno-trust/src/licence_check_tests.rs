//! The rows and answers of this file are compared in `listing_tombstone_tests.rs`, with those of its neighbour.
#![allow(clippy::unwrap_used)]

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};

use super::*;

/// No ids, no question: nothing listens at this address.
#[tokio::test]
async fn nothing_is_asked_for_no_ids() {
    let url = "postgresql://nobody@127.0.0.1:9/none";
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let edition = EditionConfig::from_env(|_| Some("marketplace".to_owned()));
    let scope = EditionScope::new(db.clone(), &edition.unwrap());
    for ids in [vec![], vec![String::new(), String::new()]] {
        let blocked = licence_blocked_ids(&db, &scope, &ids, None).await.unwrap();
        assert!(blocked.is_empty());
    }
    let ids = ["L1".to_owned()];
    assert!(
        licence_blocked_ids(&db, &scope, &ids, None).await.is_err(),
        "a real id is a question"
    );
}

/// The reason why the grandfather is not ported. The day it fails, port `grandfatherIdentity` and the refusal that goes with it.
#[test]
fn the_grandfathered_seller_is_on_the_whitelist() {
    let seller = "b6b7b817-6af9-4d37-a762-cf54f6ec74e6";
    assert!(crate::licence_whitelist::is_licence_whitelisted(
        Some(seller),
        Some("visa-legal")
    ));
}

#[test]
fn the_error_the_job_looks_for() {
    assert_eq!(
        LicenceError::DeskUnresolved.to_string(),
        "licence sweep: desk unresolved"
    );
}
