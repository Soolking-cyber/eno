//! `src/app/api/mcp/ads/server-card/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_read_capped::header_text;
use eno_core::cx::Cx;
use eno_guard::exports;

use crate::mcp_ads_server_card::ads_server_card;
use crate::mcp_search_server_card::{SEARCH_CARD_TYPE, accepts_card_type};
use crate::routes::mcp_clients_grok::oauth;

const CORS: [(header::HeaderName, &str); 3] = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS"),
    (header::ACCESS_CONTROL_ALLOW_HEADERS, "Content-Type"),
];

/// Whether this caller asked for the card's own content type.
pub(crate) fn wants_card_type(headers: &HeaderMap) -> bool {
    accepts_card_type(&header_text(headers, "accept").unwrap_or_default())
}

/// The answer of both server cards; `card_type` picks the label, the bytes are the same.
pub(crate) fn card_response(card_type: bool, body: Bytes) -> Response {
    let kind = if card_type {
        SEARCH_CARD_TYPE
    } else {
        "application/json"
    };
    let own = [
        (header::CONTENT_TYPE, format!("{kind}; charset=utf-8")),
        (header::VARY, "Accept".to_owned()),
    ];
    (own, CORS, body).into_response()
}

pub(crate) async fn options() -> Response {
    (StatusCode::NO_CONTENT, CORS).into_response()
}

async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    let body = ads_server_card(oauth(&cx).issuer());
    card_response(wants_card_type(&headers), body)
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(options).done();
    Router::new().route("/api/mcp/ads/server-card", methods)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use axum::{body::Body, http::Request};
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::routes::mcp_docs::tests::{cx, read};

    pub(crate) fn recorded(card: &str) -> Vec<Value> {
        include_str!("../../tests/fixtures/mcp_cards.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|row| row["card"] == card)
            .collect()
    }

    /// Labels, headers and the preflight, with TypeScript's own bytes as the body.
    pub(crate) async fn answers_like(card: &str) {
        let rows = recorded(card);
        assert!(rows.len() > 5);
        for row in rows {
            let response = if row["method"] == "OPTIONS" {
                options().await
            } else {
                let kind = row["headers"]["content-type"].as_str().unwrap();
                let body = row["body"].as_str().unwrap().to_owned();
                card_response(kind.starts_with(SEARCH_CARD_TYPE), body.into())
            };
            read(response).await.assert_is(&row);
        }
    }

    /// The whole route: who gets which label, and the card's bytes.
    pub(crate) async fn route_answers_like(card: &str, router: Router<Cx>, path: &str) {
        for row in recorded(card) {
            let method = row["method"].as_str().unwrap();
            let mut request = Request::builder().method(method).uri(path);
            if let Some(accept) = row["accept"].as_str() {
                request = request.header(header::ACCEPT, accept);
            }
            let router = router
                .clone()
                .with_state(cx("postgres://nobody@127.0.0.1:9/none"));
            let response = router.oneshot(request.body(Body::empty()).unwrap()).await;
            read(response.unwrap()).await.assert_is(&row);
        }
    }

    #[tokio::test]
    async fn headers_as_typescript() {
        answers_like("ads").await;
    }

    #[tokio::test]
    #[ignore = "needs ads-server-card (area:mcp#2), not ported"]
    async fn route_as_typescript() {
        route_answers_like("ads", routes(), "/api/mcp/ads/server-card").await;
    }
}
