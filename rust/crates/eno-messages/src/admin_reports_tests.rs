//! `oracle/route.ts`, second half: the answers of TypeScript on equal rows.

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::{Map, Value, to_value};
use sqlx::{Connection, PgConnection, raw_sql};

use super::*;

const CASES: &str = include_str!("../tests/fixtures/area-admin-ai-review-1-context.jsonl");

#[derive(Deserialize)]
struct Head {
    seed: Vec<String>,
    targets: Vec<String>,
}

type Row = (
    String,
    Option<Uuid>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Uuid>,
);

#[derive(Deserialize)]
struct Case {
    reports: Vec<Row>,
    reporters: Map<String, Value>,
    convos: HashMap<String, String>,
    /// Which of [`Head::targets`].
    targets: HashMap<String, usize>,
    keys: Vec<String>,
}

fn raw(row: &Row) -> RawReport {
    let (id, reporter, listing, conversation, seller, target) = row.clone();
    RawReport {
        id,
        reporter_profile_id: reporter,
        listing_id: listing,
        conversation_id: conversation,
        target_seller_id: seller,
        target_profile_id: target,
    }
}

fn cases() -> (Head, Vec<Case>) {
    let mut lines = CASES.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
}

#[test]
fn the_keys_of_typescript() {
    let (_, cases) = cases();
    for case in &cases {
        for (row, key) in case.reports.iter().zip(&case.keys) {
            assert_eq!(&report_target_key(&raw(row)), key);
        }
    }
    assert!(cases.iter().map(|case| case.keys.len()).sum::<usize>() > 400);
}

#[test]
fn only_a_text_in_a_list_is_a_picture() {
    let first = |images| first_image(images);
    assert_eq!(first(r#"["a","b"]"#).as_deref(), Some("a"));
    for none in [
        "",
        "x",
        "[]",
        r#"[""]"#,
        "[null]",
        "[7]",
        r#"{"0":"a"}"#,
        r#""ab""#,
    ] {
        assert_eq!(first(none), None, "{none}");
    }
}

#[tokio::test]
async fn no_report_asks_no_question() {
    let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let db = Db::open(&nowhere.role_check(RoleCheck::Off)).unwrap();
    let context = report_context(&db, &[]).await.unwrap();
    assert!(context.reporter_by_id.is_empty() && context.convo_by_report_id.is_empty());
    // A report from a chat names its thread itself.
    let chat = RawReport {
        id: "r".to_owned(),
        conversation_id: Some("c".to_owned()),
        listing_id: Some("l".to_owned()),
        ..RawReport::default()
    };
    let linked = linked_conversations(&db, &[chat]).await.unwrap();
    assert_eq!(linked["r"], "c");
    let nobody = target_context(&db, &[RawReport::default()]).await.unwrap();
    assert_eq!(nobody[""], shop(TargetKind::Account, None, "Unknown"));
}

/// `AI_REVIEW_DB=$(W/bin/fleetdb area-admin-ai-review-1)`; shares the database with `ai_review_tests.rs`, so one after the other.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_context_of_typescript() {
    let url = std::env::var("AI_REVIEW_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway"
    );
    let (head, cases) = cases();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in &head.seed {
        raw_sql(sqlx::AssertSqlSafe(sql.clone()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    // As in `ai_review_tests.rs`: the login of `oracle/grants.toml`, if there is one.
    let login = std::env::var("AI_REVIEW_ROLE_DB").unwrap_or(url);
    let config = DbConfig::new(&login).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let told = |target: &usize| serde_json::from_str::<Value>(&head.targets[*target]).unwrap();
    for case in &cases {
        let reports: Vec<RawReport> = case.reports.iter().map(raw).collect();
        let context = report_context(&db, &reports).await.unwrap();
        assert_eq!(context.convo_by_report_id, case.convos);
        assert_eq!(context.reporter_by_id.len(), case.reporters.len());
        for (id, reporter) in &context.reporter_by_id {
            let expected = &case.reporters[&id.to_string()];
            assert_eq!(json::stringify(reporter).unwrap(), expected.to_string());
        }
        let targets = target_context(&db, &reports).await.unwrap();
        assert_eq!(targets.len(), case.targets.len());
        for (id, target) in &targets {
            let expected = told(&case.targets[id]);
            let got = json::parse(&json::stringify(target).unwrap()).unwrap();
            assert_eq!(got, json::as_javascript(expected), "{id}");
            assert!(to_value(target).is_ok());
        }
    }
}
