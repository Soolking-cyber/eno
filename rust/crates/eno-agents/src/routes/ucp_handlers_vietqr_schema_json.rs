//! `src/app/api/ucp/handlers/vietqr/schema.json/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! The JSON schema of the payment handler `vn.eno.vietqr`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::protected_resource::Site;
use serde_json::Value;

use crate::ucp_vietqr_handler::vietqr_schema;

/// The TypeScript answer is made by `next build`, which runs on Bun like the server: the content type is Bun's.
fn answer(schema: Value) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "public, max-age=300"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    (headers, Json(schema)).into_response()
}

pub fn routes() -> Router<Cx> {
    let get = async |State(cx): State<Cx>| answer(vietqr_schema(&Site::from_config(&cx.config)));
    Router::new().route("/api/ucp/handlers/vietqr/schema.json", only_get(get))
}
