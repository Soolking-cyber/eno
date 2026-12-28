//! `src/lib/ios-hide-visa-server.ts`; unit `shared:lib#23`, note `shared-lib-23.md`.

use eno_base::taxonomy::is_visa_product_slot;
use eno_db::{Db, DbError};
use uuid::Uuid;

use crate::cx::Config;
use crate::thread_kind::{ThreadKind, thread_kind};

/// Whether this conversation is an e-Visa application thread. A failed read is an error, never "no": callers refuse a write on it.
/// The last step is [`thread_kind`], which answers "listing" when its own lookups fail, as in TypeScript.
pub async fn is_evisa_thread(
    db: &Db,
    config: &Config,
    conversation_id: &str,
) -> Result<bool, DbError> {
    let found =
        sqlx::query_as::<_, (Option<Uuid>, Option<String>, Option<String>, Option<String>)>(
            r#"SELECT c."visaApplicationId", l.id, l."subcategorySlug", cat.slug
             FROM "Conversation" c
             LEFT JOIN "Listing" l ON l.id = c."listingId"
             LEFT JOIN "Category" cat ON cat.id = l."categoryId"
            WHERE c.id = $1"#,
        )
        .bind(conversation_id)
        .fetch_optional(db)
        .await?;
    let Some((application, listing, subcategory, category)) = found else {
        return Ok(false);
    };
    if application.is_some() {
        return Ok(true);
    }
    let Some(listing) = listing else {
        return Ok(false);
    };
    // `isEVisaProductListing` is this slot test and nothing else.
    if category.is_some_and(|c| is_visa_product_slot(&c, subcategory.as_deref())) {
        return Ok(true);
    }
    Ok(thread_kind(db, config, Some(&listing)).await == ThreadKind::Visa)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use eno_db::{DbConfig, RoleCheck};
    use serde::Deserialize;
    use sqlx::{Connection, PgConnection};

    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        state: Vec<String>,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        id: String,
        /// TypeScript's answer with both thread services off; `null` where it threw.
        answer: Option<bool>,
        /// The same with `VISA_THREADS_ENABLED=true` and the desk's address of this fixture.
        with_visa: Option<bool>,
        /// Whether TypeScript reaches `threadKind` for it.
        asks_kind: bool,
    }

    async fn check(asks_kind: bool) {
        let url = std::env::var("EVISA_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let fixture: Fixture =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-23-evisa.json"))
                .unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let empty = r#"TRUNCATE "Profile", "Seller", "Category" CASCADE"#.to_owned();
        for sql in std::iter::once(empty).chain(fixture.state) {
            let sql = sqlx::AssertSqlSafe(sql);
            sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
        }
        let login = std::env::var("EVISA_ROLE_DB").unwrap_or(url);
        assert!(
            login.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&login).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let settings = |visa: &str| {
            Config::new([
                ("VISA_THREADS_ENABLED".to_owned(), visa.to_owned()),
                (
                    "VISA_SHOP_OWNER_EMAIL".to_owned(),
                    "desk@example.test".to_owned(),
                ),
            ])
        };
        let (off, on) = (settings("false"), settings("true"));
        let mut count = 0;
        for case in fixture.cases.iter().filter(|c| c.asks_kind == asks_kind) {
            let answer = is_evisa_thread(&db, &off, &case.id).await.unwrap();
            assert_eq!(Some(answer), case.answer, "{:?}", case.id);
            let answer = is_evisa_thread(&db, &on, &case.id).await.unwrap();
            assert_eq!(Some(answer), case.with_visa, "{:?} with visa on", case.id);
            count += 1;
        }
        assert!(count > 0);
    }

    /// `EVISA_DB="$(fleetdb shared-lib-23)"`, run with `--test-threads=1`: each test empties and fills the tables. `EVISA_ROLE_DB`: the same
    /// database for a login with the rights of `oracle/grants.patch` only, which then asks instead of the owner.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_answers_as_typescript() {
        check(false).await;
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_kind_of_an_ordinary_listing_answers() {
        check(true).await;
    }
}
