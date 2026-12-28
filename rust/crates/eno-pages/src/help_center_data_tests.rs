#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Expected values are what the TypeScript answered (`w/gap-lib-2/oracle/x.ts`), recorded in 2026.

use eno_base::{
    edition::{Edition, EditionConfig},
    support_thread::FOREIGN_SUPPORT_SELLER_ID,
};
use eno_db::{DbConfig, RoleCheck, sqlx};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const BASE: Option<&str> = Some("https://sb.example.test");
const YEAR: i32 = 2026;

fn author(tier: &str, resident_since: Option<i32>, answers: i32) -> Author {
    Author {
        id: Uuid::nil(),
        display_name: Some(String::new()),
        avatar_url: None,
        avatar_color: "#000".to_owned(),
        trust_score: 1,
        trust_tier: tier.to_owned(),
        seller: None,
        forum_profile: Some(AuthorForumProfile {
            resident_since,
            reputation: 0,
            helpful_answer_count: answers,
        }),
    }
}

#[test]
fn badges_and_names() {
    let of = |a: Author| author_json(Some(a), Some(String::new()), None, YEAR);
    assert_eq!(
        of(author("trusted", Some(2000), 5)).badge,
        Some(Badge::TopHelper)
    );
    assert_eq!(
        of(author("trusted", Some(2000), 4)).badge,
        Some(Badge::TrustedMember)
    );
    assert_eq!(
        of(author("standard", Some(2024), 0)).badge,
        Some(Badge::EstablishedExpat)
    );
    assert_eq!(of(author("standard", Some(2025), 0)).badge, None);
    assert_eq!(of(author("standard", Some(0), 0)).badge, None);
    assert_eq!(of(author("standard", None, 0)).name, "eno member");
    let gone = author_json(None, Some(String::new()), Some(String::new()), YEAR);
    assert_eq!((gone.name.as_str(), gone.role), ("Former member", None));
    assert_eq!(media_url(None, "a"), None);
    assert_eq!(media_url(Some(""), "a"), None);
}

fn scope(db: &Db) -> EditionScope {
    let config = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: Vec::new(),
        allowed_emails: Vec::new(),
        visa_emails: Vec::new(),
        trip_emails: Vec::new(),
    };
    EditionScope::new(db.clone(), &config)
}

async fn reviews_now(db: &Db) -> Value {
    match load_help_center(db, &scope(db), None, None, BASE, YEAR).await {
        Ok(data) => json!(data.reviews),
        Err(_) => json!("error"),
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_read_as_type_script() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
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

    let recorded = [
        include_str!("../tests/fixtures/gap-lib-2-help-1.jsonl"),
        include_str!("../tests/fixtures/gap-lib-2-help-2.jsonl"),
        include_str!("../tests/fixtures/gap-lib-2-help-3.jsonl"),
        include_str!("../tests/fixtures/gap-lib-2-help-4.jsonl"),
    ];
    let viewer = |value: &Value| value.as_str().map(|id| Uuid::parse_str(id).unwrap());
    let mut checked = 0;
    let mut fallbacks = Vec::new();
    for line in recorded.iter().flat_map(|text| text.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let (got, want) = match case[0].as_str().unwrap() {
            "center" => {
                let data =
                    load_help_center(&db, &scope(&db), None, viewer(&case[1]), BASE, YEAR).await;
                (json!(data.unwrap()), &case[2])
            }
            "thread" => {
                let id = case[2].as_str().unwrap();
                let got = match load_help_thread(&db, id, viewer(&case[1]), BASE, YEAR).await {
                    Ok(thread) => json!(thread),
                    Err(_) => json!("error"),
                };
                (got, &case[3])
            }
            "related" => {
                let [community, exclude] = [1, 2].map(|i| case[i].as_str().unwrap());
                let take = case[3].as_i64().unwrap();
                let rows = load_related_help(&db, community, exclude, take)
                    .await
                    .unwrap();
                let rows: Vec<Value> = rows
                    .into_iter()
                    .map(|(id, title)| json!({ "id": id, "title": title }))
                    .collect();
                (json!(rows), &case[4])
            }
            _ => {
                fallbacks.push(case);
                continue;
            }
        };
        assert_eq!(&got, want, "{} {} {}", case[0], case[1], case[2]);
        checked += 1;
    }
    assert!(checked > 35, "{checked}");

    // The column gone, then a column that cannot be read: the second changes what the rows are verified by.
    let ddl = |sql: &'static str| sqlx::raw_sql(sql);
    ddl(r#"ALTER TABLE "Review" RENAME COLUMN basis TO basis_kept"#)
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(fallbacks[0][1], "missing");
    assert_eq!(reviews_now(&db).await, fallbacks[0][2]);
    ddl(r#"ALTER TABLE "Review" ADD COLUMN basis int DEFAULT 7"#)
        .execute(&mut admin)
        .await
        .unwrap();
    let broken = reviews_now(&db).await;
    ddl(r#"ALTER TABLE "Review" DROP COLUMN basis; ALTER TABLE "Review" RENAME COLUMN basis_kept TO basis"#)
        .execute(&mut admin)
        .await
        .unwrap();
    assert_eq!(fallbacks[1][1], "broken");
    assert_eq!(broken, fallbacks[1][2]);

    // The newest reviews of two storefronts alike, one of them not shown on this site.
    for (id, seller) in [
        ("shown", "plain-shop"),
        ("not-shown", FOREIGN_SUPPORT_SELLER_ID),
    ] {
        sqlx::query(r#"INSERT INTO "Seller" (id, name) VALUES ($1, 'n')"#)
            .bind(seller)
            .execute(&mut admin)
            .await
            .unwrap();
        sqlx::query(r#"INSERT INTO "Review" (id, "sellerId", author, rating, text, "createdAt") VALUES ($1, $2, 'a', 5, 't', '2027-01-01')"#)
            .bind(id)
            .bind(seller)
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let ids: Vec<String> = load_help_center(&db, &scope(&db), None, None, BASE, YEAR)
        .await
        .unwrap()
        .reviews
        .into_iter()
        .map(|review| review.id)
        .collect();
    assert_eq!(ids[0], "shown");
    assert!(ids.len() > 1 && !ids.iter().any(|id| id == "not-shown"));

    // More answers and comments than one read takes: 120 and 200, and which ones.
    sqlx::raw_sql(include_str!("../tests/fixtures/gap-lib-2-limits.sql"))
        .execute(&mut admin)
        .await
        .unwrap();
    let limits: Vec<Value> = include_str!("../tests/fixtures/gap-lib-2-limits.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let answers = load_help_center(&db, &scope(&db), None, None, BASE, YEAR)
        .await
        .unwrap()
        .answers;
    let answers: Vec<String> = answers.into_iter().map(|post| post.id).collect();
    assert_eq!(answers.len(), 120);
    assert_eq!(json!(["answers", answers]), limits[0]);
    let thread = load_help_thread(&db, "n0", None, BASE, YEAR).await.unwrap();
    let comments: Vec<String> = thread.unwrap().comments.into_iter().map(|c| c.id).collect();
    assert_eq!(comments.len(), 200);
    assert_eq!(json!(["comments", comments]), limits[1]);
}
