//! `src/app/api/cron/school-proof-retention/route.ts`; unit `area:cron-school-proof-retention#1`, note `area-cron-school-proof-retention-1.md`.
//! The daily retention sweep of the school proofs; the statements are [`sweep_proof_retention`]'s.
//!
//! Where it differs from TypeScript: HEAD is a 405 and sweeps nothing (decision 4).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;

use crate::employment::{SweepCounts, sweep_proof_retention};

const PATH: &str = "/api/cron/school-proof-retention";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    ok: bool,
    erased: u64,
    expired: u64,
    reviews: u64,
    vote_events: u64,
    checked_at: DbTime,
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs. A second `?` belongs
/// to the first name, and `parse_query` takes one away.
fn asks_for_dry_run(query: Option<&str>) -> bool {
    let query = js_compat::url::parse_query(&format!("?{}", query.unwrap_or_default()));
    query.iter().any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        let value = text::trim(value).to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
    })
}

async fn retention(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    if asks_for_dry_run(query.as_deref()) {
        return ApiError::bad_request().into_response();
    }
    let run = cx.clone();
    // A caller that gives up does not stop the sweep half-way.
    let swept: Result<SweepCounts, Error> = cx
        .db
        .run_to_end(async move { sweep_proof_retention(&run, DbTime::now(), None).await })
        .await;
    match swept {
        Ok(counts) => Json(Answer {
            ok: true,
            erased: counts.erased,
            expired: counts.expired,
            reviews: counts.reviews,
            vote_events: counts.vote_events,
            checked_at: DbTime::now(),
        })
        .into_response(),
        Err(error) => {
            tracing::error!(%error, path = PATH, "route.unhandled");
            ApiError::internal().into_response()
        }
    }
}

pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(retention)))
}

#[cfg(test)]
#[path = "cron_school_proof_retention_tests.rs"]
mod tests;
