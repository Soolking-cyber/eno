//! `src/app/api/mcp/search/server-card/route.ts`; unit `area:mcp#2`, note `area-mcp-2.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, body::Bytes, extract::State, http::HeaderMap, response::Response};
use eno_core::cx::Cx;
use eno_guard::{bare_500, exports};

use crate::mcp_search_server_card::search_server_card;
use crate::routes::mcp_ads_server_card::{card_response, options, wants_card_type};
use crate::routes::mcp_clients_grok::oauth;

async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    match js_compat::json::stringify(&search_server_card(oauth(&cx).issuer())) {
        Ok(card) => card_response(wants_card_type(&headers), Bytes::from(card)),
        Err(failure) => {
            tracing::error!(error = %failure, "the search server card cannot be written");
            bare_500()
        }
    }
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(options).done();
    Router::new().route("/api/mcp/search/server-card", methods)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{body::Body, http::Request};
    use serde_json::Value;
    use tower::ServiceExt;

    use crate::routes::mcp_docs::tests::{cx, read};

    #[tokio::test]
    async fn route_as_typescript() {
        let recorded = include_str!("../../tests/fixtures/mcp_search_card.jsonl");
        let mut compared = 0;
        for line in recorded.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let mut request = Request::builder()
                .method(row["method"].as_str().unwrap())
                .uri("/api/mcp/search/server-card");
            if let Some(accept) = row["accept"].as_str() {
                request = request.header("accept", accept);
            }
            let router = super::routes().with_state(cx("postgres://nobody@127.0.0.1:9/none"));
            let response = router.oneshot(request.body(Body::empty()).unwrap()).await;
            read(response.unwrap()).await.assert_is(&row);
            compared += 1;
        }
        assert!(compared > 10, "{compared}");
    }
}
