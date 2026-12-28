//! `src/app/api/[[...path]]/route.ts`; unit `shared:app/api/[[...path]]#1`, note `shared-app_api_path_-1.md`.
//!
//! The JSON 404 of every `/api` address that no other route takes. An agent that guesses an address must get an error it can read, not a
//! page. No session, no limit, no database and no log, on purpose: this is where scanners end up. The text names no route.

use axum::{
    Router,
    body::Body,
    http::{HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::any,
};
use eno_core::cx::Cx;
use eno_guard::{Json, bare_500};
use js_compat::{text::utf16_truncate, url::decode_component};
use serde::Serialize;
use uuid::{Builder, Uuid};

const HINT: &str = "This path does not exist. Fetch /openapi.json for the machine-readable API description, or /llms.txt for the site index.";
/// The caller wrote the path, so the answer repeats no more of it than this.
const LONGEST_PATH: usize = 200;

/// What Next says for an address it cannot decode.
const UNREADABLE: &str = "Internal Server Error";

/// The envelope of `/api/v1` and a hint. The order of the fields is the order on the wire.
#[derive(Serialize)]
struct NotFound {
    error: Detail,
}

#[derive(Serialize)]
struct Detail {
    code: &'static str,
    message: String,
    hint: &'static str,
}

/// `path` is what `nextUrl.pathname` is: still encoded, without the query.
pub fn api_not_found(method: &Method, path: &str) -> Response {
    let id = match request_id() {
        Ok(id) => id,
        Err(error) => {
            tracing::error!(%error, "no random bytes for a request id");
            return bare_500();
        }
    };
    let mut answer = if *method == Method::HEAD {
        // Next names no length here, and axum would name that of an empty body, which is not the one GET has. A stream has none to name.
        Response::new(Body::from_stream(Body::empty().into_data_stream()))
    } else {
        let path: String = path.chars().filter(|c| !c.is_ascii_control()).collect();
        let path = utf16_truncate(&path, LONGEST_PATH);
        Json(NotFound {
            error: Detail {
                code: "not_found",
                message: format!("No API route matches {method} {path}."),
                hint: HINT,
            },
        })
        .into_response()
    };
    *answer.status_mut() = StatusCode::NOT_FOUND;
    let headers = answer.headers_mut();
    // The route names it itself, so without the charset Next adds to other JSON.
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(id) = HeaderValue::try_from(id.to_string()) {
        headers.insert("x-request-id", id);
    }
    answer
}

/// Next reads every segment of an address before it runs a route. For one that is no UTF-8 it means to answer 400, has no page for that
/// (the site has no `pages` folder) and ends with this, whatever the method. Its `ETag` is left out: nobody may store the answer.
fn unreadable() -> Response {
    let headers = [
        (header::CONTENT_TYPE, "text/plain"),
        (
            header::CACHE_CONTROL,
            "private, no-cache, no-store, max-age=0, must-revalidate",
        ),
    ];
    (StatusCode::INTERNAL_SERVER_ERROR, headers, UNREADABLE).into_response()
}

/// `crypto.randomUUID()`.
fn request_id() -> Result<Uuid, getrandom::Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(Builder::from_random_bytes(bytes).into_uuid())
}

/// All seven methods the file exports. `/api/v1` gives its POST, PUT, PATCH, DELETE and OPTIONS to this, too. A method Next does not know
/// is an empty 400 there, before any handler; `eno-route.sh`, which asks with such a method, so never takes this for a route of its map.
pub async fn api_catch_all(method: Method, uri: Uri) -> Response {
    if decode_component(uri.path()).is_none() {
        return unreadable();
    }
    match method {
        Method::GET
        | Method::POST
        | Method::PUT
        | Method::PATCH
        | Method::DELETE
        | Method::HEAD
        | Method::OPTIONS => api_not_found(&method, uri.path()),
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// ⛔ Mount it only when the whole `/api` prefix is served here: until then Next answers this 404, and here it would hide a route that is
/// not ported yet.
pub fn routes() -> Router<Cx> {
    group()
}

/// Apart from [`routes`] so that a test needs no [`Cx`]. Two routes and not a fallback: any more precise route wins over them wherever it
/// is merged, and a router can have only one fallback, which the server has already.
fn group<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route("/api", any(api_catch_all))
        .route("/api/{*path}", any(api_catch_all))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{collections::HashSet, sync::Arc};

    use axum::{
        body::to_bytes,
        http::{HeaderMap, Request},
        middleware::from_fn_with_state,
    };
    use eno_guard::{Guard, Secret, Settings, as_next_sends, guard, only_get};
    use tower::{Layer, ServiceExt};

    use super::*;

    /// Kind, method, address asked, `nextUrl.pathname`, status, content type, cache control, body: what the TypeScript answered
    /// (`w/shared-app_api_path_-1/oracle/x.ts`), and for the kind "next" a built Next that never got as far (`oracle/next.cjs`).
    type Case = (
        String,
        String,
        String,
        String,
        u16,
        String,
        String,
        Option<String>,
    );

    fn cases() -> Vec<Case> {
        include_str!("../../tests/fixtures/shared-app_api_path_-1.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn text(answer: Response) -> String {
        let bytes = to_bytes(answer.into_body(), 10_000).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    async fn check(answer: Response, case: &Case, ids: &mut HashSet<String>) {
        let (from, method, asked, path, status, kind, cache, body) = case;
        let what = format!("{method} {asked:?} {path:?}");
        assert_eq!(answer.status().as_u16(), *status, "{what}");
        for (name, value) in [("content-type", kind), ("cache-control", cache)] {
            let sent: Vec<_> = answer.headers().get_all(name).iter().collect();
            assert_eq!(sent, [value], "{what}");
        }
        if from == "next" {
            assert!(!answer.headers().contains_key("x-request-id"), "{what}");
            assert_eq!(text(answer).await, body.as_deref().unwrap_or(""), "{what}");
            return;
        }
        let id = answer.headers()["x-request-id"].to_str().unwrap();
        let read = Uuid::parse_str(id).unwrap();
        assert_eq!(read.get_version_num(), 4, "{what}");
        assert_eq!(read.get_variant(), uuid::Variant::RFC4122, "{what}");
        assert_eq!(read.hyphenated().to_string(), id, "{what}");
        assert!(ids.insert(id.to_owned()), "{what}");
        assert_eq!(text(answer).await, body.as_deref().unwrap_or(""), "{what}");
    }

    /// As the server will have it: Next's part around the routes, the guard around the router.
    async fn ask(request: Request<Body>) -> Response {
        let settings = Settings {
            edge_secret: Secret::new("s3cret"),
            app_review_gates: String::new(),
        };
        let rules = Arc::new(Guard::new(settings).unwrap());
        let routes: Router = as_next_sends(group());
        let app = from_fn_with_state(rules, guard).layer(routes);
        app.oneshot(request).await.unwrap()
    }

    fn request(method: &str, path: &str, headers: &[(&str, &str)]) -> Option<Request<Body>> {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.header("host", "eno.vn").body(Body::empty()).ok()
    }

    const EDGE: (&str, &str) = ("x-eno-edge", "s3cret");

    #[tokio::test]
    async fn the_answer_is_the_one_of_the_typescript() {
        let mut ids = HashSet::new();
        for case in cases().iter().filter(|case| case.0 != "next") {
            let answer = api_not_found(&case.1.parse().unwrap(), &case.3);
            check(answer, case, &mut ids).await;
        }
    }

    #[tokio::test]
    async fn behind_the_guard_an_address_is_spelt_as_in_the_typescript() {
        let mut ids = HashSet::new();
        let mut refused = 0;
        for case in &cases() {
            let (kind, method, asked, path, ..) = case;
            let before_query = asked.split(['?', '#']).next().unwrap_or_default();
            // Redirected before any route runs, or not an address of the API at all.
            let not_ours = path.ends_with('/')
                || before_query.contains("//")
                || before_query.contains('\\')
                || !(path == "/api" || path.starts_with("/api/"));
            // The raw cases have no address. Of the rest, HTTP itself forbids some.
            if kind == "raw" || not_ours {
                continue;
            }
            let headers = [EDGE, ("x-request-id", "mine")];
            if let Some(request) = request(method, asked, &headers) {
                let answer = ask(request).await;
                let vary = answer.headers()["vary"].to_str().unwrap();
                assert!(vary.starts_with("rsc, "), "{vary}");
                refused += usize::from(kind == "next");
                check(answer, case, &mut ids).await;
            }
        }
        assert!(ids.len() > 70 && refused >= 5, "{} {refused}", ids.len());
    }

    /// The recording holds GET alone of these; Next was asked the others by hand.
    #[tokio::test]
    async fn an_address_next_cannot_decode_is_its_plain_500() {
        for method in ["GET", "HEAD", "POST", "OPTIONS", "PROPFIND"] {
            for path in [
                "/api/%zz",
                "/api/x/%E0%A4%A",
                "/api/%C0%80",
                "/api/%ED%A0%80",
                "/api/%F0%9F/%98%80",
            ] {
                let answer = ask(request(method, path, &[EDGE]).unwrap()).await;
                assert_eq!(answer.status().as_u16(), 500, "{method} {path}");
                assert_eq!(answer.headers()["content-type"], "text/plain");
                assert_eq!(answer.headers()["content-length"], "21");
                let body = text(answer).await;
                let whole = if method == "HEAD" { "" } else { UNREADABLE };
                assert_eq!(body, whole, "{method} {path}");
            }
        }
        for path in ["/api/%25", "/api/%00", "/api/%F0%9F%98%80", "/api/x?a=%zz"] {
            let answer = ask(request("GET", path, &[EDGE]).unwrap()).await;
            assert_eq!(answer.status().as_u16(), 404, "{path}");
        }
    }

    #[tokio::test]
    async fn head_names_no_length() {
        for path in ["/api", "/api/nope"] {
            let answer = ask(request("HEAD", path, &[EDGE]).unwrap()).await;
            assert_eq!(answer.status().as_u16(), 404, "{path}");
            assert!(!answer.headers().contains_key("content-length"), "{path}");
            assert_eq!(text(answer).await, "", "{path}");
        }
    }

    #[tokio::test]
    async fn what_comes_before_the_route_still_does() {
        let app = ("origin", "capacitor://localhost");
        let foreign = ("origin", "https://evil.example");
        let markdown = ("accept", "text/markdown");
        for (method, path, headers, status) in [
            ("GET", "/api/nope", vec![], 403),
            ("GET", "/api/nope/", vec![EDGE], 308),
            ("GET", "/api//nope", vec![EDGE], 308),
            ("POST", "/api/nope", vec![EDGE, foreign], 403),
            ("OPTIONS", "/api/nope", vec![EDGE, app], 204),
            ("GET", "/api/nope", vec![EDGE, app], 404),
            ("GET", "/api/nope", vec![EDGE, markdown], 404),
            ("POST", "/api/payments/stripe/webhook", vec![], 404),
        ] {
            let answer = ask(request(method, path, &headers).unwrap()).await;
            assert_eq!(answer.status().as_u16(), status, "{method} {path}");
            let own = answer.headers().contains_key("x-request-id");
            assert_eq!(own, status == 404, "{method} {path}");
        }
    }

    #[tokio::test]
    async fn a_method_next_does_not_know_is_an_empty_400() {
        for method in ["PROPFIND", "PROBE", "TRACE", "CONNECT", "get"] {
            let answer = ask(request(method, "/api/nope", &[EDGE]).unwrap()).await;
            assert_eq!(answer.status().as_u16(), 400, "{method}");
            for name in ["allow", "content-type", "cache-control", "x-request-id"] {
                assert!(!answer.headers().contains_key(name), "{method} {name}");
            }
            assert_eq!(text(answer).await, "", "{method}");
        }
    }

    #[tokio::test]
    async fn every_other_route_wins_and_what_it_lacks_ends_here() {
        let own = || only_get(async |_: HeaderMap| "own");
        let others = || {
            Router::new()
                .route("/api/listings", own())
                .route("/api/listings/{id}", own())
                .route("/api/listings/{id}/photos/{n}", own())
                .route("/api/listings/mine/list", own())
                .route("/api/v1/sandbox", own())
                .route("/api/v1/sandbox/{*path}", own())
        };
        for routes in [others().merge(group()), group().merge(others())] {
            for (path, found) in [
                ("/api/listings", true),
                ("/api/listings/7", true),
                ("/api/listings/mine", true),
                ("/api/listings/mine/list", true),
                ("/api/listings/mine/photos/1", true),
                ("/api/v1/sandbox", true),
                ("/api/v1/sandbox/a/b", true),
                ("/api/listings/mine/lis", false),
                ("/api/listings/7/photos", false),
                ("/api/listings/7/photos/1/x", false),
                ("/api/listing", false),
                ("/api/v1", false),
                ("/api/v1/sandbo", false),
                ("/api", false),
            ] {
                let ask = async |method| {
                    let request = request(method, path, &[]).unwrap();
                    let answer = routes.clone().oneshot(request).await.unwrap();
                    (answer.status().as_u16(), text(answer).await)
                };
                let (status, body) = ask("GET").await;
                let (put, _) = ask("PUT").await;
                if found {
                    assert_eq!((status, body.as_str(), put), (200, "own", 405), "{path}");
                } else {
                    let message = format!("\"No API route matches GET {path}.\"");
                    assert!(body.contains(&message), "{path}: {body}");
                    assert_eq!((status, put), (404, 404), "{path}");
                }
            }
            for path in ["/apis", "/", "/API/nope"] {
                let request = request("GET", path, &[]).unwrap();
                let answer = routes.clone().oneshot(request).await.unwrap();
                assert!(!answer.headers().contains_key("x-request-id"), "{path}");
            }
        }
    }
}
