//! `src/lib/rum/page-loads.ts`; unit `gap-lib#3`, note `gap-lib-3.md`.
//!
//! Page loads by browsers that painted a page, for the admin's overview. Not the footer's "visits", which count every client that runs its
//! script. Phones apart, because the desktop share also carries headless runs.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::edition::Edition;
use eno_db::Db;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct PageLoads {
    pub phone: i32,
    pub other: i32,
}

/// `pageLoadsLastDays`: today and the `days - 1` days before it, Vietnam's days by the database's clock. `None` when it could not be read:
/// the tile says so. ⚠️ `rum_daily` has row security: a login with a grant but without a policy reads zeros here, not `None`.
pub async fn page_loads_last_days(db: &Db, days: i32) -> Option<PageLoads> {
    sqlx::query_as(
        "SELECT coalesce(sum(n) FILTER (WHERE dims LIKE '%.phone.%'), 0)::int AS phone,
                coalesce(sum(n) FILTER (WHERE dims NOT LIKE '%.phone.%'), 0)::int AS other
           FROM rum_daily
          WHERE family = 'fcp' AND edition = $1
            AND day >= (now() AT TIME ZONE 'Asia/Ho_Chi_Minh')::date - $2::int",
    )
    .bind(Edition::Marketplace.as_str())
    .bind(i64::from(days) - 1)
    .fetch_one(db)
    .await
    .inspect_err(|error| tracing::error!(%error, "[admin] rum_daily page loads read failed"))
    .ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::Value;
    use sqlx::{Connection, PgConnection};

    /// Recorded by `oracle/db.ts`: rows with their day as a distance from today, and what TypeScript answered on them.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn sums_as_typescript_on_the_same_rows() {
        let url = std::env::var("GAP_LIB_3_DB").unwrap();
        assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
        let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let mut sql = PgConnection::connect(&url).await.unwrap();
        let recorded = include_str!("../tests/fixtures/gap-lib-3-page-loads.jsonl");
        let mut seen = 0;
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            sqlx::query("DELETE FROM rum_daily")
                .execute(&mut sql)
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO rum_daily(day, edition, family, dims, bucket, n)
                 SELECT (now() AT TIME ZONE 'Asia/Ho_Chi_Minh')::date - (r->>0)::int, r->>1, r->>2, r->>3, (r->>4)::int, (r->>5)::bigint
                   FROM jsonb_array_elements($1::text::jsonb) AS a(r)",
            )
            .bind(case["rows"].to_string())
            .execute(&mut sql)
            .await
            .unwrap();
            for asked in case["asked"].as_array().unwrap() {
                let days = i32::try_from(asked[0].as_i64().unwrap()).unwrap();
                let ours = serde_json::to_value(page_loads_last_days(&db, days).await).unwrap();
                assert_eq!(ours, asked[1], "{days} days: {line}");
                seen += 1;
            }
        }
        assert!(seen > 100, "{seen}");
    }

    #[tokio::test]
    async fn a_database_that_is_away_is_none() {
        let away = DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap();
        let db = Db::open(&away).unwrap();
        assert_eq!(page_loads_last_days(&db, 7).await, None);
    }
}
