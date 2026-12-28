//! `src/app/api/v1/openapi.json/route.ts`; unit `shared:app/api/v1/openapi.json#1`, note `shared-app_api_v1_openapi_json-1.md`.
//!
//! The OpenAPI description of the partner API. The text stays in TypeScript, which builds it once from constants;
//! `scripts/contract/export.ts` writes `SPEC` and `SANDBOX_SPEC` to `rust/contract/openapi.json` and `openapi-sandbox.json`, one operation
//! a line so that a change can be reviewed. Served is what `JSON.stringify` gives: the same text without those line breaks.

use std::sync::LazyLock;

use axum::{
    Router,
    body::Bytes,
    http::header,
    response::{IntoResponse, Response},
};
use eno_guard::{JSON_CONTENT_TYPE, only_get};

static FULL: LazyLock<Bytes> =
    LazyLock::new(|| compact(include_str!("../../../../contract/openapi.json")));
static SANDBOX: LazyLock<Bytes> =
    LazyLock::new(|| compact(include_str!("../../../../contract/openapi-sandbox.json")));

/// `SPEC` as JSON: the body of `/api/v1/openapi.json` and `/openapi.json`, which differ in `Cache-Control`.
pub fn openapi_full() -> Bytes {
    FULL.clone()
}

/// `SANDBOX_SPEC` as JSON: the body of `/api/v1/sandbox/openapi.json`.
pub fn openapi_sandbox() -> Bytes {
    SANDBOX.clone()
}

/// JSON without the white space between its tokens.
fn compact(json: &str) -> Bytes {
    let (mut in_string, mut escaped) = (false, false);
    let kept = json.bytes().filter(|&byte| {
        if !in_string {
            in_string = byte == b'"';
            return !byte.is_ascii_whitespace();
        }
        in_string = escaped || byte != b'"';
        escaped = !escaped && byte == b'\\';
        true
    });
    kept.collect()
}

async fn get_openapi() -> Response {
    let headers = [
        (header::CONTENT_TYPE, JSON_CONTENT_TYPE),
        (header::CACHE_CONTROL, "public, max-age=3600"),
    ];
    (headers, openapi_full()).into_response()
}

pub fn routes() -> Router {
    Router::new().route("/api/v1/openapi.json", only_get(get_openapi))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request},
    };
    use eno_guard::as_next_sends;
    use serde::Deserialize;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    const PATH: &str = "/api/v1/openapi.json";

    /// What a TypeScript `GET` answered (`w/shared-app_api_v1_openapi_json-1/oracle/x.ts`), without the body: that is
    /// the contract file, which `scripts/contract/export.ts --check` holds to the TypeScript.
    #[derive(Deserialize)]
    struct Recorded {
        path: String,
        status: u16,
        headers: BTreeMap<String, String>,
    }

    fn recorded(path: &str) -> Recorded {
        let text = include_str!("../../tests/fixtures/shared-app_api_v1_openapi_json-1.json");
        let all: Vec<Recorded> = serde_json::from_str(text).unwrap();
        all.into_iter().find(|row| row.path == path).unwrap()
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

    fn check_headers(answer: &Response) {
        let recorded = recorded(PATH);
        assert_eq!(answer.status().as_u16(), recorded.status);
        for (name, value) in &recorded.headers {
            let sent: Vec<_> = answer.headers().get_all(name).iter().collect();
            assert_eq!(sent, [value.as_str()], "{name}");
        }
    }

    #[test]
    fn the_documents_are_those_of_the_contract() {
        for (file, document) in [
            (
                include_str!("../../../../contract/openapi.json"),
                openapi_full(),
            ),
            (
                include_str!("../../../../contract/openapi-sandbox.json"),
                openapi_sandbox(),
            ),
        ] {
            let exported: Value = serde_json::from_str(file).unwrap();
            let served: Value = serde_json::from_slice(&document).unwrap();
            assert!(served == exported);
            assert!(document.starts_with(br#"{"openapi":""#));
            assert!(!document.contains(&b'\n'));
        }
    }

    #[test]
    fn only_white_space_between_tokens_goes() {
        for (laid_out, wanted) in [
            (
                "{\n \"a b\": [ 1,\n\t2 ],\r\n \"c\" : null\n}\n",
                r#"{"a b":[1,2],"c":null}"#,
            ),
            (
                r#"{ "a \" b": " \\" , "c": " \\\" d " }"#,
                r#"{"a \" b":" \\","c":" \\\" d "}"#,
            ),
            ("[ \"\" , \" é — ⚠️ \" ]", "[\"\",\" é — ⚠️ \"]"),
            ("", ""),
        ] {
            assert_eq!(compact(laid_out), wanted, "{laid_out}");
        }
    }

    #[test]
    fn the_sandbox_document_is_a_part_of_the_full_one() {
        let full: Value = serde_json::from_slice(&openapi_full()).unwrap();
        let sandbox: Value = serde_json::from_slice(&openapi_sandbox()).unwrap();
        let paths = sandbox["paths"].as_object().unwrap();
        let all = full["paths"].as_object().unwrap();
        let wanted = all.keys().filter(|path| path.starts_with("/sandbox"));
        assert!(!paths.is_empty());
        assert!(paths.keys().eq(wanted));
        for (path, item) in paths {
            assert_eq!(item, &all[path], "{path}");
        }
    }

    #[tokio::test]
    async fn get_answers_the_same_whatever_the_request_says() {
        let requests: [(&str, &[(&str, &str)]); 7] = [
            (PATH, &[]),
            ("/api/v1/openapi.json?x=1&%zz", &[]),
            (PATH, &[("accept", "text/plain")]),
            (PATH, &[("accept-encoding", "br")]),
            (PATH, &[("range", "bytes=0-3")]),
            (PATH, &[("if-none-match", "*")]),
            (PATH, &[("authorization", "Bearer eno_live_wrong")]),
        ];
        for (uri, headers) in requests {
            let answer = ask(Method::GET, uri, headers).await;
            check_headers(&answer);
            assert!(!answer.headers().contains_key(header::CONTENT_ENCODING));
            assert!(body(answer).await == openapi_full(), "{uri} {headers:?}");
        }
    }

    #[tokio::test]
    async fn gzip_is_sent_to_who_takes_it() {
        let answer = ask(Method::GET, PATH, &[("accept-encoding", "gzip, br")]).await;
        check_headers(&answer);
        assert_eq!(answer.headers()[header::CONTENT_ENCODING], "gzip");
        assert!(body(answer).await.len() < openapi_full().len() / 4);
    }

    #[tokio::test]
    async fn the_other_methods_are_those_of_next() {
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
    }
}
