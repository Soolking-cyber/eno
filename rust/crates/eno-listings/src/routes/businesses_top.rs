//! `src/app/api/businesses/top/route.ts`; unit `area:businesses#1`, note `area-businesses-1.md`.
//!
//! "Outstanding businesses", public: no caller, no limit and no query is read. The read is `business_rail`'s.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Extension, Router,
    extract::State,
    http::{HeaderValue, Method, header},
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use eno_base::{
    edition::EditionConfig,
    log::{ErrorInfo, log_error},
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, RequestMemo},
};
use eno_guard::{ApiError, Json, only_get};
use serde::Serialize;

use crate::{business_rail::top_business_listings, rail_listing::RailListing};

const PATH: &str = "/api/businesses/top";
const CACHE: &str = "public, max-age=120, s-maxage=300, stale-while-revalidate=900";

/// The one [`EditionScope`] of the route, made on the first request: [`Cx`] has no place for it.
type Scope = Arc<OnceLock<EditionScope>>;

#[derive(Serialize)]
struct TopBusinesses {
    listings: Vec<RailListing>,
}

pub fn routes() -> Router<Cx> {
    Router::new().route(PATH, methods())
}

fn methods() -> MethodRouter<Cx> {
    only_get(top).layer(Extension(Scope::default()))
}

async fn top(
    State(cx): State<Cx>,
    Extension(scope): Extension<Scope>,
    method: Method,
) -> Result<Response, ApiError> {
    let listings = read(&cx, &scope)
        .await
        .map_err(|error| failed(&error, &method))?;
    let cache = [(header::CACHE_CONTROL, HeaderValue::from_static(CACHE))];
    Ok((cache, Json(TopBusinesses { listings })).into_response())
}

async fn read(cx: &Cx, scope: &Scope) -> Result<Vec<RailListing>, Error> {
    let scope = match scope.get() {
        Some(scope) => scope,
        None => {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
                .map_err(Error::Other)?;
            scope.get_or_init(|| EditionScope::new(cx.db.clone(), &edition))
        }
    };
    top_business_listings(&cx.db, scope, Some(&RequestMemo::new())).await
}

/// What `route()` does with an error: the log gets the cause, the visitor `internal_error`.
fn failed(error: &Error, method: &Method) -> ApiError {
    let mut context = serde_json::Map::new();
    context.insert("op".to_owned(), "route.unhandled".into());
    context.insert("path".to_owned(), PATH.into());
    context.insert("method".to_owned(), method.as_str().into());
    log_error(
        ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        },
        context,
    );
    ApiError::internal()
}

#[cfg(test)]
#[path = "businesses_top_tests.rs"]
mod tests;
