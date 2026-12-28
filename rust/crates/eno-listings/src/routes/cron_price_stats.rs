//! `src/app/api/cron/price-stats/route.ts`; unit `area:cron-price-stats#1`, note `area-cron-price-stats-1.md`.
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decisions 4 and 19).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::edition::EditionConfig;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbError};
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::Map;

use crate::price_stat::{
    ListingSellerScope, PRICE_STAT_MAX_DONG, PRICE_STAT_MAX_SPREAD, PRICE_STAT_MIN_SAMPLE,
    eligible_sql, sale_eligible_sql, segment_sql, upsert_fallback_stats,
};

const PATH: &str = "/api/cron/price-stats";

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

// updatedAt: kept by both statements, as in the TypeScript: a badge is no edit of the listing.
const CLEAR_POSITIONS: &str = r#"UPDATE "Listing" SET "marketPosition" = NULL
    WHERE status = 'active' AND "marketPosition" IS NOT NULL"#;

/// A fallback band (`brandSlug` `*`) never badges a card.
const SET_POSITIONS: &str = concat!(
    r#"UPDATE "Listing" l SET "marketPosition" =
      CASE WHEN l.price < ps.p25 THEN 'low' WHEN l.price > ps.p75 THEN 'high' ELSE 'typical' END
    FROM "PriceStat" ps, "Category" c
    WHERE c.id = l."categoryId" AND "#,
    eligible_sql!(),
    r#"
      AND ps."brandSlug" <> '*'
      AND l."brandSlug" = ps."brandSlug" AND l.model = ps.model
      AND ps.segment = "#,
    segment_sql!(),
    r#"
      AND ps.p75 <= ps.p25::bigint * $1"#
);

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

/// The fallback bands, over the listings the marketplace shows. Anything that keeps the scope from being read refuses.
async fn fallback_bands(cx: &Cx) -> Result<u64, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let seller = EditionScope::new(cx.db.clone(), &edition)
        .marketplace_listing_scope(None)
        .await
        .map_err(|error| Error::Other(error.to_string()))?
        .ok_or_else(|| Error::Other("[price-stats] no edition scope".to_owned()))?;
    let scope = ListingSellerScope {
        allow: seller.r#in,
        deny: seller.not_in.unwrap_or_default(),
    };
    Ok(upsert_fallback_stats(&cx.db, &scope).await?)
}

/// The badges are cleared and set again as one: no reader sees them half done.
async fn position(db: &Db) -> Result<u64, DbError> {
    db.transaction(|tx| {
        Box::pin(async move {
            sqlx::query(CLEAR_POSITIONS).execute(&mut **tx).await?;
            let set = sqlx::query(SET_POSITIONS)
                .bind(PRICE_STAT_MAX_SPREAD)
                .execute(&mut **tx)
                .await?;
            Ok::<_, DbError>(set.rows_affected())
        })
    })
    .await
}

async fn run(cx: Cx) -> Result<Reply, Error> {
    let segments = sqlx::query(UPSERT_MODEL_BANDS)
        .bind(PRICE_STAT_MIN_SAMPLE)
        .bind(PRICE_STAT_MAX_DONG)
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();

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
