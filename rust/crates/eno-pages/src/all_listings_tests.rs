//! Expected values are TypeScript's: `w/gap-lib-1/oracle/pure.ts` and `db.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::{DbConfig, RoleCheck};
use js_compat::json::stringify;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

#[test]
fn page_numbers_as_type_script() {
    let mut n = 0;
    for line in include_str!("../tests/fixtures/gap-lib-1-all-pure.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        match c[0].as_str().unwrap() {
            "parse" => assert_eq!(
                parse_all_listings_page(c[1].as_str().unwrap()),
                c[2].as_i64(),
                "{c}"
            ),
            "count" => assert_eq!(
                all_listings_page_count(c[1].as_i64().unwrap()),
                c[2].as_i64().unwrap(),
                "{c}"
            ),
            "href" => assert_eq!(
                all_listings_href(c[1].as_i64().unwrap()),
                c[2].as_str().unwrap(),
                "{c}"
            ),
            other => panic!("{other}"),
        }
        n += 1;
    }
    assert!(n > 50, "{n}");
}

/// The submitted-listing filter is another unit's: here a plain predicate, the one the recording gave TypeScript in its place.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_page_holds_what_prisma_reads() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/gap-lib-1-seed.sql");
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut admin)
        .await
        .unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut pages = 0;
    for line in include_str!("../tests/fixtures/gap-lib-1-all.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let number = c[1].as_i64().unwrap();
        let got = page_of(
            &db,
            |q| {
                q.push(r#"(l.verified AND l.status = 'active' AND l."affiliateUrl" IS NULL)"#);
            },
            number,
        )
        .await
        .unwrap();
        let shown = if number == 2 { 40 } else { 3 };
        let first = &got.rows[..got.rows.len().min(shown)];
        let answer = json!([
            "all",
            number,
            got.total,
            got.pages,
            got.rows.len(),
            serde_json::from_str::<Value>(&stringify(first).unwrap()).unwrap(),
            got.rows.last().map(|r| r.id.clone()),
        ]);
        assert_eq!(answer, c);
        pages += 1;
    }
    assert_eq!(pages, 4);
}

/// A route can await the page. Never run: it has to compile.
#[allow(dead_code)]
fn a_page_can_be_sent_between_threads(db: &Db, scope: &eno_core::edition_scope::EditionScope) {
    fn send<T: Send>(_: T) {}
    send(all_listings_page(db, scope, 1));
}
