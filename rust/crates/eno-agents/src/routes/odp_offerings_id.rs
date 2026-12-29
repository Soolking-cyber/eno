//! `src/app/api/odp/offerings/[id]/route.ts`; unit `area:odp#1`, note `area-odp-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Extension, Path, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use eno_listings::semantic_rank::Engine;
use eno_oauth::protected_resource::Site;

use crate::mcp_search_tools::SearchDeps;
use crate::odp_http::{odp_get, odp_options};
use crate::odp_service::{Source, get_offering, read_query};

/// The route, over the search tool the service made at its start.
pub fn routes<E: Engine>(search: SearchDeps<E>) -> Router<Cx> {
    routes_over(search)
}

pub(crate) fn routes_over<S: Source + Clone>(source: S) -> Router<Cx> {
    let methods = exports()
        .get(
            move |State(cx): State<Cx>,
                  Extension(ClientIp(ip)): Extension<ClientIp>,
                  id: Result<Path<String>, PathRejection>,
                  uri: Uri,
                  headers: HeaderMap| {
                let source = source.clone();
                async move {
                    // An escape that is no text: Next refuses it before the route.
                    let Ok(Path(id)) = id else {
                        return StatusCode::BAD_REQUEST.into_response();
                    };
                    let origin = Site::from_config(&cx.config).issuer;
                    let run = async {
                        // The shared parameters are checked here too.
                        read_query(uri.query())?;
                        get_offering(&source, &origin, &id).await
                    };
                    let answer: Response = odp_get(&cx.db, &ip, &headers, 60, run).await;
                    answer
                }
            },
        )
        .options(async || odp_options())
        .done();
    Router::new().route("/api/odp/offerings/{id}", methods)
}
