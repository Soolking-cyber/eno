//! `src/app/api/cron/trustpilot-invite/route.ts`; unit `area:cron-trustpilot-invite#1`, note `area-cron-trustpilot-invite-1.md`.
//!
//! 10:15 in Vietnam: asks the accounts that are due for a review on Trustpilot, once each. Who, and why never twice:
//! [`crate::trustpilot_invite`]. The answer stays under 200 bytes (`eno-cron.sh` prints no more) and names no one.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and a call that finds no free database connection gives up.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Config, Cx};
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbError};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_listings::rental_check_desk::rental_operator_email;
use eno_session::admin::AdminEmails;
use eno_teachers::job_dms_desk::jobs_operator_email;
use js_compat::text;
use serde_json::{Map, Value, json};

use crate::trustpilot_invite::{MAX_PER_RUN, count_trustpilot_invites, send_trustpilot_invites};

const PATH: &str = "/api/cron/trustpilot-invite";

/// `readDryRun(url, true)`. `None` is a 400 and nothing runs: whoever typed "dry" never gets a real run.
fn read_dry_run(query: &str) -> Option<bool> {
    let mut dry = false;
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    for (name, value) in js_compat::url::parse_query(&format!("?{query}")) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        if !matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run") {
            return None;
        }
        match text::trim(&value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" => {}
            "1" | "true" | "yes" => dry = true,
            _ => return None,
        }
    }
    Some(dry)
}

/// eno's own addresses, in small letters: the admins, the hidden desks and the two people who answer for a desk. None of them is asked, nor
/// is anybody for a message about one of their listings.
fn excluded(config: &Config, scope: &EditionScope) -> Vec<String> {
    let mut all = AdminEmails::from_config(config).0;
    all.extend_from_slice(scope.hidden_desk_owner_emails());
    all.extend([rental_operator_email(), jobs_operator_email(config)]);
    all.retain(|address| !address.is_empty());
    all
}

fn counted(eligible: i64) -> Value {
    json!({ "ok": true, "dryRun": true, "eligible": eligible, "wouldInvite": eligible.min(MAX_PER_RUN.into()) })
}

fn sent(invited: u64) -> Value {
    json!({ "ok": true, "invited": invited })
}

async fn run(db: &Db, excluded: &[String], dry: bool) -> Result<Value, DbError> {
    if dry {
        count_trustpilot_invites(db, excluded).await.map(counted)
    } else {
        send_trustpilot_invites(db, excluded).await.map(sent)
    }
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &DbError) -> ApiError {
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

async fn invite(
    cx: Cx,
    scope: EditionScope,
    query: Option<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry =
        read_dry_run(query.as_deref().unwrap_or_default()).ok_or_else(ApiError::bad_request)?;
    let excluded = excluded(&cx.config, &scope);
    let db = cx.db.clone();
    // A caller that hangs up stops neither the statement nor the line about its error.
    let work = async move {
        let answer = run(&db, &excluded, dry).await;
        Ok(answer.map_err(|error| unhandled(&error)))
    };
    let done = cx.db.run_to_end(work).await;
    let body = done.map_err(|error: DbError| unhandled(&error))??;
    Ok(Json(body).into_response())
}

/// `scope` is made from the environment itself and not from [`Config`], which drops empty values: an empty `HIDDEN_DESK_OWNER_EMAILS`
/// hides no desk. HEAD is a 405 and tells nobody anything: Next would send the invites for it (decision 4).
pub fn routes(scope: EditionScope) -> Router<Cx> {
    let get = move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        invite(cx, scope, query, headers)
    };
    without_head(Router::new().route(PATH, only_get(get)))
}

#[cfg(test)]
#[path = "cron_trustpilot_invite_tests.rs"]
mod tests;
