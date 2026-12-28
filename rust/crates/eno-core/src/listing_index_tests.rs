//! `reindexListing` ran on the same rows with a stand-in for the index (`w/shared-lib-26/oracle/db.ts`).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use js_compat::json::{parse, stringify};
use serde_json::{Value, json};

use super::*;
use crate::cx::Config;

fn cx(url: &str, settings: &[(&str, &str)]) -> Cx {
    let settings = settings
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        // It reaches one address, and nobody listens there.
        fetch: Fetch::inside(HangUp::Fails, &["http://127.0.0.1:1"]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn what_the_index_should_hold() {
    let url = std::env::var("SHARED_LIB_26_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let file: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-26-index-db.json"
    ))
    .unwrap();
    for sql in file["seed"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    const EDITION: (&str, &str) = ("NEXT_PUBLIC_ENO_EDITION", "marketplace");
    let mut seen = 0;
    for case in file["cases"].as_array().unwrap() {
        let (desk, id) = (case[0].as_str().unwrap(), case[1].as_str().unwrap());
        if desk == "remove" {
            continue;
        }
        // An address that no profile has: the desk cannot be found.
        let desk = if desk.is_empty() {
            "nobody@example.test"
        } else {
            desk
        };
        let cx = cx(&url, &[EDITION, ("HIDDEN_DESK_OWNER_EMAILS", desk)]);
        let got = match document(&cx, id).await.unwrap() {
            Some(doc) => json!([["upsert", parse(&stringify(&doc).unwrap()).unwrap()]]),
            None => json!([["delete", id]]),
        };
        assert_eq!(got, case[2], "{case}");
        seen += 1;
    }
    assert_eq!(seen, 18);
    // Without an edition the desk cannot be found either.
    assert_eq!(document(&cx(&url, &[]), "full").await.unwrap(), None);
}

/// With settings the service is asked and does not answer; the caller never learns of it.
#[tokio::test]
async fn nothing_fails() {
    let nowhere = "postgresql://nobody@127.0.0.1:1/none";
    let on = [
        ("GOOGLE_VERTEX_PROJECT", "p"),
        ("GOOGLE_VERTEX_CREDENTIALS", "{}"),
        ("VERTEX_SEARCH_DATASTORE_ID", "d"),
    ];
    for settings in [&on[..], &[]] {
        let cx = cx(nowhere, settings);
        reindex_listing(&cx, "x").await;
        remove_from_index(&cx, "x").await;
    }
}
