//! `src/app/api/cron/school-awards/route.ts`; unit `area:cron-school-awards#1`, note `area-cron-school-awards-1.md`.
//!
//! The daily run that closes LAST year's Teachers' Choice awards, once; later runs find the year's marker and write nothing.
//! ⛔ A blocked close is a failed run: not 200, so the timer's unit fails and the journal shows that the year is still open.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::schools_constants::AWARD_FIRST_YEAR;
use eno_bridge::{Pattern, Purge};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, code, cron_allowed, only_get, without_head};
use js_compat::text::trim;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::award_rank::current_award_year;
use crate::awards::{FinaliseResult, finalise_awards};

const PATH: &str = "/api/cron/school-awards";

/// `new Date()`; a test sets its own.
type Clock = fn() -> DbTime;

/// `readDryRun(url, false)`: this job has no dry run, so a request for one is refused and no year is closed.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            let value = trim(value).to_ascii_lowercase();
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

#[derive(Serialize)]
struct Skipped {
    ok: bool,
    year: i32,
    skipped: &'static str,
}

#[derive(Serialize)]
struct Closed {
    ok: bool,
    already: bool,
    places: usize,
    slugs: Vec<String>,
    year: i32,
    #[serde(rename = "checkedAt")]
    checked_at: DbTime,
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &Error) -> ApiError {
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

/// The list, every award page and the placed schools' pages.
fn pages(slugs: &[String]) -> Purge {
    let mut pages = Purge::default();
    pages.path("/schools");
    pages.pattern(Pattern::SchoolAwards);
    for slug in slugs {
        pages.path(&format!("/schools/{slug}"));
    }
    pages
}

/// Closes the year and refreshes what that changed. The year is closed whether or not the refresh works, and no later run
/// would repeat it, so a failed one is logged and the answer stays 200 (decision 47).
async fn close(cx: Cx, year: i32, now: DbTime) -> Result<FinaliseResult, Error> {
    let result = finalise_awards(&cx, f64::from(year), "cron", now).await?;
    if let FinaliseResult::Closed {
        already: false,
        slugs,
        ..
    } = &result
        && let Err(error) = cx.bridge.refresh_or_fail(pages(slugs)).await
    {
        tracing::error!(%error, "the school pages stay old until they expire");
    }
    Ok(result)
}

async fn school_awards(cx: Cx, clock: Clock) -> Result<Response, ApiError> {
    let year = current_award_year(clock()) - 1;
    if year < AWARD_FIRST_YEAR {
        let skipped = Skipped {
            ok: true,
            year,
            skipped: "before the first award year",
        };
        return Ok(Json(skipped).into_response());
    }
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run between the commit and the refresh: every later run skips the refresh.
    let run = db.run_to_end(close(cx, year, clock()));
    let conflict = |code| Err(ApiError::new(code, StatusCode::CONFLICT));
    match run.await.map_err(|error| unhandled(&error))? {
        FinaliseResult::Closed {
            already,
            places,
            slugs,
        } => Ok(Json(Closed {
            ok: true,
            already,
            places,
            slugs,
            year,
            checked_at: clock(),
        })
        .into_response()),
        FinaliseResult::ReviewsPending { .. } => conflict(code!("award_reviews_pending")),
        FinaliseResult::YearOpen => conflict(code!("award_year_open")),
        FinaliseResult::YearInvalid => Err(ApiError::new(
            code!("award_year_invalid"),
            StatusCode::BAD_REQUEST,
        )),
    }
}

fn routes_at(clock: Clock) -> Router<Cx> {
    let run = move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| async move {
        if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
            return Err(ApiError::not_cron());
        }
        if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
            return Err(ApiError::bad_request());
        }
        school_awards(cx, clock).await
    };
    without_head(Router::new().route(PATH, only_get(run)))
}

/// HEAD is a 405 and closes nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    routes_at(DbTime::now)
}

#[cfg(test)]
#[path = "cron_school_awards_tests.rs"]
mod tests;
