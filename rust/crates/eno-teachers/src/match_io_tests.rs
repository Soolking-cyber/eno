//! Expected values from `oracle/io.ts`: the TypeScript file, and its job filter in Prisma on a throwaway database.
#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use serde_json::Value;

use super::*;

fn recorded() -> Value {
    let text = include_str!("../tests/fixtures/shared-lib_teachers-4-io.json");
    serde_json::from_str(text).unwrap()
}

#[test]
fn every_province_and_consent_as_typescript() {
    let recorded = recorded();
    assert_eq!(recorded["promptVersion"], JUDGE_PROMPT_VERSION);
    assert_eq!(recorded["minScore"], MATCH_MIN_SCORE);
    let mut found = 0;
    for case in recorded["provinces"].as_array().unwrap() {
        let slug = province_to_city_slug(case[0].as_str());
        assert_eq!(slug, case[1].as_str(), "{case}");
        found += usize::from(slug.is_some());
    }
    assert_eq!(found, 10);
    let consents = recorded["consent"].as_array().unwrap();
    assert_eq!(consents.len(), 14);
    for case in consents {
        let consented = email_consented(case[0].as_bool().unwrap(), case[1].as_str());
        assert_eq!(consented, case[2], "{case}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_teaching_jobs_as_prisma() {
    let url = std::env::var("TEACHERS_4_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut db = PgConnection::connect(&url).await.unwrap();
    let jobs = &recorded()["jobs"];
    for sql in jobs["rows"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut db).await.unwrap();
    }
    let all: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM public."Listing""#)
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(jobs["of"], all);
    let found: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
        r#"SELECT l.id FROM public."Listing" l JOIN public."Category" c ON c.id = l."categoryId" WHERE {TEACHING_JOB_SQL} ORDER BY l.id"#
    )))
    .fetch_all(&mut db)
    .await
    .unwrap();
    assert_eq!(jobs["found"], Value::from(found));
}
