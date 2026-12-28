//! `src/app/api/mcp/clients/grok/route.ts`; unit `area:mcp#1`, note `area-mcp-1.md`.
//!
//! A client metadata document. Nothing is read from the request.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::oauth::OAuth;

/// `OAUTH_ISSUER` and what goes with it.
pub(crate) fn oauth(cx: &Cx) -> OAuth {
    let url = cx.config.get("NEXT_PUBLIC_APP_URL");
    OAuth::new(url.unwrap_or("https://eno.vn"), None)
}

async fn get(State(cx): State<Cx>) -> Response {
    let headers = [
        (header::CACHE_CONTROL, "public, max-age=3600"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    (headers, Json(oauth(&cx).grok_client_document())).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/mcp/clients/grok", only_get(get))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{body::Body, http::Request};
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;
    use crate::routes::mcp_docs::tests::{cx, read};

    /// Both client documents against what TypeScript answered.
    #[tokio::test]
    async fn documents_as_typescript() {
        let router = routes().merge(crate::routes::mcp_clients_grok_build::routes());
        let router = router.with_state(cx("postgres://nobody@127.0.0.1:9/none"));
        let rows = include_str!("../../tests/fixtures/mcp_clients.jsonl");
        assert_eq!(rows.lines().count(), 2);
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let path = row["path"].as_str().unwrap();
            let request = Request::get(path).body(Body::empty()).unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            read(response).await.assert_is(&row);
            let request = Request::options(path).body(Body::empty()).unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), 204);
            assert_eq!(response.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
        }
    }
}
