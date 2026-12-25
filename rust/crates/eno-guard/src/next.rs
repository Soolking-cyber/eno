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
    routing::{MethodRouter, get},
};
use flate2::{Compression, write::GzEncoder};

const VARY: &str =
    "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch";
const VARY_COMPRESSED: &str = "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Accept-Encoding";
/// Below this a compressed answer saves nothing.
const WORTH_COMPRESSING: u64 = 1024;
/// More than this is compressed on a thread of its own, so that it does not hold up other requests.
const LONG: usize = 64 * 1024;

/// A route file that exports `GET` alone. For a method Next does not know, axum's own 405 with its `Allow` stays: `eno-route.sh` asks a
/// container with such a method whether the route is there.
pub fn only_get<H, T, S>(handler: H) -> MethodRouter<S>
where
    H: Handler<T, S>,
    T: 'static,
    S: Clone + Send + Sync + 'static,
{
    let refuse = async || StatusCode::METHOD_NOT_ALLOWED;
    get(handler)
        .options(async || {
            let allow = HeaderValue::from_static("GET, HEAD, OPTIONS");
            (StatusCode::NO_CONTENT, [(header::ALLOW, allow)])
        })
        .post(refuse)
        .put(refuse)
        .patch(refuse)
        .delete(refuse)
}

/// Around the routes that were route handlers of Next's.
pub fn as_next_sends<S: Clone + Send + Sync + 'static>(routes: Router<S>) -> Router<S> {
    routes.layer(from_fn(finish))
}

async fn finish(request: Request, next: Next) -> Response {
    let gzip = request.method() != Method::HEAD && accepts_gzip(request.headers());
    let mut response = next.run(request).await;
    let text = is_text(response.headers());
    let vary = if text { VARY_COMPRESSED } else { VARY };
    let headers = response.headers_mut();
    headers.insert(header::VARY, HeaderValue::from_static(vary));
    let size = response.body().size_hint().exact().unwrap_or(0);
    if gzip
        && text
        && size >= WORTH_COMPRESSING
        && !response.headers().contains_key(header::CONTENT_ENCODING)
    {
        return compressed(response).await;
    }
    response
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
