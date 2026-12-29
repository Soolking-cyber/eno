//! `src/app/api/cron/indexnow/route.ts`; unit `area:cron-indexnow#1`, note `area-cron-indexnow-1.md`.
//!
//! Tells the IndexNow engines which eno.vn URLs changed. In order: without a key it does nothing; a lease keeps two runs
//! apart; a source that fails is a 503 that changes nothing; without a snapshot one is saved and nothing sent; a guard that
//! trips saves a hold and answers 409; a ripe hold sends what was added and changed; `?rebaseline=1` accepts and sends
//! nothing; `?dry=1` says the plan and writes nothing.
//!
//! ⛔ `eno-cron.sh` fails on anything but 200.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::Edition,
    log::{ErrorInfo, log_error},
};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, sqlx};
use eno_fetch::{Fetch, HangUp};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_listings::sitemap::{site_origin, sitemap_vi_lists};
use js_compat::{number, text, url::Query};
use serde_json::{Map, Value, json};

use crate::{
    cron_indexnow_collect::{Collected, SiteSources, SourceError, collect_sitemaps},
    cron_indexnow_send::{INDEXNOW_ENDPOINT, SendResult, index_now_endpoint, send_index_now},
    indexnow_diff::{Diff, RunPlan, Snapshot, as_hold, as_snapshot, plan_run},
    indexnow_key::read_indexnow_key,
};

const PATH: &str = "/api/cron/indexnow";
const SNAPSHOT_KEY: &str = "indexnow:v1:eno.vn";
const HOLD_KEY: &str = "indexnow:hold";
const LEASE_KEY: &str = "indexnow:lease";
/// Longer than any caller waits, so a lease ends under a live run only if that run has hung.
const LEASE: Duration = Duration::from_secs(1800);
/// How many URLs of each kind an answer lists; the counts are always exact.
const LIST_CAP: usize = 500;

/// `readDryRun(url, true)`: what looks like a dry run and is not clearly one or clearly none is refused.
fn read_dry_run(query: &Query) -> Result<bool, ApiError> {
    let mut dry = false;
    for (name, value) in query.iter() {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        match text::trim(value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" if known => {}
            "1" | "true" | "yes" if known => dry = true,
            _ => return Err(ApiError::bad_request()),
        }
    }
    Ok(dry)
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &dyn Display) -> Response {
    log_op(
        error,
        &[("op", "route.unhandled"), ("path", PATH), ("method", "GET")],
    );
    ApiError::internal().into_response()
}

fn log_op(error: &dyn Display, context: &[(&str, &str)]) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = context
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Value::from(*value)));
    log_error(error, context.collect());
}

fn answered(status: StatusCode, body: Map<String, Value>) -> Response {
    (status, Json(body)).into_response()
}

fn ok(body: Value) -> Response {
    Json(body).into_response()
}

/// The fields of one object after those of another; a name that is there keeps its place.
fn spread(into: &mut Map<String, Value>, from: Value) {
    if let Value::Object(from) = from {
        into.extend(from);
    }
}

fn object(value: Value) -> Map<String, Value> {
    let mut out = Map::new();
    spread(&mut out, value);
    out
}

fn counts(d: &Diff) -> Value {
    json!({
        "added": d.added.len(),
        "changed": d.changed.len(),
        "removed": d.removed.len(),
        "frozenKept": d.frozen_kept,
    })
}

fn capped(list: &[String]) -> &[String] {
    &list[..list.len().min(LIST_CAP)]
}

fn lists(d: &Diff) -> Value {
    json!({ "added": capped(&d.added), "changed": capped(&d.changed), "removed": capped(&d.removed) })
}

/// What a dry run reports: the plan, with nothing written.
fn describe(plan: &RunPlan, frozen: &[String]) -> Map<String, Value> {
    let mut out = object(json!({ "dry": true }));
    match plan {
        RunPlan::Baseline { count, .. } => {
            spread(
                &mut out,
                json!({ "would": "baseline", "urls": count, "frozen": frozen }),
            );
        }
        RunPlan::ManualRebaseline { diff, .. } => {
            spread(&mut out, json!({ "would": "rebaseline", "frozen": frozen }));
            spread(&mut out, counts(diff));
        }
        RunPlan::Send { url_list, diff, .. } => {
            spread(
                &mut out,
                json!({ "would": "send", "urlList": capped(url_list), "sent": url_list.len(), "frozen": frozen }),
            );
            spread(&mut out, counts(diff));
            spread(&mut out, lists(diff));
        }
        RunPlan::Trip { hold, diff } => {
            let hold = json!({
                "reason": hold.reason,
                "count": hold.count,
                "firstAt": hold.first_at,
                "overlap": hold.overlap,
            });
            spread(
                &mut out,
                json!({ "would": "hold", "hold": hold, "frozen": frozen }),
            );
            spread(&mut out, counts(diff));
            spread(&mut out, lists(diff));
        }
        RunPlan::AutoRebaseline { url_list, diff, .. } => {
            spread(
                &mut out,
                json!({ "would": "auto-rebaseline", "urlList": capped(url_list), "sent": url_list.len(), "frozen": frozen }),
            );
            spread(&mut out, counts(diff));
        }
    }
    out
}

/// Two statements, the snapshot first: a hold left behind must not carry into the new baseline.
async fn accept(cx: &Cx, next: &Snapshot) -> Result<(), DbError> {
    cx.db.kv().set(SNAPSHOT_KEY, next, None).await?;
    cx.db.kv().delete(HOLD_KEY).await
}

/// The client that may go there: Bing is on the internet, anything else `index_now_endpoint` lets through is this machine.
fn client(cx: &Cx, endpoint: &str) -> Fetch {
    if endpoint == INDEXNOW_ENDPOINT {
        return cx.fetch.clone();
    }
    // An address it does not take (one with a login) stays with the public client, which refuses it: the run is deferred.
    Fetch::inside(HangUp::Fails, &[endpoint]).unwrap_or_else(|_| cx.fetch.clone())
}

/// What one run is asked for.
#[derive(Clone)]
struct Asked {
    key: String,
    dry: bool,
    rebaseline: bool,
}

/// Everything between taking the lease and releasing it.
async fn planned<C, N>(cx: &Cx, asked: &Asked, collect: C, now: N) -> Result<Response, String>
where
    C: Future<Output = Result<Collected, SourceError>>,
    N: FnOnce() -> DbTime,
{
    let collected = match collect.await {
        Ok(collected) => collected,
        Err(error) => {
            let detail = error.to_string();
            tracing::error!(
                %detail,
                "[indexnow] source failure; nothing sent, snapshot and hold untouched:"
            );
            return Ok(answered(
                StatusCode::SERVICE_UNAVAILABLE,
                object(json!({ "error": "source_failure", "detail": detail })),
            ));
        }
    };
    let Collected {
        urls,
        frozen,
        children,
    } = collected;
    let kv = cx.db.kv();
    let (prev, hold) = tokio::try_join!(kv.get::<Value>(SNAPSHOT_KEY), kv.get::<Value>(HOLD_KEY))
        .map_err(|error| error.to_string())?;
    let prev = prev.as_ref().and_then(as_snapshot);
    let hold = hold.as_ref().and_then(as_hold);
    let plan = plan_run(
        prev.as_ref(),
        &urls,
        &frozen,
        hold.as_ref(),
        now(),
        asked.rebaseline,
    )
    .map_err(|error| error.to_string())?;

    if asked.dry {
        let mut body = describe(&plan, &frozen);
        spread(&mut body, json!({ "children": children }));
        return Ok(answered(StatusCode::OK, body));
    }
    carry_out(cx, &asked.key, plan, &frozen)
        .await
        .map_err(|error| error.to_string())
}

async fn carry_out(
    cx: &Cx,
    key: &str,
    plan: RunPlan,
    frozen: &[String],
) -> Result<Response, DbError> {
    let (url_list, next, diff, rebase) = match plan {
        RunPlan::Baseline { next, count } => {
            accept(cx, &next).await?;
            tracing::info!("[indexnow] baseline: {count} URLs, nothing sent");
            return Ok(ok(json!({ "baseline": count, "frozen": frozen })));
        }
        RunPlan::ManualRebaseline { next, diff } => {
            accept(cx, &next).await?;
            tracing::info!(
                "[indexnow] manual re-baseline: {} URLs, nothing sent",
                next.urls.len()
            );
            let mut body = object(json!({ "rebaseline": "manual" }));
            spread(&mut body, counts(&diff));
            spread(&mut body, json!({ "frozen": frozen }));
            return Ok(answered(StatusCode::OK, body));
        }
        RunPlan::Trip { hold, diff } => {
            cx.db.kv().set(HOLD_KEY, &hold, None).await?;
            tracing::error!(
                "[indexnow] guard tripped ({}); hold count {} since {}, overlap {}; nothing sent",
                hold.reason,
                number::to_string(hold.count),
                hold.first_at,
                number::to_fixed(hold.overlap, 3)
            );
            let mut body = object(json!({
                "error": "guard_tripped",
                "reason": hold.reason,
                "count": hold.count,
                "firstAt": hold.first_at,
                "overlap": hold.overlap,
            }));
            spread(&mut body, counts(&diff));
            return Ok(answered(StatusCode::CONFLICT, body));
        }
        RunPlan::Send {
            url_list,
            next,
            diff,
        } => (url_list, next, diff, false),
        RunPlan::AutoRebaseline {
            url_list,
            hold,
            next,
            diff,
        } => {
            // The latest trip is recorded first, so that a deferred re-baseline still counts it and tries again.
            cx.db.kv().set(HOLD_KEY, &hold, None).await?;
            (url_list, next, diff, true)
        }
    };

    let mut tail = object(if rebase {
        json!({ "rebaseline": "auto" })
    } else {
        json!({})
    });
    spread(&mut tail, counts(&diff));
    spread(&mut tail, json!({ "frozen": frozen }));
    let answer = |mut head: Map<String, Value>, tail: Map<String, Value>| {
        head.extend(tail);
        answered(StatusCode::OK, head)
    };

    if url_list.is_empty() {
        accept(cx, &next).await?;
        return Ok(answer(object(json!({ "sent": 0 })), tail));
    }
    let endpoint = index_now_endpoint(cx.config.get("INDEXNOW_ENDPOINT"));
    let result = send_index_now(&client(cx, &endpoint), &endpoint, key, &url_list).await;
    match result {
        SendResult::Accepted { batches, statuses } => {
            accept(cx, &next).await?;
            let listed: Vec<String> = statuses.iter().map(u16::to_string).collect();
            tracing::info!(
                "[indexnow] {}sent {} URLs in {batches} batch(es): {}",
                if rebase { "auto re-baseline, " } else { "" },
                url_list.len(),
                listed.join(",")
            );
            let head = object(json!({ "sent": url_list.len(), "statuses": statuses }));
            Ok(answer(head, tail))
        }
        SendResult::Deferred { status, detail, .. } => {
            let why = status.map_or_else(|| Value::from(detail), Value::from);
            tracing::warn!(
                "[indexnow] engine deferred ({}); snapshot kept, the same URLs go next run",
                why.as_str().map_or_else(|| why.to_string(), str::to_owned)
            );
            let mut body = object(json!({ "deferred": why, "sent": 0 }));
            spread(&mut body, counts(&diff));
            spread(&mut body, json!({ "frozen": frozen }));
            Ok(answered(StatusCode::OK, body))
        }
        SendResult::Rejected { status, detail, .. } => {
            tracing::error!(
                "[indexnow] ENGINE REJECTED the ping: {status} {detail} — snapshot kept; check the key file https://eno.vn/<key>.txt"
            );
            Ok(answered(
                StatusCode::BAD_GATEWAY,
                object(json!({ "error": "engine_rejected", "status": status, "detail": detail })),
            ))
        }
    }
}

/// A run: the lease, the plan, the release. A dry run takes no lease: it writes nothing, so it cannot race a real run.
async fn run<C, N>(cx: Cx, asked: Asked, collect: C, now: N) -> Response
where
    C: Future<Output = Result<Collected, SourceError>>,
    N: FnOnce() -> DbTime,
{
    let token = if asked.dry {
        None
    } else {
        match take_lease(&cx).await {
            Ok(Some(token)) => Some(token),
            Ok(None) => return ok(json!({ "skipped": "running" })),
            Err(error) => return unhandled(&error),
        }
    };
    let answer = planned(&cx, &asked, collect, now).await;
    if let Some(token) = token {
        // A failed release only delays the next run until the lease runs out.
        if let Err(error) = release_lease(&cx, &token).await {
            log_op(&error, &[("op", "indexnow.lease_release")]);
        }
    }
    answer.unwrap_or_else(|error| unhandled(&error))
}

/// The lease holds a token of its own run. `None`: another run holds it.
async fn take_lease(cx: &Cx) -> Result<Option<String>, DbError> {
    let token: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&cx.db)
        .await?;
    let won = cx
        .db
        .kv()
        .set_if_absent(LEASE_KEY, &token, Some(LEASE))
        .await?;
    Ok(won.then_some(token))
}

/// Only the holder releases: a run that outlived its lease must not delete a later run's.
async fn release_lease(cx: &Cx, token: &str) -> Result<(), DbError> {
    let held = cx.db.kv().get::<Value>(LEASE_KEY).await?;
    if held.as_ref().and_then(Value::as_str) == Some(token) {
        cx.db.kv().delete(LEASE_KEY).await?;
    }
    Ok(())
}

/// The route. `collect` is polled only once the lease is held, `now` is asked after the snapshot is read.
async fn respond<C, N>(
    cx: Cx,
    query: Option<String>,
    headers: HeaderMap,
    collect: C,
    now: N,
) -> Response
where
    C: Future<Output = Result<Collected, SourceError>> + Send + 'static,
    N: FnOnce() -> DbTime + Send + 'static,
{
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    // The `?` is the one the parser drops, as in `new URL(url).searchParams`.
    let query = Query::parse(&format!("?{}", query.unwrap_or_default()));
    let dry = match read_dry_run(&query) {
        Ok(dry) => dry,
        Err(refused) => return refused.into_response(),
    };
    let Some(key) = read_indexnow_key(cx.config.get("INDEXNOW_KEY")) else {
        return ok(json!({ "skipped": "no_key" }));
    };
    let asked = Asked {
        key: key.to_owned(),
        dry,
        rebaseline: query.get("rebaseline") == Some("1"),
    };
    let db = cx.db.clone();
    // A caller that hangs up must not stop a run between the POST and the snapshot, or leave the lease behind.
    let work = db.run_to_end(async move { Ok::<_, DbError>(run(cx, asked, collect, now).await) });
    work.await.unwrap_or_else(|error| unhandled(&error))
}

/// HEAD is a 405 and starts nothing (decision 4).
pub fn routes() -> Router<Cx> {
    let sources: Arc<OnceLock<Arc<SiteSources>>> = Arc::default();
    let get = move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        let sources = Arc::clone(&sources);
        async move {
            let site = Arc::clone(sources.get_or_init(|| Arc::new(SiteSources::new(cx.clone()))));
            let origin = site_origin(&cx.config);
            let collect = async move {
                // The server is the marketplace and no other edition.
                let lists = sitemap_vi_lists(Edition::Marketplace);
                collect_sitemaps(site.as_ref(), &origin, lists).await
            };
            respond(cx, query, headers, collect, DbTime::now).await
        }
    };
    without_head(Router::new().route(PATH, only_get(get)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "cron_indexnow_tests.rs"]
mod tests;
