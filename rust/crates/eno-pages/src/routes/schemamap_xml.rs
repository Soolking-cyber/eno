//! `src/app/schemamap.xml/route.ts`; unit `area:page-schemamap_xml#1`, note `area-page-schemamap_xml-1.md`.
//!
//! The NLWeb Schema Map: one `<url>`, the site's structured-data feed. `export const revalidate` is Next's cache of an answer that
//! never changes while the service runs, so there is none here.
#![warn(clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::md_markdown_response::site_origin;
use eno_guard::only_get;
use eno_listings::schema_feed::schemamap_xml;

pub fn routes() -> Router {
    Router::new().route("/schemamap.xml", only_get(schemamap))
}

/// `GET`: the same answer for every request.
async fn schemamap() -> Response {
    answer(site_origin())
}

/// The headers are those of `xmlResponse` (`src/lib/sitemap.ts`).
fn answer(origin: &str) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
            (
                header::CACHE_CONTROL,
                "public, s-maxage=3600, stale-while-revalidate=600",
            ),
        ],
        schemamap_xml(origin),
    )
        .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode},
    };
    use eno_base::md_markdown_response::site_origin_from;
    use eno_guard::as_next_sends;
    use serde::Deserialize;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript `GET` answered for each `NEXT_PUBLIC_APP_URL` (`w/area-page-schemamap_xml-1/oracle/x.ts`).
    #[derive(Deserialize)]
    struct Case {
        app_url: Option<String>,
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
    }

    fn recorded() -> Vec<Case> {
        include_str!("../../tests/fixtures/area-page-schemamap_xml-1.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn ask(request: Request<Body>) -> Response {
        as_next_sends(routes()).oneshot(request).await.unwrap()
    }

    fn request(method: Method, uri: &str) -> Request<Body> {
        let request = Request::builder().method(method).uri(uri);
        request.body(Body::empty()).unwrap()
    }

    async fn text_of(answer: Response) -> String {
        let bytes = to_bytes(answer.into_body(), 100_000).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// Today's TypeScript, for the site's own address.
    #[tokio::test]
    async fn the_answer_is_that_of_the_contract() {
        #[derive(Deserialize)]
        struct Answer {
            status: u16,
            headers: BTreeMap<String, String>,
            body: String,
        }
        let text = include_str!("../../../../contract/fixed-answers.json");
        let mut all: BTreeMap<String, Answer> = serde_json::from_str(text).unwrap();
        let wanted = all.remove("/schemamap.xml").unwrap();
        let got = answer("https://eno.vn");
        assert_eq!(got.status().as_u16(), wanted.status);
        for (name, value) in &wanted.headers {
            assert_eq!(&got.headers()[name.as_str()], value, "{name}");
        }
        assert_eq!(text_of(got).await, wanted.body);
    }

    #[tokio::test]
    async fn get_answers_as_the_typescript_does() {
        let cases = recorded();
        assert_eq!(cases.len(), 21);
        for case in cases {
            let app_url = case.app_url.as_deref();
            let origin = site_origin_from(app_url, Some("marketplace"));
            let answer = answer(&origin);
            assert_eq!(answer.status().as_u16(), case.status, "{app_url:?}");
            for (name, value) in &case.headers {
                assert_eq!(&answer.headers()[name.as_str()], value, "{app_url:?}");
            }
            assert_eq!(text_of(answer).await, case.body, "{app_url:?}");
        }
    }

    #[tokio::test]
    async fn the_request_changes_nothing_and_even_a_short_answer_is_compressed() {
        let usual = &recorded()[0];
        let asked = Request::builder()
            .uri("/schemamap.xml?x=1&y=%ZZ")
            .header("cookie", "a=b; lang=vi")
            .body(Body::empty())
            .unwrap();
        let answer = ask(asked).await;
        assert!(!answer.headers().contains_key(header::CONTENT_ENCODING));
        let vary = answer.headers()[header::VARY].to_str().unwrap();
        assert!(vary.ends_with(", Accept-Encoding"), "{vary}");
        assert_eq!(usual.body.len(), 290);
        assert_eq!(text_of(answer).await, usual.body);

        let asked = Request::builder()
            .uri("/schemamap.xml")
            .header("accept-encoding", "gzip")
            .body(Body::empty())
            .unwrap();
        assert_eq!(ask(asked).await.headers()[header::CONTENT_ENCODING], "gzip");
    }

    #[tokio::test]
    async fn the_other_methods_are_answered_as_next_answers_them() {
        let head = ask(request(Method::HEAD, "/schemamap.xml")).await;
        assert_eq!(head.status(), StatusCode::OK);
        for (name, value) in &recorded()[0].headers {
            assert_eq!(&head.headers()[name.as_str()], value);
        }
        assert_eq!(text_of(head).await, "");

        let options = ask(request(Method::OPTIONS, "/schemamap.xml")).await;
        assert_eq!(options.status(), StatusCode::NO_CONTENT);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");

        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let refused = ask(request(method, "/schemamap.xml")).await;
            assert_eq!(refused.status(), StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(text_of(refused).await, "");
        }
    }
}
