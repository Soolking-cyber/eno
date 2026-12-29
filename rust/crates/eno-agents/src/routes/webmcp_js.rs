//! `src/app/webmcp.js/route.ts`; unit `area:page-webmcp_js#1`, note `area-page-webmcp_js-1.md`.
#![warn(clippy::all, clippy::todo)]

use axum::Router;
use eno_core::cx::Cx;
use eno_guard::only_get;

use crate::webmcp_script::webmcp_js;

pub fn routes() -> Router<Cx> {
    group()
}

/// Apart from [`routes`] so that a test needs no [`Cx`].
fn group<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new().route("/webmcp.js", only_get(webmcp_js))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode, header},
    };
    use tower::ServiceExt;

    use super::*;

    /// The body the TypeScript route answered (`w/area-page-webmcp_js-1/oracle/x.ts`).
    const SERVED: &str = include_str!("../../tests/fixtures/area-page-webmcp_js-1.js");

    async fn ask(method: Method, address: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(address)
            .body(Body::empty())
            .unwrap();
        let answer = group::<()>().oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap().to_vec();
        (parts.status, parts.headers, body)
    }

    #[tokio::test]
    async fn get_answers_what_typescript_answered() {
        for address in ["/webmcp.js", "/webmcp.js?v=1&x"] {
            let (status, headers, body) = ask(Method::GET, address).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(std::str::from_utf8(&body).unwrap(), SERVED);
            assert_eq!(
                headers[header::CONTENT_TYPE],
                "application/javascript; charset=utf-8"
            );
            assert_eq!(
                headers[header::CACHE_CONTROL],
                "public, max-age=300, s-maxage=3600"
            );
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(headers.get_all(header::CONTENT_TYPE).iter().count(), 1);
        }
    }

    #[tokio::test]
    async fn the_other_methods() {
        let (status, _, body) = ask(Method::HEAD, "/webmcp.js").await;
        assert_eq!((status, body.len()), (StatusCode::OK, 0));
        let (status, headers, _) = ask(Method::OPTIONS, "/webmcp.js").await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(headers.contains_key(header::ALLOW));
        let (status, _, body) = ask(Method::POST, "/webmcp.js").await;
        assert_eq!((status, body.len()), (StatusCode::METHOD_NOT_ALLOWED, 0));
    }
}
