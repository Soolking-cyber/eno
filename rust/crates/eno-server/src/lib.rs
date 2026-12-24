//! The eno.vn axum service. Routes are added one group at a time; nginx decides which paths reach this process.

mod health;
mod serve;

use std::any::Any;

use axum::{
    Router,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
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

/// A path nginx sent here by mistake. The body names no route and no version.
async fn not_found() -> Response {
    no_store(StatusCode::NOT_FOUND.into_response())
}

// The panic value is dropped here: it can hold request data. The hook in main.rs logs where it happened.
fn internal_error(_panic: Box<dyn Any + Send>) -> Response {
    no_store((StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error").into_response())
}

/// Turns a panic in any of these routes into a 500 for that request; the process and other requests go on.
pub fn guarded(routes: Router) -> Router {
    routes.layer(CatchPanicLayer::custom(internal_error))
}

pub fn app() -> Router {
    guarded(
        Router::new()
            .route("/healthz", get(health::healthz))
            .route("/readyz", get(health::readyz))
            .route("/api/rs/healthz", get(health::public_healthz))
            .fallback(not_found),
    )
}
