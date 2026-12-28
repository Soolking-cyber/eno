//! `src/app/api/well-known/api-catalog/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! RFC 9727: where the APIs of this site and their documents are.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, exports};
use eno_oauth::{
    api_catalog::{API_CATALOG_MEDIA_TYPE, api_catalog},
    discovery_links::{doc_paths, doc_url},
    protected_resource::Site,
};

const CORS: [(HeaderName, &str); 3] = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS"),
    (header::ACCESS_CONTROL_EXPOSE_HEADERS, "Link"),
];

/// Also for HEAD: axum leaves the body out.
async fn get(State(cx): State<Cx>) -> Response {
    let site = Site::from_config(&cx.config);
    let own = doc_url(&site.issuer, doc_paths::API_CATALOG);
    let headers = [
        (header::CONTENT_TYPE, API_CATALOG_MEDIA_TYPE.to_owned()),
        (header::LINK, format!("<{own}>; rel=\"api-catalog\"")),
        (header::CACHE_CONTROL, "public, max-age=3600".to_owned()),
    ];
    (headers, CORS, Json(api_catalog(&site))).into_response()
}

async fn options() -> Response {
    let keep = [(header::ACCESS_CONTROL_MAX_AGE, "86400")];
    (StatusCode::NO_CONTENT, CORS, keep).into_response()
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(options).done();
    Router::new().route("/api/well-known/api-catalog", methods)
}
