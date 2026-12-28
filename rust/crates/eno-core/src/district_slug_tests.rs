#![allow(clippy::unwrap_used, clippy::panic)]

use std::cell::Cell;

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const SLUG: &str = include_str!("../tests/fixtures/shared-lib-11-slug.jsonl");
const ALLOWED: &str = include_str!("../tests/fixtures/shared-lib-11-slug-allowed.jsonl");

std::thread_local! {
    pub(super) static STOPPED: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The recording names the spellings of a match, not its filter, which `eno_base::district_match` tests.
pub(super) fn match_where(spellings: &[&str]) -> ListingWhere {
    ListingWhere::Is(Column::Id, Test::Equals(Scalar::Text(spellings.join("|"))))
}

#[test]
fn the_names_and_slugs_of_the_recording() {
    let rules: Value = serde_json::from_str(SLUG.lines().next().unwrap()).unwrap();
    for (name, slug) in rules["slugs"].as_object().unwrap() {
        assert_eq!(slugify(name), *slug, "{name:?}");
    }
    for (name, twin) in rules["twins"].as_object().unwrap() {
        assert_eq!(json!(prefixed_twin(name)), *twin, "{name:?}");
    }
    for (slug, longer) in rules["longer"].as_object().unwrap() {
        assert_eq!(json!(longer_spellings(slug)), *longer, "{slug:?}");
    }
}

/// Prisma's words for a filter, as far as this file uses them.
fn prisma(filter: &ListingWhere) -> Value {
    let all = |list: &[ListingWhere]| list.iter().map(prisma).collect::<Vec<_>>();
    match filter {
        ListingWhere::And(list) => json!({ "AND": all(list) }),
        ListingWhere::Or(list) => json!({ "OR": all(list) }),
        ListingWhere::Not(one) => json!({ "NOT": prisma(one) }),
        ListingWhere::Is(Column::Id, Test::Equals(Scalar::Text(text))) => json!({ "match": text }),
        ListingWhere::Is(Column::District, Test::Null) => json!({ "district": null }),
        ListingWhere::Is(
            Column::District,
            Test::Contains {
                text,
                any_case: false,
            },
        ) => json!({ "district": { "contains": text } }),
        ListingWhere::Is(Column::District, Test::In(names)) => {
            let text = |name: &Scalar| match name {
                Scalar::Text(name) => json!(name),
                other => panic!("{other:?}"),
            };
            json!({ "district": { "in": names.iter().map(text).collect::<Vec<_>>() } })
        }
        other => panic!("{other:?}"),
    }
}

async fn put(admin: &mut PgConnection, table: &str, rows: &Value) {
    let Some(first) = rows.get(0) else { return };
    let columns: Vec<String> = first
        .as_object()
        .unwrap()
        .keys()
        .map(|key| format!("\"{key}\""))
        .collect();
    let columns = columns.join(", ");
    let sql = format!(
        r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_recordset(NULL::"{table}", $1::jsonb)"#
    );
    sqlx::query(AssertSqlSafe(sql))
        .bind(rows.to_string())
        .execute(&mut *admin)
        .await
        .unwrap();
}

async fn run(admin: &mut PgConnection, sql: String) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(&mut *admin).await.unwrap();
}

async fn answer(directory: &DistrictDirectory, call: &str, arg: &str) -> Value {
    let filter = |found: Option<DistrictScope>| found.as_ref().map_or(Value::Null, prisma);
    let answer = match call {
        "all" => directory.all_names(None).await.map(|names| json!(*names)),
        "names" => directory.names_for_slug(None, arg).await.map(|v| json!(v)),
        "prefix" => {
            let target = directory.admin_prefix_target(None, arg).await;
            target.map(|v| json!(v))
        }
        "scope" => directory.scope(None, arg).await.map(filter),
        "search" => directory.search_scope(None, arg).await.map(filter),
        other => panic!("{other}"),
    };
    answer.unwrap_or_else(|error| match error {
        ScopeError::Desk(_) => json!({ "error": "desk" }),
        ScopeError::Db(_) => json!({ "error": "db" }),
    })
}

async fn check(db: &Db, admin: &mut PgConnection, recording: &str) -> usize {
    let mut lines = recording.lines();
    let rules: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let config = EditionConfig::from_env(|key| match key {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => Some("desk@example.test".to_owned()),
        "MARKETPLACE_ALLOWED_OWNER_EMAILS" => rules["allowed"].as_str().map(str::to_owned),
        _ => None,
    })
    .unwrap();
    let mut clock = Instant::now();
    let mut calls = 0;
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let empty = r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#;
        run(admin, empty.to_owned()).await;
        for (table, rows) in rules["people"].as_object().unwrap() {
            put(admin, table, rows).await;
        }
        let directory = DistrictDirectory::new(db.clone(), EditionScope::new(db.clone(), &config));
        STOPPED.set(Some(clock));
        for (number, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            if let Some(rows) = step["rows"].as_array() {
                run(admin, r#"TRUNCATE "Listing" CASCADE"#.to_owned()).await;
                let row = |(i, row): (usize, &Value)| {
                    json!({
                        "id": format!("l{i}"), "title": "t", "description": "d", "price": 1, "location": "x", "city": "x",
                        "images": "[]", "updatedAt": "2026-01-01", "district": row[0], "verified": row[1], "status": row[2],
                        "sellerId": row[3], "categoryId": row[4],
                    })
                };
                let rows: Value = rows.iter().enumerate().map(row).collect();
                put(admin, "Listing", &rows).await;
            } else if let Some(sql) = step["sql"].as_str() {
                run(admin, sql.to_owned()).await;
            } else if let Some(ms) = step["advance"].as_u64() {
                clock += Duration::from_millis(ms);
                STOPPED.set(Some(clock));
            } else {
                let (call, arg) = (step["call"].as_str().unwrap(), step["arg"].as_str());
                let got = answer(&directory, call, arg.unwrap_or_default()).await;
                let (name, want) = (&case["name"], &step["out"]);
                assert_eq!(got, *want, "{name}, step {number}: {call} {arg:?}");
                calls += 1;
            }
        }
    }
    calls
}

/// `DISTRICT_SLUG_DB="$(fleetdb shared-lib-11)"`; the tables it uses are emptied. `DISTRICT_SLUG_CASES` names the unpacked
/// `oracle/full/slug.jsonl.gz` or `slug-allowed.jsonl.gz`, to run instead.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_as_typescript() {
    let url = std::env::var("DISTRICT_SLUG_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let calls = match std::env::var("DISTRICT_SLUG_CASES") {
        Ok(path) => {
            let recording = std::fs::read_to_string(path).unwrap();
            check(&db, &mut admin, &recording).await
        }
        Err(_) => check(&db, &mut admin, SLUG).await + check(&db, &mut admin, ALLOWED).await,
    };
    assert!(calls > 300, "{calls}");
    eprintln!("{calls} calls compared");
}

/// What needs no database: the keys of the picker's list, and the quận of Hanoi and Da Nang.
#[test]
fn curated_scopes_as_in_typescript() {
    let mut checked = 0;
    for line in SLUG.lines().skip(1) {
        let case: Value = serde_json::from_str(line).unwrap();
        for step in case["steps"].as_array().unwrap() {
            let slug = trim(step["arg"].as_str().unwrap_or_default());
            if step["call"] == "scope"
                && let Some(scope) = curated_scope(slug)
            {
                assert_eq!(prisma(&scope), step["out"], "{slug}");
                checked += 1;
            }
        }
    }
    assert!(checked >= 24, "{checked}");
    assert_eq!(curated_scope("all"), None);
    assert_eq!(WORDS.former_quan.len(), 18);
    let curated = |quan: &String| district(quan).is_some();
    assert!(!WORDS.former_quan.iter().any(curated));
}
