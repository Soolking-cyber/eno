//! `src/app/api/cron/secondhand-showcase/route.ts`; unit `area:cron-secondhand-showcase#1`, note `area-cron-secondhand-showcase-1.md`.
//!
//! Who may start the weekly second-hand showcase, what the run reaches the world through, and what the timer gets back. What the
//! run does is [`run_showcase`].
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4). The pages are refreshed by a call to Next
//! that can fail: after three more tries that is a `revalidate: …` in `writeErrors` and a 500, the categories' one too. The
//! shops are read with the public client, which refuses an `http://` address.
#![warn(unused, clippy::all, clippy::todo)]

use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::partner_stores::{PARTNER_STORES, StoreConfig};
use eno_bridge::{Pattern, Purge};
use eno_core::cx::{Cx, Error};
use eno_db::{BoxFuture, Db, DbTime};
use eno_guard::{ApiError, Json, as_next_sends, cron_allowed, only_get, without_head};
use eno_listings::secondhand_page::PageRead;
use js_compat::text;
use serde_json::{Map, Value};

use crate::secondhand_showcase_run::{
    ApiRead, FeedFacts, JournalEntry, LiveRules, Row, RunOptions, RunResult, ShowcaseDeps,
    TokioNap, fetch_api_honest, fetch_feed_facts, fetch_page_honest, may_hide, run_showcase,
};

const PATH: &str = "/api/cron/secondhand-showcase";
/// The run stops starting shops after this long, and pool walks after twice as long.
const BUDGET: Duration = Duration::from_secs(10 * 60);

/// `readDryRun(url, true)` of `route()`. Any parameter with "dry" in its name must be `dry` or `dryRun` (any case, `_` or `-`
/// between) with a plain yes or no; whatever else refuses the call, so that somebody who typed "dry" never gets a real run.
fn read_dry_run(query: &[(String, String)]) -> Result<bool, ApiError> {
    let mut dry = false;
    for (name, value) in query {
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

/// `params.get('store')?.trim() || undefined`.
fn one_store(query: &[(String, String)]) -> Option<String> {
    let (_, value) = query.iter().find(|(name, _)| name == "store")?;
    Some(text::trim(value))
        .filter(|store| !store.is_empty())
        .map(str::to_owned)
}

/// `runShowcase`.
type Run = Arc<
    dyn Fn(Arc<dyn ShowcaseDeps>, RunOptions) -> BoxFuture<'static, Result<RunResult, Error>>
        + Send
        + Sync,
>;

fn live_run(
    deps: Arc<dyn ShowcaseDeps>,
    opts: RunOptions,
) -> BoxFuture<'static, Result<RunResult, Error>> {
    let shops: &'static [StoreConfig] = &PARTNER_STORES;
    Box::pin(run_showcase(deps, shops, opts))
}

/// The world of a live run.
struct Live {
    cx: Cx,
    /// A listing was written, so the category pages are old too.
    touched: AtomicBool,
}

impl ShowcaseDeps for Live {
    fn db(&self) -> &Db {
        &self.cx.db
    }

    fn fetch_page<'a>(&'a self, url: &'a str, shop: &'a str) -> BoxFuture<'a, PageRead> {
        Box::pin(fetch_page_honest(&self.cx.fetch, url, shop, &TokioNap))
    }

    fn fetch_feed<'a>(
        &'a self,
        cfg: &'a StoreConfig,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<FeedFacts, String>> {
        Box::pin(fetch_feed_facts(
            &self.cx.fetch,
            &self.cx,
            &LiveRules,
            cfg,
            ids,
            &TokioNap,
        ))
    }

    fn fetch_api<'a>(&'a self, cfg: &'a StoreConfig, row: &'a Row) -> BoxFuture<'a, ApiRead> {
        Box::pin(fetch_api_honest(&self.cx.fetch, cfg, row, &TokioNap))
    }

    fn now_ms(&self) -> i64 {
        DbTime::now().millis()
    }

    fn sleep(&self, time: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(time))
    }

    /// The record of a write, should the answer never reach the timer. The rollback reads each line from its first `{`, so
    /// it is written as plain text and not through the logger.
    fn on_journal(&self, entry: &JournalEntry) -> Result<(), String> {
        let line = journal_line(entry).map_err(|error| error.to_string())?;
        writeln!(std::io::stdout(), "{line}").map_err(|error| error.to_string())
    }

    fn on_touched<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.touched.store(true, Ordering::Relaxed);
            let mut pages = Purge::default();
            for id in ids {
                pages.path(&format!("/listings/{id}"));
            }
            pages.path("/");
            pages.path("/search");
            let refreshed = self.cx.bridge.refresh_or_fail(pages).await;
            refreshed.map_err(|error| error.to_string())
        })
    }
}

fn journal_line(entry: &JournalEntry) -> serde_json::Result<String> {
    let json = js_compat::json::stringify(entry)?;
    Ok(format!("[secondhand-showcase] journal {json}"))
}

/// The run, and then the category pages: once, also after a run that failed with rows already written.
async fn whole_run(cx: Cx, run: Run, opts: RunOptions) -> Result<RunResult, Error> {
    let live = Arc::new(Live {
        cx: cx.clone(),
        touched: AtomicBool::new(false),
    });
    let mut done = run(live.clone(), opts).await;
    if live.touched.load(Ordering::Relaxed) {
        let mut pages = Purge::default();
        pages.pattern(Pattern::Categories);
        if let Err(error) = cx.bridge.refresh_or_fail(pages).await {
            tracing::error!(%error, "the category pages stay old until they expire");
            if let Ok(result) = &mut done {
                let why = error.to_string();
                let why = text::utf16_truncate(&why, 120);
                result.write_errors.push(format!("revalidate: {why}"));
                result.ok = false;
            }
        }
    }
    done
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

/// 500 with the whole answer when the run refused or something failed: the timer's unit then fails.
async fn answer(
    run: Run,
    cx: Cx,
    query: Option<String>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    let query = query.unwrap_or_default();
    let query = js_compat::url::parse_query(&format!("?{query}"));
    let dry = read_dry_run(&query)?;
    let opts = RunOptions {
        apply: !dry,
        stores: one_store(&query).map(|store| vec![store]),
        budget: BUDGET,
        ..RunOptions::default()
    };
    // The run goes on when the caller hangs up, as a Next handler does.
    let db = cx.db.clone();
    let result = db.run_to_end(whole_run(cx, run, opts));
    let result = result.await.map_err(|error| unhandled(&error))?;
    let status = if result.ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    Ok((status, Json(result)).into_response())
}

fn mounted(run: Run) -> Router<Cx> {
    let handler = move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        answer(run.clone(), cx, query, headers)
    };
    as_next_sends(without_head(Router::new().route(PATH, only_get(handler))))
}

/// What a run would do now, as its `?dryRun=1` says it: nothing is written. An error when the run could not write either.
pub async fn rehearse(cx: &Cx) -> Result<RunResult, Error> {
    may_hide(&cx.db).await?;
    let opts = RunOptions {
        apply: false,
        budget: BUDGET,
        ..RunOptions::default()
    };
    whole_run(cx.clone(), Arc::new(live_run), opts).await
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    mounted(Arc::new(live_run))
}

#[cfg(test)]
#[path = "cron_secondhand_showcase_tests.rs"]
mod tests;
