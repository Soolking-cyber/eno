#![allow(clippy::unwrap_used)]

use eno_base::edition::{Edition, EditionConfig};
use eno_core::edition_scope::EditionScope;
use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const GUARD: &str = include_str!("../tests/fixtures/shared-lib-11-guard.jsonl");

/// `w/shared-lib-11/oracle/db.ts` recorded it.
#[derive(Deserialize)]
struct Case(
    String,
    String,
    String,
    String,
    f64,
    Vec<String>,
    Option<IndexMap<String, String>>,
    Option<String>,
    Option<(String, String)>,
);

impl Case {
    fn input(&self) -> DuplicateInput<'_> {
        DuplicateInput {
            seller_id: &self.0,
            category_id: &self.1,
            title: &self.2,
            search_text: &self.3,
            price: self.4,
            images: &self.5,
            attributes: self.6.as_ref(),
            exclude_id: self.7.as_deref(),
        }
    }
}

async fn put(admin: &mut PgConnection, table: &str, rows: &Value) {
    let first = rows[0].as_object().unwrap();
    let columns: Vec<String> = first.keys().map(|key| format!("\"{key}\"")).collect();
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

/// `DUPLICATE_GUARD_DB="$(fleetdb shared-lib-11)"`; the tables it uses are emptied. `DUPLICATE_GUARD_CASES` names the unpacked
/// `oracle/full/guard.jsonl.gz`, to run instead.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_duplicates_as_typescript() {
    let url = std::env::var("DUPLICATE_GUARD_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recording = std::env::var("DUPLICATE_GUARD_CASES").map_or_else(
        |_| GUARD.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = recording.lines();
    sqlx::raw_sql(r#"TRUNCATE "Listing", "Seller", "Profile", "Category" CASCADE"#)
        .execute(&mut admin)
        .await
        .unwrap();
    let people: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    for (table, rows) in people.as_object().unwrap() {
        put(&mut admin, table, rows).await;
    }
    let listings: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    put(&mut admin, "Listing", &listings).await;

    // The recording was made with this desk, which is the seller `desk`.
    let desk = vec!["desk@example.test".to_owned()];
    let edition = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: desk.clone(),
        allowed_emails: Vec::new(),
        visa_emails: desk.clone(),
        trip_emails: desk,
    };
    let desks = || DeskScope::new(EditionScope::new(db.clone(), &edition));
    let request = desks();
    let (mut cases, mut found) = (0, 0);
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        let got = find_duplicate_listing(&db, &request, case.input()).await;
        assert_eq!(got.map(|m| (m.id, m.title)), case.8, "{line}");
        cases += 1;
        found += usize::from(case.8.is_some());
    }
    assert!(cases > 90 && found > 20, "{found} of {cases}");
    eprintln!("{cases} cases compared, {found} duplicates");

    // The lookup of the seller fails: the full guard, which takes a price 10 % off for the same listing. The exact rule does not.
    sqlx::raw_sql(
        r#"INSERT INTO "Seller"(id, name) VALUES ('broken', 'n');
           INSERT INTO "Listing"(id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt")
             VALUES ('b', 'one two three', 'd', 100, 'x', 'x', '[]', 'goods', 'broken', now()),
                    ('p', 'one two three', 'd', 100, 'x', 'x', '[]', 'goods', 'partner', now())"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    let mut found_in_both = Vec::new();
    for (seller_id, id) in [("partner", None), ("broken", Some("b"))] {
        if seller_id == "broken" {
            sqlx::raw_sql(r#"ALTER TABLE "Seller" RENAME COLUMN "officialPartner" TO away"#)
                .execute(&mut admin)
                .await
                .unwrap();
        }
        let input = DuplicateInput {
            seller_id,
            category_id: "goods",
            title: "one two three",
            search_text: "",
            price: 110.0,
            images: &[],
            attributes: None,
            exclude_id: None,
        };
        let got = find_duplicate_listing(&db, &desks(), input).await;
        found_in_both.push((got.map(|m| m.id), id.map(str::to_owned)));
    }
    sqlx::raw_sql(r#"ALTER TABLE "Seller" RENAME COLUMN away TO "officialPartner""#)
        .execute(&mut admin)
        .await
        .unwrap();
    for (got, want) in found_in_both {
        assert_eq!(got, want);
    }
}

/// From the TypeScript's own tests, and what the recording cannot hold.
#[test]
fn facets() {
    let new = |fields: &[(&str, &str)]| -> IndexMap<String, String> {
        let own = |(k, v): &(&str, &str)| ((*k).to_owned(), (*v).to_owned());
        fields.iter().map(own).collect()
    };
    let stored = Some(r#"{"entry":"single","speed":"2D"}"#);
    let differs = |fields: &[(&str, &str)], stored| differs_by_facet(Some(&new(fields)), stored);
    assert!(differs(&[("entry", "single"), ("speed", "1H")], stored));
    assert!(!differs(&[("entry", "single"), ("speed", "2D")], stored));
    assert!(!differs(&[("colour", "red")], stored));
    assert!(!differs(&[("constructor", "x")], stored));
    assert!(!differs(&[("speed", "1H")], Some("{not json")));
    assert!(!differs(&[("speed", "1H")], None));
    assert!(!differs_by_facet(None, stored));
}

#[test]
fn a_real_as_typescript_reads_it() {
    // 19/20 as a `real` is 0.949999988.
    assert!(f64::from(0.95_f32) < TEXT_SAME);
    assert_eq!(score6(0.95), 0.95);
    assert_eq!(score6(0.0), 0.0);
    assert_eq!(score6(1.0), 1.0);
}
