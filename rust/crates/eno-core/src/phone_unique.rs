//! `src/lib/phone-unique.ts`; unit `shared:lib#39`, note `shared-lib-39.md`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::Db;
use eno_db::DbError;
use uuid::Uuid;

/// Whether this number belongs to another account: to its profile or to a shop it owns. A shop without an owner does not count, whoever
/// confirms its number may claim it. `phone` in the stored form (`+84…`); an empty one belongs to nobody.
///
/// # Errors
/// Those of the database.
pub async fn phone_taken_by_other(db: &Db, phone: &str, me: Option<Uuid>) -> Result<bool, DbError> {
    if phone.is_empty() {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Profile" WHERE "phone" = $1 AND ($2::uuid IS NULL OR "id" <> $2))
               OR EXISTS (SELECT 1 FROM "Seller" WHERE "phone" = $1 AND "ownerId" IS NOT NULL AND ($2::uuid IS NULL OR "ownerId" <> $2))"#,
    )
    .bind(phone)
    .bind(me)
    .fetch_one(db)
    .await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_db::{DbConfig, RoleCheck};
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    use super::*;

    /// `SHARED_LIB_39_DB="$(fleetdb shared-lib-39)"`: a throwaway database with the site's tables. It is emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn answers_as_typescript() {
        let url = std::env::var("SHARED_LIB_39_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let mut lines = include_str!("../tests/fixtures/shared-lib-39-unique.jsonl").lines();
        let setup: Vec<String> = serde_json::from_str(lines.next().unwrap()).unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        for sql in setup {
            sqlx::raw_sql(AssertSqlSafe(sql))
                .execute(&mut admin)
                .await
                .unwrap();
        }
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut count = 0;
        for line in lines {
            let (phone, me, want): (String, Option<Uuid>, bool) =
                serde_json::from_str(line).unwrap();
            let got = phone_taken_by_other(&db, &phone, me).await.unwrap();
            assert_eq!(got, want, "{line}");
            count += 1;
        }
        assert!(count > 30, "{count}");
    }
}
