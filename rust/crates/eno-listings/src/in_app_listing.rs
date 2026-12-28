//! `src/lib/in-app-listing.ts`; unit `shared:lib#22`, note `shared-lib-22.md`.
//!
//! The home page shows only listings dealt on eno: no `affiliateUrl`, and no shop with a "Buy at" button.

use eno_base::eno_run_sellers::ENO_RUN_SELLER_IDS;

/// `IN_APP_ONLY` over the `Listing` table named `alias`, as one parenthesised predicate. `inAppOnly(where)` is
/// `(where) AND <this>`, so the caller parenthesises its own `where`. The predicate is never NULL, so `NOT <this>` is
/// its complement. `alias` is written into the SQL: a constant of the caller, never user text.
pub fn push_in_app_only(q: &mut sqlx::QueryBuilder<sqlx::Postgres>, alias: &'static str) {
    q.push("((");
    q.push(alias);
    q.push(r#"."affiliateUrl" IS NULL OR "#);
    q.push(alias);
    q.push(r#"."affiliateUrl" = '') AND "#);
    q.push(alias);
    q.push(r#"."sellerId" <> ALL("#);
    q.push_bind(ENO_RUN_SELLER_IDS.map(str::to_owned).to_vec());
    q.push("))");
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    /// Recorded by `w/shared-lib-22/oracle/db.ts`: the seller ids, the rows as SQL, and the ids Prisma answered for
    /// each filter.
    type Rec = (
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<String>,
    );

    fn recorded() -> Rec {
        let text = include_str!("../tests/fixtures/in-app-listing.json");
        let Ok(rec) = serde_json::from_str(text) else {
            unreachable!("bad fixture")
        };
        rec
    }

    #[test]
    fn seller_ids_are_the_type_scripts() {
        assert_eq!(recorded().0, ENO_RUN_SELLER_IDS);
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_predicate_picks_the_rows_prisma_picks() -> Result<(), sqlx::Error> {
        let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "ENO_TEST_DB must be the fleetdb URL"
        );
        let mut db = sqlx::PgConnection::connect(&url).await?;
        let (_, setup, inside, outside, own_or) = recorded();
        for sql in setup {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut db)
                .await?;
        }
        for (before, after, want) in [
            ("", "", inside),
            ("NOT ", "", outside),
            (r#"(l."id" = 'a01' OR l."id" = 'a21') AND "#, "", own_or),
        ] {
            let mut q = sqlx::QueryBuilder::new(r#"SELECT l."id" FROM "Listing" l WHERE "#);
            q.push(before);
            push_in_app_only(&mut q, "l");
            q.push(after);
            q.push(r#" ORDER BY l."id""#);
            let got: Vec<String> = q.build_query_scalar().fetch_all(&mut db).await?;
            assert_eq!(got, want, "{before:?}");
        }
        Ok(())
    }
}
