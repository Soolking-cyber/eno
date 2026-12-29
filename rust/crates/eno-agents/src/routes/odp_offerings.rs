//! `src/app/api/odp/offerings/route.ts`; unit `area:odp#1`, note `area-odp-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Extension, State},
    http::{HeaderMap, Uri},
};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use eno_listings::semantic_rank::Engine;
use eno_oauth::protected_resource::Site;

use crate::mcp_search_tools::SearchDeps;
use crate::odp_http::{odp_get, odp_options};
use crate::odp_service::{Source, list_offerings};

/// The route, over the search tool the service made at its start.
pub fn routes<E: Engine>(search: SearchDeps<E>) -> Router<Cx> {
    routes_over(search)
}

pub(crate) fn routes_over<S: Source + Clone>(source: S) -> Router<Cx> {
    let methods = exports()
        .get(
            move |State(cx): State<Cx>,
                  Extension(ClientIp(ip)): Extension<ClientIp>,
                  uri: Uri,
                  headers: HeaderMap| {
                let source = source.clone();
                async move {
                    let origin = Site::from_config(&cx.config).issuer;
                    let run = async {
                        let page = list_offerings(&source, &origin, uri.query()).await;
                        page.map(Some)
                    };
                    odp_get(&cx.db, &ip, &headers, 120, run).await
                }
            },
        )
        .options(async || odp_options())
        .done();
    Router::new().route("/api/odp/offerings", methods)
}
