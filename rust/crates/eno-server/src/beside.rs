//! One address whose methods are answered by two routers, because they need different settings or have different limits around them.

use axum::{
    Router,
    extract::{DefaultBodyLimit, MatchedPath, Request, State},
    http::{HeaderValue, Method, header},
    middleware::{Next, from_fn_with_state},
    response::Response,
};
use eno_guard::ClientIp;
use tower::ServiceExt;

/// A route as the router names it, and a method of it.
pub(crate) type Taken = &'static [(&'static str, Method)];

/// `first`, but the methods of `taken` are answered by `second`. ⛔ `first` must have every address of `taken`: one that it lacks is not here at
/// all, and `eno-route.sh on` refuses its group.
pub(crate) fn beside(first: Router, second: Router, taken: Taken) -> Router {
    first.layer(from_fn_with_state((second, taken), divide))
}

async fn divide(
    State((second, taken)): State<(Router, Taken)>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.extensions().get::<MatchedPath>();
    let path = path.map(|path| path.as_str().to_owned());
    let here: Vec<&Method> = taken
        .iter()
        .filter(|(route, _)| path.as_deref() == Some(*route))
        .map(|(_, method)| method)
        .collect();
    let asked = match *request.method() {
        // The router leaves the body of a HEAD out.
        Method::HEAD => Method::GET,
        ref method => method.clone(),
    };
    if here.contains(&&asked) {
        return match second.oneshot(anew(request)).await {
            Ok(answer) => answer,
            Err(never) => match never {},
        };
    }
    let mut answer = next.run(request).await;
    // Whoever asks which methods there are hears of both.
    if !here.is_empty()
        && let Some(allow) = answer.headers().get(header::ALLOW)
        && let Some(both) = with(allow, &here)
    {
        answer.headers_mut().insert(header::ALLOW, both);
    }
    answer
}

/// The request as it was before `first` found the address. ⛔ Its `{id}` stands among the extensions, and `second` would put a second one beside it:
/// then no route can read one. What the guard has put there comes along.
fn anew(request: Request) -> Request {
    let (mut parts, body) = request.into_parts();
    let ip = parts.extensions.get::<ClientIp>().cloned();
    parts.extensions.clear();
    if let Some(ip) = ip {
        parts.extensions.insert(ip);
    }
    let mut request = Request::from_parts(parts, body);
    // The guard's own limit is around the body itself.
    DefaultBodyLimit::disable().apply(&mut request);
    request
}

/// The list of `Allow` with these in it too, in the order Next writes it.
fn with(allow: &HeaderValue, more: &[&Method]) -> Option<HeaderValue> {
    let mut all: Vec<&str> = allow.to_str().ok()?.split(", ").collect();
    for method in more {
        all.push(method.as_str());
        if **method == Method::GET {
            all.push("HEAD");
        }
    }
    all.sort_unstable();
    all.dedup();
    HeaderValue::try_from(all.join(", ")).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        extract::Path,
        http::StatusCode,
    };
    use eno_guard::exports;

    use super::*;

    async fn ask(app: &Router, method: &str, path: &str) -> (StatusCode, String, String) {
        let request = Request::builder().method(method).uri(path);
        let request = request.body(Body::empty()).unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        let allow = answer.headers().get(header::ALLOW);
        let allow = allow.map_or("", |allow| allow.to_str().unwrap()).to_owned();
        let status = answer.status();
        let body = to_bytes(answer.into_body(), 100).await.unwrap();
        (status, allow, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn each_method_goes_to_its_router_and_allow_names_both() {
        let first = Router::new()
            .route("/x/{id}", exports().delete(async || "first").done())
            .route("/x/list", exports().get(async || "list").done())
            .route("/y", exports().post(async || "y").done());
        let second = Router::new().route(
            "/x/{id}",
            exports()
                .get(async |Path(id): Path<String>| format!("second {id}"))
                .patch(async |Path(id): Path<String>| format!("second {id}"))
                .delete(async || "never")
                .done(),
        );
        let app = beside(
            first,
            second,
            &[("/x/{id}", Method::GET), ("/x/{id}", Method::PATCH)],
        );
        let all = "DELETE, GET, HEAD, OPTIONS, PATCH";
        let said = |status, allow: &str, body: &str| (status, allow.to_owned(), body.to_owned());
        for (method, path, expected) in [
            ("GET", "/x/1", said(StatusCode::OK, "", "second 1")),
            ("HEAD", "/x/1", said(StatusCode::OK, "", "")),
            ("PATCH", "/x/1", said(StatusCode::OK, "", "second 1")),
            ("DELETE", "/x/1", said(StatusCode::OK, "", "first")),
            ("PUT", "/x/1", said(StatusCode::METHOD_NOT_ALLOWED, "", "")),
            ("OPTIONS", "/x/1", said(StatusCode::NO_CONTENT, all, "")),
            (
                "PROBE",
                "/x/1",
                said(StatusCode::METHOD_NOT_ALLOWED, all, ""),
            ),
            ("GET", "/x/list", said(StatusCode::OK, "", "list")),
            (
                "PATCH",
                "/x/list",
                said(StatusCode::METHOD_NOT_ALLOWED, "", ""),
            ),
            (
                "OPTIONS",
                "/y",
                said(StatusCode::NO_CONTENT, "OPTIONS, POST", ""),
            ),
            ("GET", "/z", said(StatusCode::NOT_FOUND, "", "")),
        ] {
            assert_eq!(ask(&app, method, path).await, expected, "{method} {path}");
        }
    }
}
