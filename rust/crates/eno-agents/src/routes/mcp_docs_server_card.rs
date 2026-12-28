//! `src/app/api/mcp/docs/server-card/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::State, http::HeaderMap, response::Response};
use eno_core::cx::Cx;
use eno_guard::{bare_500, exports};

use crate::mcp_docs_server_card::docs_server_card;
use crate::routes::mcp_ads_server_card::{card_response, options, wants_card_type};
use crate::routes::mcp_clients_grok::oauth;

async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    let card = docs_server_card(oauth(&cx).issuer());
    match js_compat::json::stringify(&card) {
        Ok(body) => card_response(wants_card_type(&headers), body.into()),
        Err(error) => {
            tracing::error!(%error, "the docs server card could not be written");
            bare_500()
        }
    }
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(options).done();
    Router::new().route("/api/mcp/docs/server-card", methods)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::routes::mcp_ads_server_card::tests::{answers_like, route_answers_like};

    #[tokio::test]
    async fn headers_as_typescript() {
        answers_like("docs").await;
    }

    #[tokio::test]
    async fn route_as_typescript() {
        route_answers_like("docs", routes(), "/api/mcp/docs/server-card").await;
    }
}
