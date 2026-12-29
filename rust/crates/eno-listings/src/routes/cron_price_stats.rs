//! `src/app/api/cron/price-stats/route.ts`; unit `area:cron-price-stats#1`, note `area-cron-price-stats-1.md`.
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decisions 4 and 19), and a run that sees no listing at all stops
//! before it removes the bands and badges that are there (see [`refuse_none`]).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::edition::EditionConfig;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbError, Tx, TxOptions};
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::Map;
use sqlx::PgExecutor;

use crate::price_stat::{
    ListingSellerScope, PRICE_STAT_MAX_DONG, PRICE_STAT_MIN_SAMPLE, eligible_sql,
    sale_eligible_sql, segment_sql, upsert_fallback_stats,
};

const PATH: &str = "/api/cron/price-stats";
const LIMIT: Duration = Duration::from_secs(60);

/// The bands of every brand, model and segment with enough live listings, in one statement.
const UPSERT_MODEL_BANDS: &str = concat!(
    r#"INSERT INTO "PriceStat" ("brandSlug", model, segment, n, p25, median, p75, "updatedAt")
    SELECT
      l."brandSlug",
      l.model,
      "#,
    segment_sql!(),
    r#" AS segment,
      count(*)::int,
      round(percentile_cont(0.25) WITHIN GROUP (ORDER BY l.price))::int,
      round(percentile_cont(0.5)  WITHIN GROUP (ORDER BY l.price))::int,
      round(percentile_cont(0.75) WITHIN GROUP (ORDER BY l.price))::int,
      now()
    FROM "Listing" l
    JOIN "Category" c ON c.id = l."categoryId"
    WHERE "#,
    eligible_sql!(),
    r#"
    GROUP BY l."brandSlug", l.model, segment
    HAVING count(*) >= $1
      AND percentile_cont(0.75) WITHIN GROUP (ORDER BY l.price) <= $2
    ON CONFLICT ("brandSlug", model, segment)
      DO UPDATE SET n = EXCLUDED.n, p25 = EXCLUDED.p25, median = EXCLUDED.median,
                    p75 = EXCLUDED.p75, "updatedAt" = now()"#
);

/// The bands that were not refreshed for 36 hours.
const PRUNE: &str = r#"DELETE FROM "PriceStat" WHERE "updatedAt" < now() - interval '36 hours'"#;

/// Clears and sets every badge: scripts/rust-login-timers.sql, as the service's login changes nothing of a listing itself.
const POSITION: &str = "SELECT set_price_badges()";

/// The rows each statement wrote.
#[derive(Serialize)]
struct Reply {
    ok: bool,
    segments: u64,
    fallback: u64,
    pruned: u64,
    positioned: u64,
}

pub fn routes() -> Router<Cx> {
    as_next_sends(without_head(
        Router::new().route(PATH, only_get(price_stats)),
    ))
}

/// Whose listings the marketplace shows, for the fallback bands. Anything that keeps the scope from being read refuses.
async fn shown_sellers(cx: &Cx) -> Result<ListingSellerScope, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let seller = EditionScope::new(cx.db.clone(), &edition)
        .marketplace_listing_scope(None)
        .await
        .map_err(|error| Error::Other(error.to_string()))?
        .ok_or_else(|| Error::Other("[price-stats] no edition scope".to_owned()))?;
    Ok(ListingSellerScope {
        allow: seller.r#in,
        deny: seller.not_in.unwrap_or_default(),
    })
}

async fn fallback_bands(cx: &Cx) -> Result<u64, Error> {
    let scope = shown_sellers(cx).await?;
    Ok(upsert_fallback_stats(cx.db.one_write(), &scope).await?)
}

/// The badges are cleared and set again as one: no reader sees them half done.
async fn position(db: &Db) -> Result<u64, DbError> {
    // One transaction of Next's kind has no limit but the statement's; every live listing with a band is written here.
    db.transaction_with(TxOptions::limit(LIMIT), |tx| {
        Box::pin(async move { position_in(tx).await })
    })
    .await
}

async fn position_in(tx: &mut Tx<'_>) -> Result<u64, DbError> {
    let set: i64 = sqlx::query_scalar(POSITION).fetch_one(&mut **tx).await?;
    Ok(set.unsigned_abs())
}

async fn model_bands(e: impl PgExecutor<'_>) -> Result<u64, DbError> {
    let done = sqlx::query(UPSERT_MODEL_BANDS)
        .bind(PRICE_STAT_MIN_SAMPLE)
        .bind(PRICE_STAT_MAX_DONG)
        .execute(e)
        .await?;
    Ok(done.rows_affected())
}

/// A login that may not see the listings gets no rows and no error. Then the old bands and every badge would go.
async fn refuse_none(e: impl PgExecutor<'_>, segments: u64) -> Result<(), Error> {
    if segments > 0 {
        return Ok(());
    }
    let blind = r#"SELECT EXISTS (SELECT 1 FROM "PriceStat" WHERE "brandSlug" <> '*')
        AND NOT EXISTS (SELECT 1 FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId")"#;
    let blind = sqlx::query_scalar(blind).fetch_one(e).await;
    if blind.map_err(DbError::from)? {
        return Err(Error::Other(
            "[price-stats] refused, nothing removed: there are bands, and not one listing is seen"
                .to_owned(),
        ));
    }
    Ok(())
}

/// What the job leaves, as one word each: the bands without their time, and the badges.
#[derive(Debug, PartialEq, Serialize, sqlx::FromRow)]
pub struct Left {
    bands: String,
    badges: String,
}

async fn left(tx: &mut Tx<'_>) -> Result<Left, DbError> {
    let left = sqlx::query_as(
        r#"SELECT (SELECT md5(coalesce(string_agg(concat_ws(chr(31), "brandSlug", model, segment, n, p25, median, p75), chr(30)
                     ORDER BY "brandSlug", model, segment), '')) FROM "PriceStat") AS bands,
                  (SELECT md5(coalesce(string_agg(id || '=' || "marketPosition", ',' ORDER BY id), ''))
                     FROM "Listing" WHERE "marketPosition" IS NOT NULL) AS badges"#,
    );
    Ok(left.fetch_one(&mut **tx).await?)
}

/// What a run now would write, with the state before and after it, and nothing of it stays. Equal states: whoever ran last made the
/// same bands and badges.
#[derive(Debug, Serialize)]
pub struct Rehearsal {
    segments: u64,
    fallback: u64,
    pruned: u64,
    positioned: u64,
    before: Left,
    after: Left,
}

/// # Errors
/// Whose listings are shown cannot be told, or a statement failed.
pub async fn rehearse(cx: &Cx) -> Result<Rehearsal, Error> {
    let scope = shown_sellers(cx).await?;
    let run = cx.db.rehearse(TxOptions::limit(LIMIT), move |tx| {
        Box::pin(async move {
            let before = left(tx).await?;
            let segments = model_bands(&mut **tx).await?;
            refuse_none(&mut **tx, segments).await?;
            let fallback = upsert_fallback_stats(&mut **tx, &scope).await?;
            let pruned = sqlx::query(PRUNE).execute(&mut **tx).await;
            let pruned = pruned.map_err(DbError::from)?.rows_affected();
            let positioned = position_in(tx).await?;
            Ok(Rehearsal {
                segments,
                fallback,
                pruned,
                positioned,
                before,
                after: left(tx).await?,
            })
        })
    });
    run.await
}

async fn run(cx: Cx) -> Result<Reply, Error> {
    let segments = model_bands(cx.db.one_write()).await?;
    refuse_none(&cx.db, segments).await?;

    // A failure here costs neither the model bands nor the badges; it fails the run at the end.
    let fallback = fallback_bands(&cx).await;
    if let Err(error) = &fallback {
        tracing::error!(%error, "[price-stats] fallback bands were not refreshed this run");
    }

    let pruned = sqlx::query(PRUNE)
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();
    let positioned = position(&cx.db).await?;

    Ok(Reply {
        ok: true,
        segments,
        fallback: fallback?,
        pruned,
        positioned,
    })
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one the parser drops: a second one belongs to the first name, as in `new URL(url).searchParams`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

async fn price_stats(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return ApiError::bad_request().into_response();
    }
    // In a task of its own: a caller that hangs up does not stop the run half way.
    let db = cx.db.clone();
    match db.run_to_end(run(cx)).await {
        Ok(reply) => Json(reply).into_response(),
        Err(error) => {
            let mut context = Map::new();
            context.insert("op".to_owned(), "route.unhandled".into());
            context.insert("path".to_owned(), PATH.into());
            context.insert("method".to_owned(), "GET".into());
            let error = ErrorInfo {
                name: Some("Error".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            log_error(error, context);
            ApiError::internal().into_response()
        }
    }
}

#[cfg(test)]
#[path = "cron_price_stats_tests.rs"]
mod tests;
