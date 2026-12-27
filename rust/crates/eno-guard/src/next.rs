//! What Next adds to every route handler: the methods it answers itself, the `Vary` list, and compression.

use std::io::Write;

use axum::{
    Router,
    body::{Body, HttpBody, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{Next, from_fn},
    response::{IntoResponse, Response},
    routing::{MethodFilter, MethodRouter},
};
use flate2::{Compression, write::GzEncoder};

const VARY: &str =
    "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch";
const VARY_COMPRESSED: &str = "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Accept-Encoding";
/// More than this is compressed on a thread of its own, so that it does not hold up other requests.
const LONG: usize = 64 * 1024;

/// The methods a route file exports, in the place of `export async function GET`. Next adds the rest, and so does [`Exports::done`]:
///
/// ```
/// # use axum::Router;
/// # async fn read() {}
/// # async fn write() {}
/// let route = eno_guard::exports().get(read).post(write).done();
/// # let _: Router = Router::new().route("/api/x", route);
/// ```
#[must_use]
pub fn exports<S: Clone + Send + Sync + 'static>() -> Exports<S> {
    Exports {
        router: MethodRouter::new(),
        exported: Vec::new(),
    }
}

/// See [`exports`].
#[derive(Debug)]
pub struct Exports<S = ()> {
    router: MethodRouter<S>,
    exported: Vec<Method>,
}

/// Those Next knows.
const METHODS: [Method; 7] = [
    Method::GET,
    Method::HEAD,
    Method::OPTIONS,
    Method::POST,
    Method::PUT,
    Method::DELETE,
    Method::PATCH,
];

macro_rules! export {
    ($($name:ident $method:ident,)*) => {$(
        #[must_use]
        pub fn $name<H, T>(mut self, handler: H) -> Self
        where
            H: Handler<T, S>,
            T: 'static,
        {
            // axum panics on a second handler for a method; the later one would win in a module, too.
            if !self.exported.contains(&Method::$method) {
                self.exported.push(Method::$method);
                self.router = self.router.on(MethodFilter::$method, handler);
            }
            self
        }
    )*};
}

impl<S: Clone + Send + Sync + 'static> Exports<S> {
    export! {
        get GET,
        options OPTIONS,
        post POST,
        put PUT,
        delete DELETE,
        patch PATCH,
    }

    /// HEAD runs GET where there is one. OPTIONS is 204 with `Allow`. The rest is an empty 405. For a method Next does not know, the
    /// 405 has the same `Allow`: `eno-route.sh` asks a container with such a method which methods the route has.
    pub fn done(self) -> MethodRouter<S> {
        let refuse = async || StatusCode::METHOD_NOT_ALLOWED;
        let has = |method: &Method| {
            self.exported.contains(method)
                || (*method == Method::HEAD && self.exported.contains(&Method::GET))
        };
        let own_options = has(&Method::OPTIONS);
        let mut allowed: Vec<&str> = METHODS
            .iter()
            .filter(|method| has(method) || **method == Method::OPTIONS)
            .map(Method::as_str)
            .collect();
        allowed.sort_unstable();
        let allow = HeaderValue::try_from(allowed.join(", ")).ok();
        let missing: Vec<Method> = METHODS
            .into_iter()
            .filter(|method| !has(method) && *method != Method::OPTIONS)
            .collect();
        let mut router = self.router;
        let with_allow = |status: StatusCode| {
            let mut answer = status.into_response();
            if let Some(allow) = allow {
                answer.headers_mut().insert(header::ALLOW, allow);
            }
            answer
        };
        if !own_options {
            let with_allow = with_allow.clone();
            router = router.options(async move || with_allow(StatusCode::NO_CONTENT));
        }
        // axum's own list would have the refusals below in it.
        router = router.fallback(async move || with_allow(StatusCode::METHOD_NOT_ALLOWED));
        for filter in missing.into_iter().flat_map(MethodFilter::try_from) {
            router = router.on(filter, refuse);
        }
        router
    }
}

/// A route file that exports `GET` alone.
pub fn only_get<H, T, S>(handler: H) -> MethodRouter<S>
where
    H: Handler<T, S>,
    T: 'static,
    S: Clone + Send + Sync + 'static,
{
    exports().get(handler).done()
}

/// What Next answers when a handler throws: nothing but the status. The cause belongs in the log.
#[must_use]
pub fn bare_500() -> Response {
    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// Around the routes that were route handlers of Next's.
pub fn as_next_sends<S: Clone + Send + Sync + 'static>(routes: Router<S>) -> Router<S> {
    routes.layer(from_fn(finish))
}

async fn finish(request: Request, next: Next) -> Response {
    let gzip = request.method() != Method::HEAD && accepts_gzip(request.headers());
    let mut response = next.run(request).await;
    let text = is_text(response.headers());
    let headers = response.headers_mut();
    let vary = vary_of(headers, text);
    headers.insert(header::VARY, vary);
    let size = response.body().size_hint().exact().unwrap_or(0);
    if gzip
        && text
        // As Next: every text that has a body, however short.
        && size > 0
        && !response.headers().contains_key(header::CONTENT_ENCODING)
    {
        return compressed(response).await;
    }
    response
}

/// One line, as Next writes it: its own list, then what the handler named, then `Accept-Encoding` for an answer that could be
/// compressed. Each name once.
fn vary_of(headers: &HeaderMap, text: bool) -> HeaderValue {
    let base = if text { VARY_COMPRESSED } else { VARY };
    let own = headers.get_all(header::VARY).iter();
    let own = own.filter_map(|value| value.to_str().ok());
    let mut names: Vec<&str> = VARY.split(", ").collect();
    for name in own.flat_map(|value| value.split(',')).map(str::trim) {
        let known = names.iter().any(|known| known.eq_ignore_ascii_case(name));
        if !name.is_empty() && !known && !(text && name.eq_ignore_ascii_case("accept-encoding")) {
            names.push(name);
        }
    }
    if text {
        names.push("Accept-Encoding");
    }
    HeaderValue::try_from(names.join(", ")).unwrap_or(HeaderValue::from_static(base))
}

/// Not by `*`: nobody who understands gzip leaves it out of the list.
fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|coding| {
            let (name, weight) = coding.split_once(';').unwrap_or((coding, ""));
            let refused = weight
                .trim()
                .strip_prefix("q=")
                .is_some_and(|q| q.trim().parse() == Ok(0.0_f32));
            name.trim().eq_ignore_ascii_case("gzip") && !refused
        })
}

fn is_text(headers: &HeaderMap) -> bool {
    let kind = headers.get(header::CONTENT_TYPE);
    let kind = kind.and_then(|kind| kind.to_str().ok()).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    kind.starts_with("text/")
        || ["json", "xml", "javascript"]
            .iter()
            .any(|word| kind.ends_with(word))
}

async fn compressed(response: Response) -> Response {
    let (mut head, body) = response.into_parts();
    let Ok(plain) = to_bytes(body, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let packed = if plain.len() > LONG {
        let plain = plain.clone();
        let work = tokio::task::spawn_blocking(move || pack(&plain));
        work.await.ok().flatten()
    } else {
        pack(&plain)
    };
    let Some(packed) = packed else {
        return Response::from_parts(head, Body::from(plain));
    };
    let gzip = HeaderValue::from_static("gzip");
    head.headers.insert(header::CONTENT_ENCODING, gzip);
    head.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(head, Body::from(packed))
}

/// Level 5: a third of the time of zlib's 6 on outlines, for one percent more bytes.
fn pack(plain: &[u8]) -> Option<Vec<u8>> {
    let mut out = GzEncoder::new(Vec::with_capacity(plain.len() / 4), Compression::new(5));
    out.write_all(plain).ok()?;
    out.finish().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::Body;
    use tower::ServiceExt;

    use super::*;

    async fn ask(routes: Router, method: Method) -> Response {
        let request = Request::builder().method(method).uri("/x");
        routes
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    /// Status per method in the order of [`METHODS`], and `Allow` of OPTIONS.
    async fn table(route: MethodRouter) -> (Vec<u16>, String) {
        let routes = Router::new().route("/x", route);
        let mut statuses = Vec::new();
        let mut allow = String::new();
        for method in METHODS {
            let answer = ask(routes.clone(), method.clone()).await;
            statuses.push(answer.status().as_u16());
            if method == Method::OPTIONS && answer.headers().contains_key(header::ALLOW) {
                allow = answer.headers()[header::ALLOW].to_str().unwrap().to_owned();
            }
        }
        (statuses, allow)
    }

    /// What `has_routes` of `eno-route.sh` reads.
    async fn probed(route: MethodRouter) -> (u16, String) {
        let probe = Method::from_bytes(b"PROBE").unwrap();
        let answer = ask(Router::new().route("/x", route), probe).await;
        let allow = answer.headers()[header::ALLOW].to_str().unwrap();
        (answer.status().as_u16(), allow.to_owned())
    }

    async fn done() -> &'static str {
        "done"
    }

    #[tokio::test]
    async fn a_route_answers_every_method_as_next_does() {
        for (route, statuses, allow) in [
            (
                only_get(done),
                [200, 200, 204, 405, 405, 405, 405],
                "GET, HEAD, OPTIONS",
            ),
            (
                exports().post(done).done(),
                [405, 405, 204, 200, 405, 405, 405],
                "OPTIONS, POST",
            ),
            (
                exports().get(done).delete(done).patch(done).done(),
                [200, 200, 204, 405, 405, 200, 200],
                "DELETE, GET, HEAD, OPTIONS, PATCH",
            ),
            (
                exports().post(done).options(done).put(done).done(),
                [405, 405, 200, 200, 200, 405, 405],
                "",
            ),
        ] {
            assert_eq!(table(route).await, (statuses.to_vec(), allow.to_owned()));
        }
    }

    #[tokio::test]
    async fn an_unknown_method_is_told_what_the_route_has_and_not_what_it_refuses() {
        for (route, allow) in [
            (only_get(done), "GET, HEAD, OPTIONS"),
            (exports().post(done).done(), "OPTIONS, POST"),
            (
                exports().get(done).options(done).put(done).done(),
                "GET, HEAD, OPTIONS, PUT",
            ),
        ] {
            assert_eq!(probed(route).await, (405, allow.to_owned()));
        }
    }

    #[tokio::test]
    async fn a_route_adds_to_vary_and_repeats_nothing() {
        let own = async || {
            let mut answer = "text".into_response();
            for value in ["Accept, RSC", "Origin", "accept-encoding"] {
                let value = HeaderValue::from_static(value);
                answer.headers_mut().append(header::VARY, value);
            }
            answer
        };
        let routes = as_next_sends(Router::new().route("/x", only_get(own)));
        let request = Request::builder().uri("/x").body(Body::empty()).unwrap();
        let answer = routes.oneshot(request).await.unwrap();
        let vary: Vec<_> = answer.headers().get_all(header::VARY).iter().collect();
        assert_eq!(vary, [&format!("{VARY}, Accept, Origin, Accept-Encoding")]);
    }
}
