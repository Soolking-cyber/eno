//! Beside `atom_feed.rs`. The expected values are TypeScript's (`w/area-page-feed_xml-1/oracle/pure.ts` and `db.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::Value;

use super::*;

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn time(value: &Value) -> DbTime {
    let at = time::OffsetDateTime::parse(
        value.as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    );
    DbTime::from(at.unwrap())
}

fn row(value: &Value) -> AtomFeedRow {
    AtomFeedRow {
        id: text(&value["id"]),
        title: text(&value["title"]),
        description: value["description"].as_str().map(str::to_owned),
        posted_at: time(&value["postedAt"]),
        created_at: time(&value["createdAt"]),
        listing_type: value["listingType"].as_str().map(str::to_owned),
        category_slug: text(&value["category"]["slug"]),
        category_name: text(&value["category"]["name"]),
    }
}

#[test]
fn answers_as_the_typescript() {
    let recorded = include_str!("../tests/fixtures/area-page-feed_xml-1-pure.jsonl");
    let mut cases = 0;
    // Not `lines()`: a case holds U+2028 as it is.
    for line in recorded.split('\n').filter(|line| !line.is_empty()) {
        let (function, args, expected): (String, Vec<Value>, Value) =
            serde_json::from_str(line).unwrap();
        let answer = match function.as_str() {
            "xml" => Value::from(xml_text(args[0].as_str().unwrap())),
            "sum" => Value::from(summary_of(args[0].as_str())),
            "feed" => {
                let rows: Vec<AtomFeedRow> = args[0].as_array().unwrap().iter().map(row).collect();
                let origin = args[1].as_str().unwrap();
                let now = args[2].as_i64().unwrap();
                atom_feed_xml(&rows, origin, now).map_or(Value::Null, Value::from)
            }
            other => panic!("{other}"),
        };
        assert_eq!(answer, expected, "{line}");
        cases += 1;
    }
    assert!(cases > 500, "{cases}");
}

/// `ENO_TEST_DB="$(fleetdb area-page-feed_xml-1)"`: a throwaway database, which is emptied. The public set is another unit's;
/// here and in the recording it is `verified` and `active`. The read runs with the rights of `oracle/grants.toml` and no
/// more; `role.mjs --apply` made the login.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_and_document_as_typescript() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/area-page-feed_xml-1-seed.sql");
    for statement in seed.split('\n').filter(|line| !line.is_empty()) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(statement.to_owned()))
            .execute(&pool)
            .await
            .unwrap();
    }
    let login = url.replacen("//postgres@", "//eno_rust_feed_xml@", 1);
    let db = Db::open(&eno_db::DbConfig::new(&login).unwrap()).unwrap();
    let rows = newest(&db, |sql| {
        sql.push("l.verified AND l.status = 'active'");
    })
    .await
    .unwrap();
    assert_eq!(rows.len(), 50);
    let expected = include_str!("../tests/fixtures/area-page-feed_xml-1-db.xml");
    assert_eq!(atom_feed_xml(&rows, "https://eno.vn", 0).unwrap(), expected);
}
