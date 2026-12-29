//! `src/app/api/cron/job-posts/route.ts`; unit `area:cron-job-posts#1`, note `area-cron-job-posts-1.md`.
//!
//! The one door for job posts from outside (the Mac's Facebook shipper, the box's mailbox reader). It only stores them as
//! `new`; `/api/cron/teacher-job-dms` reads and matches them later. A sender marks a post as shipped only when its key is in
//! `accepted` or `duplicate`, and sends it again after any other answer. The text is third-party content: it is never logged.
//!
//! Where it differs from TypeScript: a body with a number beyond a double or with more than 128 levels is `bad_body`; a
//! `postedAt` in a form `js_compat::date::parse` does not read is refused as `postedAt`; half of an emoji in a refused key
//! comes back as U+FFFD; a body over 10 MiB is `bad_body` (decision 25); there is no `marketplace_only` answer (decision 1).
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::teachers_job_dms_constants::JobSource;
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbTime, cuid};
use eno_guard::{
    ApiError, Json, as_next_sends, cron_allowed, error_text, exports, read_json_within,
};
use eno_teachers::job_dms_ingest::{INGEST_LIMITS, IngestPost, Rejected, check_post};
use eno_teachers::job_dms_run::purge_job_posts;
use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Map, Value, json};

const PATH: &str = "/api/cron/job-posts";
/// TypeScript has no cap of its own here (decision 25). A full batch of the mailbox comes close to axum's 2 MB.
const MOST_BYTES: usize = 10 * 1024 * 1024;

#[derive(Serialize)]
struct Answer {
    accepted: Vec<String>,
    duplicate: Vec<String>,
    rejected: Vec<Rejected>,
}

/// The keys of the posts that were new, and of those that were there, each in the order of the batch.
type Stored = (Vec<String>, Vec<String>);

/// `body.posts`, if the body is an object and that is an array.
async fn read_posts(request: Request) -> Option<Vec<Value>> {
    let body = read_json_within(request, MOST_BYTES).await.ok()?;
    let Value::Object(mut body) = body else {
        return None;
    };
    match body.remove("posts") {
        Some(Value::Array(posts)) => Some(posts),
        _ => None,
    }
}

fn source_name(source: JobSource) -> &'static str {
    match source {
        JobSource::Fb => "fb",
        JobSource::Linkedin => "linkedin",
        JobSource::Intake => "intake",
    }
}

/// What `route()` does with an error nobody caught: the log gets the cause, the sender `internal_error`.
fn unhandled(error: &Error) -> ApiError {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [
        ("op", "route.unhandled"),
        ("path", PATH),
        ("method", "POST"),
    ];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

/// Stores those that are new and purges what is past its time. No transaction: each statement commits by itself, so a
/// purge that fails leaves the new rows, and the same batch sent again is answered `duplicate`.
async fn store(db: &Db, list: Vec<IngestPost>, now: DbTime) -> Result<Stored, Error> {
    let sources: Vec<&str> = list.iter().map(|p| source_name(p.source)).collect();
    let keys: Vec<&str> = list.iter().map(|p| p.external_key.as_str()).collect();
    let existing: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT source, "externalKey" FROM "ExternalJobPost"
            WHERE (source, "externalKey") IN (SELECT * FROM UNNEST($1::text[], $2::text[]))"#,
    )
    .bind(sources)
    .bind(keys)
    .fetch_all(db)
    .await
    .map_err(eno_db::DbError::from)?;
    let seen: HashSet<(&str, &str)> = existing
        .iter()
        .map(|(source, key)| (source.as_str(), key.as_str()))
        .collect();
    let (duplicate, fresh): (Vec<&IngestPost>, Vec<&IngestPost>) = list
        .iter()
        .partition(|p| seen.contains(&(source_name(p.source), p.external_key.as_str())));
    if !fresh.is_empty() {
        let mut insert = QueryBuilder::<Postgres>::new(
            r#"INSERT INTO "ExternalJobPost" (id, source, "externalKey", "sourceName", "sourceRef", "groupPublic", url,
                "applyText", title, company, "locationText", text, lang, "postedAt", status, "receivedAt", "updatedAt") "#,
        );
        insert.push_values(&fresh, |mut row, p| {
            row.push_bind(cuid())
                .push_bind(source_name(p.source))
                .push_bind(&p.external_key)
                .push_bind(&p.source_name)
                .push_bind(&p.source_ref)
                .push_bind(p.group_public)
                .push_bind(&p.url)
                .push_bind(&p.apply_text)
                .push_bind(&p.title)
                .push_bind(&p.company)
                .push_bind(&p.location_text)
                .push_bind(&p.text)
                .push_bind(&p.lang)
                .push_bind(p.posted_at)
                .push("'new'")
                .push_bind(now)
                .push_bind(now);
        });
        // A parallel sender that stored the same key a moment ago makes this do nothing for that row.
        insert.push(" ON CONFLICT DO NOTHING");
        insert
            .build()
            .execute(db.one_write())
            .await
            .map_err(eno_db::DbError::from)?;
    }
    // The retention holds even while the matcher's timer is off.
    purge_job_posts(db, now).await?;
    let keys = |posts: Vec<&IngestPost>| posts.iter().map(|p| p.external_key.clone()).collect();
    Ok((keys(fresh), keys(duplicate)))
}

/// Checks each post, then stores. `now` is one instant for the checks, the rows and the purge.
async fn deliver(db: &Db, posts: &[Value], now: DbTime) -> Response {
    if posts.len() > INGEST_LIMITS.posts {
        let body = json!({ "error": "too_many_posts", "max": INGEST_LIMITS.posts });
        return (StatusCode::PAYLOAD_TOO_LARGE, Json(body)).into_response();
    }
    let mut rejected = Vec::new();
    // A post sent twice in one batch keeps its first place and its last content.
    let mut valid = IndexMap::new();
    for raw in posts {
        match check_post(raw, now) {
            Ok(post) => {
                valid.insert((post.source, post.external_key.clone()), post);
            }
            Err(refused) => rejected.push(refused),
        }
    }
    let list: Vec<IngestPost> = valid.into_values().collect();
    // The answer lists keys alone: one key under two sources could not be told apart, so the batch is refused whole.
    let distinct: HashSet<&str> = list.iter().map(|p| p.external_key.as_str()).collect();
    if distinct.len() != list.len() {
        return error_text(StatusCode::BAD_REQUEST, "key_in_two_sources");
    }
    let stored = if list.is_empty() {
        Ok((Vec::new(), Vec::new()))
    } else {
        // A sender that gives up does not stop the insert or the purge, as in a Next handler.
        let task_db = db.clone();
        db.run_to_end(async move {
            let stored = store(&task_db, list, now).await;
            Ok::<_, Error>(stored.map_err(|error| unhandled(&error)))
        })
        .await
        .unwrap_or_else(|error| Err(unhandled(&error)))
    };
    match stored {
        Ok((accepted, duplicate)) => Json(Answer {
            accepted,
            duplicate,
            rejected,
        })
        .into_response(),
        Err(error) => error.into_response(),
    }
}

async fn answer(db: &Db, request: Request, now: impl FnOnce() -> DbTime) -> Response {
    match read_posts(request).await {
        Some(posts) => deliver(db, &posts, now()).await,
        None => error_text(StatusCode::BAD_REQUEST, "bad_body"),
    }
}

async fn job_posts(State(cx): State<Cx>, headers: HeaderMap, request: Request) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    answer(&cx.db, request, DbTime::now).await
}

pub fn routes() -> Router<Cx> {
    as_next_sends(Router::new().route(PATH, exports().post(job_posts).done()))
}

#[cfg(test)]
#[path = "cron_job_posts_tests.rs"]
mod tests;
