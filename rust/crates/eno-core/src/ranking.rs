//! `src/lib/ranking.ts`; unit `shared:lib#44`, note `shared-lib-44.md`.
//!
//! Writes `Listing.rankScore` anew and nothing else: a new score is no edit, so `updatedAt` stays. The first three log a failure and go on,
//! as in TypeScript: a stale score is put right by the nightly sweep.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::log::{ErrorInfo, log_error};
use eno_base::rank_score_expr;
use eno_db::{Db, DbError};
use serde_json::{Map, Value};
use sqlx::postgres::PgQueryResult;

/// Rows the sweep writes in one statement, so that another write waits for one batch at most.
const SWEEP_BATCH: usize = 500;

macro_rules! set_rank_score {
    ($rest:literal) => {
        // updatedAt: a new score is not an edit of the listing.
        concat!(
            r#"UPDATE "Listing" SET "rankScore" = "#,
            rank_score_expr!(),
            " ",
            $rest
        )
    };
}

#[derive(Debug, thiserror::Error)]
pub enum SweepError {
    /// The live rows could not be read: nothing was written.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The other batches are saved.
    #[error("rank sweep: {failed} of {batches} batches failed ({touched} rows re-scored)")]
    Batches {
        failed: usize,
        batches: usize,
        touched: u64,
        #[source]
        first: DbError,
    },
    /// The service is stopping. What was written is saved; the rest keeps its score until the next sweep.
    #[error("rank sweep: stopped after {done} of {batches} batches ({touched} rows re-scored)")]
    Stopped {
        done: usize,
        batches: usize,
        touched: u64,
    },
}

/// One listing, whatever its status.
pub async fn recompute_rank_score_for_listing(db: &Db, id: &str) {
    let done = sqlx::query(set_rank_score!(r#"WHERE "id" = $1"#))
        .bind(id)
        .execute(db.one_write())
        .await;
    log_failure(done, "ranking.recompute");
}

/// Those of `ids` that are active and, if a seller is named, belong to that seller. An empty `seller_id` names nobody.
pub async fn recompute_rank_score_for_listings(db: &Db, ids: &[String], seller_id: Option<&str>) {
    if ids.is_empty() {
        return;
    }
    let done = sqlx::query(set_rank_score!(
        r#"WHERE "id" = ANY($1) AND "status" = 'active' AND ($2::text IS NULL OR "sellerId" = $2)"#
    ))
    .bind(ids)
    .bind(seller_id.filter(|id| !id.is_empty()))
    .execute(db.one_write())
    .await;
    log_failure(done, "ranking.recomputeForListings");
}

/// All active listings of a seller whose trust has changed.
pub async fn recompute_rank_score_for_seller(db: &Db, seller_id: &str) {
    let done = sqlx::query(set_rank_score!(
        r#"WHERE "sellerId" = $1 AND "status" = 'active'"#
    ))
    .bind(seller_id)
    .execute(db.one_write())
    .await;
    log_failure(done, "ranking.recomputeForSeller");
}

/// The nightly sweep over every live listing; answers how many rows it wrote. A batch that fails does not stop the others.
pub async fn recompute_rank_score_all_active(db: &Db) -> Result<u64, SweepError> {
    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT "id" FROM "Listing" WHERE "verified" = true AND "status" = 'active' ORDER BY "id""#,
    )
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    let batches = ids.len().div_ceil(SWEEP_BATCH);
    let (mut touched, mut failed, mut first) = (0, 0, None);
    for (done, batch) in ids.chunks(SWEEP_BATCH).enumerate() {
        if db.is_stopping() {
            return Err(SweepError::Stopped {
                done,
                batches,
                touched,
            });
        }
        let written = sqlx::query(set_rank_score!(
            r#"WHERE "id" = ANY($1) AND "verified" = true AND "status" = 'active'"#
        ))
        .bind(batch)
        .execute(db.one_write())
        .await;
        match written {
            Ok(rows) => touched += rows.rows_affected(),
            Err(error) => {
                failed += 1;
                first.get_or_insert(DbError::from(error));
            }
        }
    }
    match first {
        None => Ok(touched),
        Some(first) => Err(SweepError::Batches {
            failed,
            batches,
            touched,
            first,
        }),
    }
}

fn log_failure(done: Result<PgQueryResult, sqlx::Error>, op: &str) {
    if let Err(error) = done {
        let error = ErrorInfo {
            name: None,
            message: DbError::from(error).to_string(),
            stack: None,
        };
        log_error(error, Map::from_iter([("op".to_owned(), Value::from(op))]));
    }
}

#[cfg(test)]
#[path = "ranking_tests.rs"]
mod tests;
