//! `src/app/api/cron/video-gc/route.ts`; unit `area:cron-video-gc#1`, note `area-cron-video-gc-1.md`.
//!
//! The nightly clean-up of the public `listing-videos` bucket. A video is uploaded before its listing exists, so an abandoned form
//! leaves a file nobody points at. Whatever is older than a day and named by no `Listing.video` is deleted.
//!
//! Where it differs from TypeScript: a run that would delete too much deletes nothing and fails (see [`refusal`]), and so does one
//! whose storage names fewer deleted files than it was asked for.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_core::supabase_admin::{LISTING_VIDEOS_BUCKET, admin_storage};
use eno_db::{DbError, DbTime, sqlx};
use eno_fetch::storage::{Entry, StorageError};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_trust::media::video_path_from_url;
use js_compat::{date, number, text};
use serde::Serialize;
use serde_json::{Map, Value};

const PATH: &str = "/api/cron/video-gc";
const VIDEOS_SQL: &str = r#"SELECT "video" FROM "Listing" WHERE "video" IS NOT NULL"#;
/// No younger file is touched: its form may still be open.
const AGE_MS: i64 = 24 * 60 * 60 * 1000;
const PAGE: u32 = 1000;
/// Where the walk through the bucket ends.
const MOST: u32 = 10_000;
/// How many names one call to [`eno_fetch::storage::Bucket::remove`] puts into one delete.
const A_DELETE: usize = 100;

/// More than this many files in one night is not what abandoned forms leave.
const MOST_ORPHANS: usize = 200;
/// Up to here the orphans may outnumber the clips that listings show.
const FEW_ORPHANS: usize = 20;

#[derive(Debug, PartialEq, Serialize)]
pub struct Done {
    ok: bool,
    referenced: usize,
    removed: usize,
}

/// A storage failure: its words are all the job's unit gets to show.
#[derive(Debug, PartialEq, Serialize)]
struct Fail {
    error: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    orphans: Option<usize>,
}

impl Fail {
    fn new(error: &StorageError, orphans: Option<usize>) -> Self {
        let error = match error {
            StorageError::Answered { message, .. } => message.clone(),
            other => other.to_string(),
        };
        Self { error, orphans }
    }
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Done(Done),
    Fail(Fail),
}

/// Why nothing is deleted at all. A login that may not see the listings gets no rows and no error, and then every clip looks like an orphan.
fn refusal(referenced: usize, orphans: usize) -> Option<String> {
    let why = if orphans == 0 {
        return None;
    } else if referenced == 0 {
        "no listing shows a clip".to_owned()
    } else if orphans > MOST_ORPHANS {
        format!("more than {MOST_ORPHANS} in one run")
    } else if orphans > FEW_ORPHANS && orphans > referenced {
        format!("more than the {referenced} that listings show")
    } else {
        return None;
    };
    Some(format!(
        "refused, nothing deleted: {orphans} files look abandoned, {why}"
    ))
}

/// Whether the file is deleted. Every doubt keeps it: a name without a dot (a folder), a name a listing has, a birth that cannot be
/// read, and the epoch itself.
fn is_orphan(
    name: &str,
    created_at: Option<&str>,
    referenced: &HashSet<String>,
    cutoff_ms: f64,
) -> bool {
    if !name.contains('.') || referenced.contains(name) {
        return false;
    }
    let born = match created_at.filter(|at| !at.is_empty()) {
        // A form js-compat does not read is one whose JavaScript answer is not known.
        Some(at) => date::parse(at).unwrap_or(f64::NAN),
        // The name starts with the time it was given out.
        None => number::from_text(name.split('-').next().unwrap_or_default()),
    };
    // NaN is not less than anything.
    born != 0.0 && born < cutoff_ms
}

/// The answer of a run now, which deletes nothing.
///
/// # Errors
/// The database or the storage did not answer as it should.
pub async fn rehearse(cx: &Cx) -> Result<Done, Error> {
    match sweep(cx, true).await? {
        Outcome::Done(done) => Ok(done),
        Outcome::Fail(fail) => Err(Error::Other(fail.error)),
    }
}

async fn sweep(cx: &Cx, rehearsal: bool) -> Result<Outcome, Error> {
    let rows: Vec<String> = sqlx::query_scalar(VIDEOS_SQL)
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
    let referenced: HashSet<String> = rows
        .iter()
        .filter_map(|url| video_path_from_url(url))
        .collect();

    let bucket = admin_storage(cx.storage.as_ref())?.bucket(LISTING_VIDEOS_BUCKET);
    let cutoff = (DbTime::now().millis() - AGE_MS) as f64;
    let mut orphans: Vec<String> = Vec::new();
    for offset in (0..MOST).step_by(PAGE as usize) {
        let page: Vec<Entry> = match bucket.list("", PAGE, offset).await {
            Ok(page) => page,
            // An answer of another shape is a throw in TypeScript too, not the storage's own error.
            Err(error @ StorageError::BadAnswer) => return Err(error.into()),
            Err(error) => return Ok(Outcome::Fail(Fail::new(&error, None))),
        };
        let full = page.len() >= PAGE as usize;
        orphans.extend(
            page.into_iter()
                .filter(|file| {
                    is_orphan(&file.name, file.created_at.as_deref(), &referenced, cutoff)
                })
                .map(|file| file.name),
        );
        if !full {
            break;
        }
    }

    if let Some(error) = refusal(referenced.len(), orphans.len()) {
        tracing::error!("[video-gc] {error}");
        let orphans = Some(orphans.len());
        return Ok(Outcome::Fail(Fail { error, orphans }));
    }

    let doomed = if rehearsal { &[][..] } else { &orphans };
    for some in doomed.chunks(A_DELETE) {
        let mut gone = Vec::new();
        if let Err(error) = bucket.remove(some, &mut gone).await {
            return Ok(Outcome::Fail(Fail::new(&error, Some(orphans.len()))));
        }
        // A login without the right to a file gets no error, only a shorter list.
        if gone.len() < some.len() {
            let error = format!("only {} of {} files were deleted", gone.len(), some.len());
            tracing::error!("[video-gc] {error}");
            let orphans = Some(orphans.len());
            return Ok(Outcome::Fail(Fail { error, orphans }));
        }
    }
    Ok(Outcome::Done(Done {
        ok: true,
        referenced: referenced.len(),
        removed: orphans.len(),
    }))
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing is deleted.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is put back because `parse_query` drops one, and the URL's own is already gone: `??dry=0` asks for `?dry`.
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

async fn video_gc(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return Err(ApiError::bad_request());
    }
    let db = cx.db.clone();
    // A caller that hangs up must not stop the run: in Next the handler runs on.
    let run = db.run_to_end(async move { sweep(&cx, false).await });
    Ok(match run.await.map_err(|error| unhandled(&error))? {
        Outcome::Done(done) => Json(done).into_response(),
        Outcome::Fail(fail) => (StatusCode::INTERNAL_SERVER_ERROR, Json(fail)).into_response(),
    })
}

/// HEAD is a 405 and deletes nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(video_gc)))
}

#[cfg(test)]
#[path = "cron_video_gc_tests.rs"]
mod tests;
