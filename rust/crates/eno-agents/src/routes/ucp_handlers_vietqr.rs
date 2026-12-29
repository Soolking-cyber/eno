//! `src/app/api/ucp/handlers/vietqr/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! The `spec` page of the payment handler `vn.eno.vietqr`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::only_get;
use eno_oauth::protected_resource::Site;

use crate::ucp_vietqr_handler::vietqr_spec;

fn answer(spec: String) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
        (header::CACHE_CONTROL, "public, max-age=300"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    (headers, spec).into_response()
}

pub fn routes() -> Router<Cx> {
    let get = async |State(cx): State<Cx>| answer(vietqr_spec(&Site::from_config(&cx.config)));
    Router::new().route("/api/ucp/handlers/vietqr", only_get(get))
}
