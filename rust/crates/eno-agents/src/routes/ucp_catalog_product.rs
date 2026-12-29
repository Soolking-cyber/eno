//! `src/app/api/ucp/catalog/product/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{Extension, Router, body::Body, extract::State, http::HeaderMap};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use eno_listings::semantic_rank::Engine;

use crate::ucp_catalog::{Catalog, UCP_LOOKUP, ucp_product};
use crate::ucp_http::{catalog_options, ucp_post};

pub fn routes<E: Engine>(catalog: Arc<Catalog<E>>) -> Router<Cx> {
    let post = async move |State(cx): State<Cx>,
                           Extension(ClientIp(ip)): Extension<ClientIp>,
                           headers: HeaderMap,
                           body: Body| {
        let run = |body| async move { ucp_product(&catalog, &body).await };
        ucp_post(&cx, &ip, &headers, body, UCP_LOOKUP, run).await
    };
    let methods = exports().options(catalog_options).post(post).done();
    Router::new().route("/api/ucp/catalog/product", methods)
}
