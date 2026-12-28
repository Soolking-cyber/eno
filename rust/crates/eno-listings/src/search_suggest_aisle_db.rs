//! `src/app/api/search/suggest/aisle-db.ts`; unit `area:search#1`, note `area-search-1.md`.
//!
//! TypeScript has a client of two connections for the aisle count. Here there is one pool (decision 42): at most two counts run at
//! once, taken without waiting, each in a transaction with `SET LOCAL statement_timeout`.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::listing_where::ListingWhere;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError, TxOptions};

use crate::search_suggest_suggest_entities::ScopeGroup;

/// The count's server-side budget, and how long it waits for a connection.
pub const SCOPE_BUDGET_MS: u64 = 600;
/// Aisle counts running at once per process.
pub const SCOPE_MAX_IN_FLIGHT: usize = 2;

/// Postgres cancelled the statement for its `statement_timeout` (SQLSTATE 57014).
#[must_use]
pub fn is_statement_timeout(error: &DbError) -> bool {
    error.sqlstate().as_deref() == Some("57014")
}

/// The live matches of `filter` by category and aisle, the named aisles with the most rows first.
///
/// # Errors
/// The database fails, the budget's end included ([`is_statement_timeout`]).
pub async fn count_aisles(db: &Db, filter: ListingWhere) -> Result<Vec<ScopeGroup>, DbError> {
    let options = TxOptions {
        wait: Duration::from_millis(SCOPE_BUDGET_MS),
        ..TxOptions::default()
    };
    db.transaction_with(options, move |tx| {
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "SET LOCAL statement_timeout = {SCOPE_BUDGET_MS}"
            )))
            .execute(&mut **tx)
            .await?;
            let mut q = QueryBuilder::<Postgres>::new(
                r#"SELECT l."categoryId", l."subcategorySlug", count(*) FROM "Listing" l WHERE "#,
            );
            filter.push_sql(&mut q, "l");
            q.push(
                r#" GROUP BY l."categoryId", l."subcategorySlug" ORDER BY count(l."subcategorySlug") DESC, l."categoryId", l."subcategorySlug""#,
            );
            let rows: Vec<(String, Option<String>, i64)> =
                q.build_query_as().fetch_all(&mut **tx).await?;
            Ok(rows
                .into_iter()
                .map(|(category_id, subcategory_slug, count)| ScopeGroup {
                    category_id,
                    subcategory_slug,
                    count,
                })
                .collect())
        })
    })
    .await
}
