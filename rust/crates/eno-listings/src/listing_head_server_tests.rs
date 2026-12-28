#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Expected values are what the TypeScript answered (`w/gap-lib-2/oracle/x.ts`).

use eno_base::edition::{Edition, EditionConfig};
use eno_db::{DbConfig, RoleCheck, sqlx};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn row(title: &'static str, title_vi: Option<&'static str>) -> HeadRow<'static> {
    HeadRow {
        id: "l",
        seller_id: "s",
        price: 1.0,
        title,
        title_vi,
    }
}

#[test]
fn the_field_of_the_shown_title() {
    let both = row("A", Some("A"));
    assert_eq!(head_field(&both, "A", true), Some(HeadField::Title));
    let two = row("A", Some("B"));
    assert_eq!(head_field(&two, "B", true), Some(HeadField::TitleVi));
    assert_eq!(head_field(&two, "B", false), None);
    assert_eq!(head_field(&two, "a machine translation", true), None);
    assert_eq!(head_field(&row("A", None), "", true), None);
}

#[test]
fn the_start_as_type_script_cuts_it() {
    let cases = lines(include_str!("../tests/fixtures/gap-lib-2-starts.jsonl"));
    assert!(cases.len() > 700);
    for case in cases {
        let shown = case[0].as_str().unwrap();
        assert_eq!(head_start(shown), case[1].as_str().unwrap(), "{shown:?}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_read_as_type_script() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    // One seed at a time: the floor's test writes the same tables.
    let mut admin = PgConnection::connect(&url).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(2)")
        .execute(&mut admin)
        .await
        .unwrap();
    let seed = include_str!("../tests/fixtures/gap-lib-2-seed.sql");
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut admin)
        .await
        .unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut config = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    let scope = EditionScope::new(db.clone(), &config);
    let cases = lines(include_str!("../tests/fixtures/gap-lib-2-heads.jsonl"));
    let mut found = 0;
    for case in &cases {
        let l = HeadRow {
            id: case[0].as_str().unwrap(),
            seller_id: case[1].as_str().unwrap(),
            price: case[2].as_f64().unwrap(),
            title: case[3].as_str().unwrap(),
            title_vi: case[4].as_str(),
        };
        let shown = case[5].as_str().unwrap();
        let vi = case[6].as_bool().unwrap();
        let got = same_head_titles(&db, &scope, None, &l, shown, vi).await;
        found += usize::from(!got.is_empty());
        assert_eq!(serde_json::json!(got), case[7], "{case}");
    }
    assert!(cases.len() > 180 && found > 40, "{found}");

    // No desk resolves: the scope refuses, and the title stays as it was.
    config.hidden_desk_emails = vec!["nobody@example.test".to_owned()];
    let refusing = EditionScope::new(db.clone(), &config);
    let l = HeadRow {
        id: "none",
        seller_id: "shop",
        price: 5.0,
        title: "Twin",
        title_vi: None,
    };
    assert_eq!(
        same_head_titles(&db, &scope, None, &l, "Twin", false).await,
        ["Twin again"]
    );
    assert!(
        same_head_titles(&db, &refusing, None, &l, "Twin", false)
            .await
            .is_empty()
    );
}
