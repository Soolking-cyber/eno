//! `src/app/api/v1/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The address of the API itself, which its documents name: GET is [`super::v1_status`], from the same budget. Any other method gets the
//! JSON 404 of an address nobody serves, not the empty 405 of a route that lacks it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use eno_core::cx::Cx;
use eno_guard::exports;

use super::{path::api_catch_all, v1_status::status};

pub fn routes() -> Router<Cx> {
    let route = exports()
        .get(status)
        .post(api_catch_all)
        .put(api_catch_all)
        .patch(api_catch_all)
        .delete(api_catch_all)
        .options(api_catch_all);
    Router::new().route("/api/v1", route.done())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "v1_tests.rs"]
mod tests;
