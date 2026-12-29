//! `src/app/api/cron/coffee-prices/route.ts`; unit `area:cron-coffee-prices#1`, note `area-cron-coffee-prices-1.md`.
//!
//! Daily: eno Trading's green-coffee prices from the supplier's Notion sheet, +10%. Every price goes through `update_listing_core`, the
//! app's own edit path, which writes the price history; a sheet that did not load changes nothing; a skip a person should see, or a
//! refused update, is a 500 so that the timer unit shows it.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::EditionConfig,
    log::{ErrorInfo, log_error},
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, ListingScope},
};
use eno_db::{BoxFuture, DbError, DbTime, sqlx};
use eno_fetch::{Bounds, Call};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_listings::listings::update_listing_core;
use js_compat::{text, url::parse_query};
use serde_json::{Map, Value, json};

use crate::{
    coffee_prices::{ENO_TRADING_SELLER_ID, ict_day},
    coffee_sync::{COFFEE_ROWS, NOTION_SITE, PlanItem, parse_sheet, plan_sync, sheet_query},
};

const PATH: &str = "/api/cron/coffee-prices";
const AGENT: &str = "eno.vn price sync (+https://eno.vn)";
/// The TypeScript has no limit of size.
const SHEET: Bounds = Bounds::new(Duration::from_secs(20), 8 * 1024 * 1024);

/// A pinned lot as it is stored.
#[derive(Clone, Debug, PartialEq)]
struct Lot {
    id: String,
    price: f64,
    status: String,
}

/// What a run reaches besides the sheet. The tests stand in for it, as the TypeScript's tests mock the three modules.
trait Outside: Send + Sync + 'static {
    fn lots<'a>(&'a self, cx: &'a Cx) -> BoxFuture<'a, Result<Vec<Lot>, Error>> {
        Box::pin(read_lots(cx))
    }

    /// `updateListingCore(id, { price })`: its answer, `{ ok, error?, detail? }`.
    fn update<'a>(
        &'a self,
        cx: &'a Cx,
        id: &'static str,
        price: f64,
    ) -> BoxFuture<'a, Result<Value, Error>> {
        Box::pin(async move { update_listing_core(cx, id, &json!({ "price": price })).await })
    }

    /// `logError(new Error(message), context)`.
    fn log(&self, message: String, context: Value) {
        let context = match context {
            Value::Object(context) => context,
            _ => Map::new(),
        };
        let error = ErrorInfo {
            name: Some("Error".to_owned()),
            message,
            stack: None,
        };
        log_error(error, context);
    }
}

struct App;
impl Outside for App {}

/// eno Trading's pinned lots, inside the marketplace's listing scope.
async fn read_lots(cx: &Cx) -> Result<Vec<Lot>, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let ListingScope {
        seller,
        category_not,
    } = EditionScope::new(cx.db.clone(), &edition)
        .scoped_listing(None, false)
        .await
        .map_err(|error| Error::Other(error.to_string()))?;
    let (allowed, hidden) = seller.map_or((None, None), |seller| (seller.r#in, seller.not_in));
    let ids: Vec<&str> = COFFEE_ROWS.iter().map(|(id, _)| id.as_str()).collect();
    let rows: Vec<(String, f64, String)> = sqlx::query_as(
        r#"SELECT id, price, status FROM "Listing"
           WHERE id = ANY($1) AND "sellerId" = $2 AND "priceUnit" = 'VND/kg'
             AND ($3::text[] IS NULL OR "sellerId" <> ALL($3))
             AND ($4::text[] IS NULL OR "sellerId" = ANY($4))
             AND ($5::text IS NULL OR "categoryId" <> $5)
           ORDER BY id"#,
    )
    .bind(ids)
    .bind(ENO_TRADING_SELLER_ID)
    .bind(hidden)
    .bind(allowed)
    .bind(category_not)
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;
    let lot = |(id, price, status)| Lot { id, price, status };
    Ok(rows.into_iter().map(lot).collect())
}

/// `readDryRun(url, true)`; `None` is its 400: anything with "dry" in its name that is not clearly yes or no starts nothing.
fn read_dry_run(query: &str) -> Option<bool> {
    let mut dry = false;
    for (name, raw) in parse_query(query) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        let value = text::trim(&raw).to_ascii_lowercase();
        match value.as_str() {
            "0" | "false" | "no" if known => {}
            "1" | "true" | "yes" if known => dry = true,
            _ => return None,
        }
    }
    Some(dry)
}

/// What the wrapper does with an error nobody caught.
fn unhandled(outside: &dyn Outside, message: String) -> Response {
    let context = json!({ "op": "route.unhandled", "path": PATH, "method": "GET" });
    outside.log(message, context);
    ApiError::internal().into_response()
}

fn answer(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

fn fetch_failed(status: Option<u16>) -> Response {
    let mut body = Map::new();
    body.insert("ok".into(), false.into());
    body.insert("error".into(), "fetch_failed".into());
    if let Some(status) = status {
        body.insert("status".into(), status.into());
    }
    answer(StatusCode::BAD_GATEWAY, Value::Object(body))
}

/// The sheet as JSON, or the 502.
async fn read_sheet(cx: &Cx, outside: &dyn Outside, url: &str) -> Result<Value, Response> {
    let call = Call::post(url).agent(AGENT).json(&sheet_query());
    let read = async {
        let reply = cx.fetch.send(call, SHEET).await?;
        if !reply.ok() {
            return Ok(Err(reply.status()));
        }
        reply.json().await.map(Ok)
    };
    match read.await {
        Ok(Ok(json)) => Ok(json),
        Ok(Err(status)) => Err(fetch_failed(Some(status))),
        Err(error) => {
            let error: eno_fetch::Failure = error;
            let context = json!({ "job": "coffee-prices", "step": "sheet fetch" });
            outside.log(error.to_string(), context);
            Err(fetch_failed(None))
        }
    }
}

async fn run(cx: &Cx, outside: &dyn Outside, url: &str, dry: bool) -> Response {
    let json = match read_sheet(cx, outside, url).await {
        Ok(json) => json,
        Err(refused) => return refused,
    };
    let rows = match parse_sheet(&json) {
        Ok(Some(rows)) => rows,
        Ok(None) => {
            let body = json!({ "ok": false, "error": "source_failure" });
            return answer(StatusCode::BAD_GATEWAY, body);
        }
        Err(error) => return unhandled(outside, error.to_string()),
    };
    if COFFEE_ROWS.is_empty() {
        return unhandled(outside, "coffee-rows.json cannot be read".to_owned());
    }
    let lots = match outside.lots(cx).await {
        Ok(lots) => lots,
        Err(error) => return unhandled(outside, error.to_string()),
    };
    // Only an active lot is repriced; a hidden, sold or removed one is skipped quietly.
    let (live, rest): (Vec<Lot>, Vec<Lot>) =
        lots.into_iter().partition(|lot| lot.status == "active");
    let not_live: HashSet<String> = rest.into_iter().map(|lot| lot.id).collect();
    let current: HashMap<String, Option<f64>> = live
        .into_iter()
        .map(|lot| (lot.id, Some(lot.price)))
        .collect();
    let Some(today) = ict_day(DbTime::now().millis() as f64) else {
        return unhandled(outside, "RangeError: Invalid time value".to_owned());
    };
    let plan = plan_sync(&rows, &current, &today, &not_live);
    if dry {
        let plan: Vec<Value> = plan.iter().map(PlanItem::to_json).collect();
        return answer(
            StatusCode::OK,
            json!({ "ok": true, "dry": true, "plan": plan }),
        );
    }
    write(cx, outside, &plan).await
}

/// One lot after another, in the order of the plan; one lot's failure is its own.
async fn write(cx: &Cx, outside: &dyn Outside, plan: &[PlanItem]) -> Response {
    let mut updated = Vec::new();
    let mut ok = true;
    for item in plan {
        let &PlanItem::Update {
            listing_id,
            from,
            to,
            ..
        } = item
        else {
            continue;
        };
        let context = json!({ "job": "coffee-prices", "listingId": listing_id });
        match outside.update(cx, listing_id, to).await {
            Ok(r) if r["ok"] == Value::Bool(true) => {
                updated
                    .push(json!({ "listingId": listing_id, "ok": true, "from": from, "to": to }));
            }
            Ok(r) => {
                ok = false;
                let code = r["error"].as_str().unwrap_or("undefined");
                updated.push(json!({ "listingId": listing_id, "ok": false, "error": code }));
                let mut context = context;
                if let (Some(context), Some(detail)) = (context.as_object_mut(), r.get("detail")) {
                    context.insert("detail".into(), detail.clone());
                }
                outside.log(format!("coffee-prices: update refused ({code})"), context);
            }
            Err(error) => {
                ok = false;
                updated.push(
                    json!({ "listingId": listing_id, "ok": false, "error": "internal_error" }),
                );
                outside.log(error.to_string(), context);
            }
        }
    }
    let mut skipped = Vec::new();
    let mut alerts = Vec::new();
    for item in plan {
        if let PlanItem::Skip { reason, .. } = item
            && *reason != crate::coffee_sync::SkipReason::Unchanged
        {
            skipped.push(item.to_json());
            if reason.alerts() {
                alerts.push(item.to_json());
            }
        }
    }
    if !alerts.is_empty() {
        ok = false;
        let message = format!("coffee-prices: {} lot(s) need a look", alerts.len());
        outside.log(message, json!({ "job": "coffee-prices", "alerts": alerts }));
    }
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    answer(
        status,
        json!({ "ok": ok, "updated": updated, "skipped": skipped }),
    )
}

async fn get_coffee_prices(
    cx: Cx,
    outside: Arc<dyn Outside>,
    url: Arc<str>,
    headers: HeaderMap,
    query: Option<String>,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    // The mark is put back: `??dry=0` has the name `?dry` (a 400), and `parse_query` drops one leading `?`.
    let query = format!("?{}", query.unwrap_or_default());
    let Some(dry) = read_dry_run(&query) else {
        return ApiError::bad_request().into_response();
    };
    // A caller that gives up does not stop a run halfway through the lots.
    let db = cx.db.clone();
    let done: Result<Response, DbError> = db
        .run_to_end(async move { Ok(run(&cx, outside.as_ref(), &url, dry).await) })
        .await;
    done.unwrap_or_else(|error| {
        let context = json!({ "op": "route.unhandled", "path": PATH, "method": "GET" });
        App.log(error.to_string(), context);
        ApiError::internal().into_response()
    })
}

fn router(outside: Arc<dyn Outside>, url: Arc<str>) -> Router<Cx> {
    let get = move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        get_coffee_prices(cx, outside.clone(), url.clone(), headers, query)
    };
    // HEAD is a 405 and starts nothing (decision 4).
    without_head(Router::new().route(PATH, only_get(get)))
}

pub fn routes() -> Router<Cx> {
    let url = format!("{NOTION_SITE}/api/v3/queryCollection?src=initial_load");
    router(Arc::new(App), url.into())
}

#[cfg(test)]
#[path = "cron_coffee_prices_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
