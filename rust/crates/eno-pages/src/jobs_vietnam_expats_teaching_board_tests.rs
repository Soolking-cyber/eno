//! Recorded by `w/gap-pages-2/oracle/db.ts`, which also makes the page's board out of this answer and finds today's board.
#![allow(clippy::unwrap_used)]

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use js_compat::json::stringify;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

#[test]
fn only_texts_of_an_object_are_sent() {
    let shown = |text| Value::Object(shown_attributes(Some(text)));
    for nothing in [
        "",
        "not json",
        "null",
        "[1]",
        r#""employer""#,
        r#"{"applyBy":5,"x":"y"}"#,
    ] {
        assert_eq!(shown(nothing), json!({}), "{nothing}");
    }
    assert_eq!(
        shown(r#"{"applyBy":"2026-12-31","x":1,"employer":"A","salaryText":null}"#),
        json!({ "employer": "A", "applyBy": "2026-12-31" })
    );
    assert!(shown_attributes(None).is_empty());
}

/// `GAP_PAGES_2_DB`: a database of `fleetdb`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_board_answers_as_typescript() {
    let url = std::env::var("GAP_PAGES_2_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut session = PgConnection::connect(&url).await.unwrap();
    let mut run = async |sql: String| {
        let done = sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut session)
            .await;
        done.unwrap();
    };
    let open = include_str!("../tests/fixtures/gap-pages-2-board-open.jsonl");
    let allow = include_str!("../tests/fixtures/gap-pages-2-board-allow.jsonl");
    for (cases, allowed) in [(open, ""), (allow, "shop@example.test,other@example.test")] {
        let config = EditionConfig::from_env(|key| {
            let value = match key {
                "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
                "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => "desk@example.test",
                "MARKETPLACE_ALLOWED_OWNER_EMAILS" => allowed,
                _ => return None,
            };
            Some(value.to_owned())
        });
        let edition = EditionScope::new(db.clone(), &config.unwrap());
        run(include_str!("../tests/fixtures/gap-pages-2-seed.sql").to_owned()).await;
        let mut n = 0;
        for case in cases.lines() {
            let case: Value = serde_json::from_str(case).unwrap();
            run(case[1].as_str().unwrap().to_owned()).await;
            let now = DbTime::from_millis(case[2].as_i64().unwrap()).unwrap();
            let board = teaching_jobs(&db, &edition, None, now).await.unwrap();
            let got: Value = serde_json::from_str(&stringify(&board).unwrap()).unwrap();
            let jobs = got["jobs"].as_array().unwrap();
            let want = &case[3];
            assert_eq!((&got["day"], &got["live"]), (&want["day"], &want["live"]));
            let first = want["first"].as_array().unwrap();
            let from = if case[1] == "" { 0 } else { 2 };
            for (got, want) in jobs.iter().skip(from).zip(first) {
                assert_eq!(got, want);
            }
            let ids: Value = jobs.iter().map(|job| job["id"].clone()).collect();
            assert_eq!(ids, want["ids"], "{}", case[1]);
            n += 1;
        }
        assert_eq!(n, 5);
    }
}
