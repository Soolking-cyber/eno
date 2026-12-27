//! `src/app/ads.txt/route.ts`; unit `shared:app/ads.txt#1`, note `shared-app_ads_txt-1.md`.
//!
//! The sellers allowed to sell ads on eno.vn (ads.txt 1.1). AdSense reads it as proof of ownership, so no byte may change. The 404 of a
//! services build is not ported: this server is the marketplace's alone.

use axum::{Router, http::header, response::IntoResponse};
use eno_guard::only_get;

/// Google's line for the eno.vn AdSense account. `/app-ads.txt` answers with the same.
pub const ADS_TXT: &str = "google.com, pub-8024177228787683, DIRECT, f08c47fec0942fa0\n";

/// `GET`: the same answer for every request.
pub async fn ads_txt() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        ADS_TXT,
    )
}

pub fn routes() -> Router {
    Router::new().route("/ads.txt", only_get(ads_txt))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request},
        response::Response,
    };
    use eno_guard::as_next_sends;
    use serde::Deserialize;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript `GET` answers, from `export.ts`.
    #[derive(Deserialize)]
    struct Recorded {
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
    }

    fn recorded() -> Recorded {
        let text = include_str!("../../../../contract/fixed-answers.json");
        let mut all: BTreeMap<String, Recorded> = serde_json::from_str(text).unwrap();
        all.remove("/ads.txt").unwrap()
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

    /// The headers of the handler, each exactly once, and nothing that would say the body is partial or kept.
    fn check_headers(answer: &Response) {
        let recorded = recorded();
        assert_eq!(answer.status().as_u16(), recorded.status);
        for (name, value) in &recorded.headers {
            let sent: Vec<_> = answer.headers().get_all(name).iter().collect();
            assert_eq!(sent, [value.as_str()], "{name}");
        }
        let vary = answer.headers()[header::VARY].to_str().unwrap();
        assert!(vary.ends_with(", Accept-Encoding"), "{vary}");
        for absent in [header::ETAG, header::SET_COOKIE] {
            assert!(!answer.headers().contains_key(&absent), "{absent}");
        }
    }

    async fn body(answer: Response) -> Vec<u8> {
        to_bytes(answer.into_body(), 1000).await.unwrap().to_vec()
    }

    #[test]
    fn the_line_is_the_one_of_the_typescript() {
        assert_eq!(ADS_TXT, recorded().body);
        assert_eq!(ADS_TXT.len(), 59);
    }

    #[tokio::test]
    async fn get_answers_the_same_whatever_the_request_says() {
        let requests: [(&str, &[(&str, &str)]); 9] = [
            ("/ads.txt", &[]),
            ("/ads.txt?x=1", &[]),
            ("/ads.txt?%zz&&=", &[]),
            ("/ads.txt", &[("accept-encoding", "gzip, br")]),
            ("/ads.txt", &[("accept", "text/markdown")]),
            ("/ads.txt", &[("range", "bytes=0-3")]),
            ("/ads.txt", &[("if-none-match", "*")]),
            ("/ads.txt", &[("rsc", "1")]),
            ("/ads.txt", &[("cookie", "a=b; ;=")]),
        ];
        for (uri, headers) in requests {
            let packed = headers.iter().any(|(name, _)| *name == "accept-encoding");
            let answer = ask(Method::GET, uri, headers).await;
            check_headers(&answer);
            // Next compresses a short text too.
            assert_eq!(
                answer.headers().contains_key(header::CONTENT_ENCODING),
                packed
            );
            let got = body(answer).await;
            if packed {
                assert!(got.starts_with(b"\x1f\x8b"), "{uri}");
            } else {
                assert_eq!(got, recorded().body.as_bytes(), "{uri}");
            }
        }
    }

    #[tokio::test]
    async fn head_is_get_without_the_body() {
        let answer = ask(Method::HEAD, "/ads.txt", &[]).await;
        check_headers(&answer);
        assert!(body(answer).await.is_empty());
    }

    #[tokio::test]
    async fn other_methods_change_nothing_and_other_spellings_are_not_here() {
        let options = ask(Method::OPTIONS, "/ads.txt", &[]).await;
        assert_eq!(options.status().as_u16(), 204);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let answer = ask(method.clone(), "/ads.txt", &[]).await;
            assert_eq!(answer.status().as_u16(), 405, "{method}");
            assert!(body(answer).await.is_empty(), "{method}");
        }
        for uri in ["/Ads.txt", "/ads.txt/", "/en/ads.txt", "/app-ads.txt"] {
            let answer = ask(Method::GET, uri, &[]).await;
            assert_eq!(answer.status().as_u16(), 404, "{uri}");
        }
    }
}
