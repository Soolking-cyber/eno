//! `src/app/api/cron/ads-reconcile/route.ts`; unit `area:cron-ads-reconcile#1`, note `area-cron-ads-reconcile-1.md`.
//!
//! Every ten minutes: paid ads whose payment has no outcome yet are looked up on the chain. What happens to one is in
//! [`reconcile_open_ads`]; here is who may start the sweep, and that it does nothing while ads are not on sale.
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4). The answer `{"tables":false}` is not here: Prisma's
//! text for a missing table does not match the route's pattern, so it is a 500 there as well.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::book::{ReconcileOptions, Swept, reconcile_open_ads};
use crate::x402_config::x402_config;

const PATH: &str = "/api/cron/ads-reconcile";
/// What one run takes on; the rest waits for the next.
const ROWS: i64 = 100;

/// `{"on":false}`, or `on` and the counts.
#[derive(Serialize)]
struct Answer {
    on: bool,
    #[serde(flatten)]
    swept: Option<Swept>,
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // `parse_query` drops one leading `?`; in `??dry=0` the second one belongs to the name.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &impl ToString) -> ApiError {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

async fn sweep(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Json<Answer>, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return Err(ApiError::bad_request());
    }
    let env = |name: &str| cx.config.get(name).map(str::to_owned);
    let Some(cfg) = x402_config(&env).map_err(|error| unhandled(&error))? else {
        return Ok(Json(Answer {
            on: false,
            swept: None,
        }));
    };
    let options = ReconcileOptions {
        seller_id: None,
        limit: ROWS,
        resettle: true,
    };
    // A sweep can take longer than its caller waits: it goes on when the caller hangs up, as a Next handler does, and so does the line
    // about its error.
    let db = cx.db.clone();
    let run = db.run_to_end(async move {
        let swept = reconcile_open_ads(&cx, &cfg, options).await;
        Ok(swept.map_err(|error| unhandled(&error)))
    });
    let swept = run.await.map_err(|error: DbError| unhandled(&error))??;
    Ok(Json(Answer {
        on: true,
        swept: Some(swept),
    }))
}

/// HEAD is a 405 and starts nothing: Next would run the whole sweep for it (decision 4).
pub fn routes() -> Router<Cx> {
    as_next_sends(without_head(Router::new().route(PATH, only_get(sweep))))
}

#[cfg(test)]
#[path = "cron_ads_reconcile_tests.rs"]
mod tests;
