//! The eno.vn axum service. Routes are added one group at a time; nginx decides which paths reach this process.

mod health;
mod serve;

use std::{any::Any, sync::Arc};

use axum::{
    Router,
    http::{HeaderValue, StatusCode, header},
    middleware::from_fn_with_state,
    response::{IntoResponse, Response},
    routing::get,
};
use eno_guard::{Guard, Secret, Settings, guard, not_here};
use tower::Layer;
use tower_http::catch_panic::CatchPanicLayer;

pub use health::probe;
pub use serve::{DRAIN_LIMIT, Stopped, listen_addr, serve};

/// Set by the image build. `dev` on a developer's machine.
pub const BUILD_SHA: &str = match option_env!("ENO_BUILD_SHA") {
    Some(sha) => sha,
    None => "dev",
};

fn no_store(mut res: Response) -> Response {
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

// The panic value is dropped here: it can hold request data. The hook in main.rs logs where it happened.
fn internal_error(_panic: Box<dyn Any + Send>) -> Response {
    no_store((StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response())
}

/// Turns a panic in any of these routes into a 500 for that request; the process and other requests go on.
pub fn guarded(routes: Router) -> Router {
    routes.layer(CatchPanicLayer::custom(internal_error))
}

/// What the guard needs from the environment, given as a lookup so that a test needs none. `EDGE_SECRET` must be set: without
/// it anyone who reaches this port could claim any address. The gates must be named, if only as none: Next has them from its build, so
/// a server that lacks them would not notice.
pub fn settings(var: impl Fn(&str) -> Option<String>) -> Result<Settings, String> {
    let secret = var("EDGE_SECRET").as_deref().and_then(Secret::new);
    Ok(Settings {
        edge_secret: Some(secret.ok_or("EDGE_SECRET is not set")?),
        app_review_gates: var("NEXT_PUBLIC_APP_REVIEW_GATES")
            .ok_or("NEXT_PUBLIC_APP_REVIEW_GATES is not set; empty means no gate")?,
    })
}

/// Every route a visitor can reach is behind the guard. `/healthz` and `/readyz` are not: only this machine asks them.
pub fn app(rules: Guard) -> Router {
    let routes = guarded(
        Router::new()
            .route("/api/rs/healthz", get(health::public_healthz))
            .fallback(async || not_here()),
    );
    // Around the router, not `Router::layer`: the guard decides which path the router sees.
    let public = from_fn_with_state(Arc::new(rules), guard).layer(routes);
    guarded(
        Router::new()
            .route("/healthz", get(health::healthz))
            .route("/readyz", get(health::readyz))
            .fallback_service(public),
    )
}
