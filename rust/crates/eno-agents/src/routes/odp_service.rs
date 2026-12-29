//! `src/app/api/odp/service/route.ts`; unit `area:odp#1`, note `area-odp-1.md`.
//!
//! Also served at `/.well-known/odp`, by the guard's rewrite.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Extension, State},
    http::HeaderMap,
};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use eno_oauth::protected_resource::Site;

use crate::odp_http::{odp_get, odp_options};
use crate::odp_service::service_document;

pub fn routes() -> Router<Cx> {
    let methods = exports()
        .get(
            async |State(cx): State<Cx>,
                   Extension(ClientIp(ip)): Extension<ClientIp>,
                   headers: HeaderMap| {
                let origin = Site::from_config(&cx.config).issuer;
                let run = async { Ok(Some(service_document(&origin))) };
                odp_get(&cx.db, &ip, &headers, 14_400, run).await
            },
        )
        .options(async || odp_options())
        .done();
    Router::new().route("/api/odp/service", methods)
}
