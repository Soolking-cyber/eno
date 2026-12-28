//! `src/app/api/category-rails/route.ts`; unit `area:category-rails#1`, note `area-category-rails-1.md`.
//!
//! The home page's shelves, open to everybody, with no rate limit. ⛔ The reader's language comes from the address, never from a
//! cookie: caches keep the answer for everybody.

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{Method, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::EditionConfig,
    i18n_langs::{Language, site_lang_param},
    log::{ErrorInfo, log_error},
};
use eno_core::{
    cx::Cx,
    edition_scope::{EditionScope, RequestMemo},
};
use eno_guard::{ApiError, only_get};
use js_compat::url::Query;
use serde::Serialize;

use crate::{
    category_rails::{CategoryRailRow, RailOpts, home_category_rails},
    home_lanes::HOME_RAIL_DEPTH,
};

const PATH: &str = "/api/category-rails";
/// What `NextResponse.json` sets on Bun, which the live site runs on.
const JSON: &str = "application/json;charset=utf-8";
const CACHE: &str = "public, max-age=120, s-maxage=300, stale-while-revalidate=900";

#[derive(Serialize)]
struct Body {
    rails: Vec<CategoryRailRow>,
}

pub fn routes() -> Router<Cx> {
    // One scope for the life of the router: it remembers the teachers' category.
    let scope: Arc<OnceLock<EditionScope>> = Arc::default();
    Router::new().route(
        PATH,
        only_get(
            move |State(cx): State<Cx>, method: Method, RawQuery(query): RawQuery| async move {
                match shelves(&scope, &cx, query.as_deref()).await {
                    Ok(body) => (
                        [(header::CONTENT_TYPE, JSON), (header::CACHE_CONTROL, CACHE)],
                        body,
                    )
                        .into_response(),
                    Err(message) => failed(message, &method),
                }
            },
        ),
    )
}

/// The language asked for, and whether the shelves are read as deep as the home page reads them. Of a name that comes twice
/// the first counts.
fn parse(query: Option<&str>) -> (Option<Language>, bool) {
    // `new URL(…).searchParams` drops the one `?` before the query, and no second one.
    let query = Query::parse(&format!("?{}", query.unwrap_or_default()));
    // Only this one value: every other variant would be one more entry in the caches.
    let deep = query.get("depth") == Some(HOME_RAIL_DEPTH.to_string().as_str());
    (site_lang_param(query.get("lang")), deep)
}

/// The body of the answer. The error is for the log.
async fn shelves(
    scope: &OnceLock<EditionScope>,
    cx: &Cx,
    query: Option<&str>,
) -> Result<String, String> {
    let (lang, deep) = parse(query);
    let scope = match scope.get() {
        Some(scope) => scope,
        None => {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
            scope.get_or_init(|| EditionScope::new(cx.db.clone(), &edition))
        }
    };
    let mut opts = RailOpts::default();
    if deep {
        opts.per_rail = HOME_RAIL_DEPTH;
    }
    let memo = RequestMemo::new();
    let lang = lang.map(Language::as_str);
    let rails = home_category_rails(&cx.db, scope, Some(&memo), lang, opts)
        .await
        .map_err(|error| error.to_string())?;
    js_compat::json::stringify(&Body { rails }).map_err(|error| error.to_string())
}

/// What `route()` does with an error: the log gets the cause, the visitor `internal_error` with no `Cache-Control`.
fn failed(message: String, method: &Method) -> Response {
    let mut context = serde_json::Map::new();
    context.insert("op".to_owned(), "route.unhandled".into());
    context.insert("path".to_owned(), PATH.into());
    context.insert("method".to_owned(), method.as_str().into());
    log_error(
        ErrorInfo {
            name: None,
            message,
            stack: None,
        },
        context,
    );
    ApiError::internal().into_response()
}

#[cfg(test)]
#[path = "category_rails_tests.rs"]
mod tests;
