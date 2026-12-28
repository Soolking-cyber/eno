//! `src/app/api/v1/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The address of the API itself, which its documents name: GET is [`super::v1_status`], from the same budget. Any other method gets the
//! JSON 404 of an address nobody serves, not the empty 405 of a route that lacks it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, routing::any};
use eno_core::cx::Cx;

use super::{path::api_catch_all, v1_status::status};

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1", any(api_catch_all).get(status))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "v1_tests.rs"]
mod tests;
