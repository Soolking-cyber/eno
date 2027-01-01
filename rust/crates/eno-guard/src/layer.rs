use std::sync::Arc;

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

use http_body_util::Limited;

use crate::{By, Decision, Guard, JSON_BODY_CAP};

/// The routes that may be sent more than [`JSON_BODY_CAP`]. No route gets more by its own limit alone: a small list of numbers in JSON already
/// takes many times its size in memory.
const LARGER: [(&str, usize); 8] = [
    // The unfinished profile alone may have 64 KB; what is sent holds blank answers and the place in the form too.
    ("/api/teachers/me/draft", 2 * JSON_BODY_CAP),
    ("/api/translate", 1024 * 1024),
    // Photos. The route has a smaller limit for each visitor.
    ("/api/upload", 64 * 1024 * 1024),
    // What is over 64 KB is Next's: it is read to its end, not kept, and handed on. As much as nginx lets through.
    ("/api/mcp", 64 * 1024 * 1024),
    ("/api/mcp/ads", 64 * 1024 * 1024),
    ("/api/mcp/chatgpt", 64 * 1024 * 1024),
    ("/api/mcp/docs", 64 * 1024 * 1024),
    // The route itself says what it answers to more than 64 KB.
    ("/api/mcp/search", 128 * 1024),
];

/// What one phone of a call tells the other: 96 K characters, each of up to three bytes. The route has the same limit of its own.
const SIGNAL: usize = 3 * 96 * 1024;

fn is_signal(path: &str) -> bool {
    let call = path.strip_prefix("/api/calls/");
    let call = call.and_then(|rest| rest.strip_suffix("/signal"));
    call.is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

fn most(path: &str) -> usize {
    if is_signal(path) {
        return SIGNAL;
    }
    let own = LARGER.iter().find(|(larger, _)| *larger == path);
    own.map_or(JSON_BODY_CAP, |(_, most)| *most)
}

/// The outermost layer. It must wrap the router as a service, not be a `Router::layer`: it changes the path the router matches.
pub async fn guard(State(guard): State<Arc<Guard>>, mut request: Request, next: Next) -> Response {
    let asked = request
        .uri()
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_owned();
    let security = guard.security_headers(&asked, request.headers());
    let (response, extra) = match guard.decide(request.method(), &asked, request.headers()) {
        Decision::NotHere => (not_here(), HeaderMap::new()),
        Decision::Answer(answer) => {
            let response = as_next_writes(answer.status, answer.headers, answer.body);
            if answer.by == By::NextConfig {
                return response;
            }
            (response, HeaderMap::new())
        }
        Decision::Allow { target, headers } => match Uri::try_from(target) {
            Err(_) => (not_here(), HeaderMap::new()),
            Ok(target) => {
                *request.uri_mut() = target;
                let ip = guard.client_ip(request.headers());
                request.extensions_mut().insert(ip);
                // Checked, and of no use to a route: it must not reach a log or an outgoing call.
                request.headers_mut().remove(guard.edge_header());
                let most = most(request.uri().path());
                DefaultBodyLimit::max(most).apply(&mut request);
                let request = request.map(|body| Body::new(Limited::new(body, most)));
                (next.run(request).await, headers)
            }
        },
    };
    with_headers(response, security, extra)
}

/// Next sets these before the route runs, so a route's own value for the same name is dropped; only `Vary` adds up, the
/// route's part last.
fn with_headers(mut response: Response, security: HeaderMap, extra: HeaderMap) -> Response {
    let headers = response.headers_mut();
    let own: Vec<_> = headers.get_all(header::VARY).iter().cloned().collect();
    headers.remove(header::VARY);
    for (name, value) in security.iter().chain(extra.iter()) {
        if name == header::VARY {
            headers.append(name, value.clone());
        } else {
            headers.insert(name, value.clone());
        }
    }
    for value in own {
        headers.append(header::VARY, value);
    }
    response
}

/// A redirect carries its address as the body, a permanent one also as `Refresh`; and nothing has a content type unless the
/// decision names one.
fn as_next_writes(status: StatusCode, mut headers: HeaderMap, body: String) -> Response {
    let to = headers
        .get(header::LOCATION)
        .and_then(|to| to.to_str().ok().map(str::to_owned));
    if status == StatusCode::PERMANENT_REDIRECT
        && let Some(Ok(refresh)) = to
            .as_ref()
            .map(|to| HeaderValue::try_from(format!("0;url={to}")))
    {
        headers.insert(header::REFRESH, refresh);
    }
    let mut response = Response::new(Body::from(to.unwrap_or(body)));
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

/// For what this server does not serve: nginx sent it here by mistake. It names no route.
#[must_use]
pub fn not_here() -> Response {
    let no_store = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    (StatusCode::NOT_FOUND, no_store).into_response()
}

#[cfg(test)]
mod tests {
    use super::{JSON_BODY_CAP, SIGNAL, most};

    #[test]
    fn only_the_signal_of_a_call_may_be_this_long() {
        assert_eq!(most("/api/calls/c1/signal"), SIGNAL);
        for path in [
            "/api/calls",
            "/api/calls/signal",
            "/api/calls//signal",
            "/api/calls/a/b/signal",
            "/api/calls/c1/signal/",
            "/api/calls/c1/telemetry",
        ] {
            assert_eq!(most(path), JSON_BODY_CAP, "{path}");
        }
    }
}
