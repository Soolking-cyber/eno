//! `src/app/openapi.json/route.ts`; unit `area:page-openapi_json#1`, note `area-page-openapi_json-1.md`.
//!
//! The conventional address of the partner API's OpenAPI description, where tools and agents look first. The document is that of
//! `/api/v1/openapi.json` (`eno_partner::routes::v1_openapi_json`), so the two cannot drift; only `Cache-Control` differs.
#![warn(clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_guard::{JSON_CONTENT_TYPE, only_get};
use eno_partner::routes::v1_openapi_json::openapi_full;

pub fn routes() -> Router {
    Router::new().route("/openapi.json", only_get(openapi_json))
}

/// `GET`: the same answer for every request. A day at the shared cache, so a change of the description shows the same day.
async fn openapi_json() -> Response {
    let headers = [
        (header::CONTENT_TYPE, JSON_CONTENT_TYPE),
        (
            header::CACHE_CONTROL,
            "public, max-age=0, s-maxage=86400, stale-while-revalidate=604800",
        ),
    ];
    (headers, openapi_full()).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, Bytes, to_bytes},
        http::{Method, Request},
    };
    use eno_guard::as_next_sends;
    use serde::Deserialize;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    const PATH: &str = "/openapi.json";

    /// What the TypeScript `GET` answered (`w/area-page-openapi_json-1/oracle/x.ts`), without the body: that is the contract
    /// file, which `scripts/contract/export.ts --check` holds to the TypeScript.
    #[derive(Deserialize)]
    struct Recorded {
        status: u16,
        headers: BTreeMap<String, String>,
    }

    fn recorded() -> Recorded {
        let text = include_str!("../../tests/fixtures/area-page-openapi_json-1.json");
        serde_json::from_str(text).unwrap()
    }

    async fn ask(method: Method, uri: &str, headers: &[(&str, &str)]) -> Response {
        let mut request = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let routes: Router = as_next_sends(routes());
        let request = request.body(Body::empty()).unwrap();
        routes.oneshot(request).await.unwrap()
    }

    async fn body(answer: Response) -> Bytes {
        to_bytes(answer.into_body(), 1 << 20).await.unwrap()
    }

    /// Status, and each header of the handler exactly once.
    fn check_headers(answer: &Response) {
        let recorded = recorded();
        assert_eq!(answer.status().as_u16(), recorded.status);
        for (name, value) in &recorded.headers {
            let sent: Vec<_> = answer.headers().get_all(name).iter().collect();
            assert_eq!(sent, [value.as_str()], "{name}");
        }
    }

    #[tokio::test]
    async fn get_answers_the_same_whatever_the_request_says() {
        let requests: [(&str, &[(&str, &str)]); 8] = [
            (PATH, &[]),
            ("/openapi.json?x=1&%zz", &[]),
            (PATH, &[("accept", "text/plain")]),
            (PATH, &[("accept", "text/markdown")]),
            (PATH, &[("accept-encoding", "br")]),
            (PATH, &[("range", "bytes=0-3")]),
            (PATH, &[("if-none-match", "*")]),
            (PATH, &[("origin", "capacitor://localhost")]),
        ];
        for (uri, headers) in requests {
            let answer = ask(Method::GET, uri, headers).await;
            check_headers(&answer);
            assert!(!answer.headers().contains_key(header::CONTENT_ENCODING));
            assert!(
                !answer
                    .headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            );
            assert!(body(answer).await == openapi_full(), "{uri} {headers:?}");
        }
    }

    #[tokio::test]
    async fn the_body_is_the_partner_description_and_can_be_packed() {
        let answer = ask(Method::GET, PATH, &[]).await;
        let document: Value = serde_json::from_slice(&body(answer).await).unwrap();
        assert_eq!(document["openapi"], "3.1.0");
        assert_eq!(document["servers"][0]["url"], "https://eno.vn/api/v1");

        let packed = ask(Method::GET, PATH, &[("accept-encoding", "gzip, br")]).await;
        check_headers(&packed);
        assert_eq!(packed.headers()[header::CONTENT_ENCODING], "gzip");
        let vary = packed.headers()[header::VARY].to_str().unwrap();
        assert!(vary.ends_with(", Accept-Encoding"), "{vary}");
        assert!(body(packed).await.len() < openapi_full().len() / 4);
    }

    #[tokio::test]
    async fn other_methods_and_spellings() {
        let head = ask(Method::HEAD, PATH, &[]).await;
        check_headers(&head);
        assert!(body(head).await.is_empty());

        let options = ask(Method::OPTIONS, PATH, &[]).await;
        assert_eq!(options.status().as_u16(), 204);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");

        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let answer = ask(method.clone(), PATH, &[]).await;
            assert_eq!(answer.status().as_u16(), 405, "{method}");
            assert!(body(answer).await.is_empty(), "{method}");
        }
        for uri in ["/OpenAPI.json", "/openapi.json/", "/vi/openapi.json"] {
            let answer = ask(Method::GET, uri, &[]).await;
            assert_eq!(answer.status().as_u16(), 404, "{uri}");
        }
    }
}
