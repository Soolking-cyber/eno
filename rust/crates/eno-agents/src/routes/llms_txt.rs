//! `src/app/llms.txt/route.ts`; unit `shared:app/llms.txt#1`, note `shared-app_llms_txt-1.md`.
//!
//! `/llms.txt`: the site's index for agents. Nothing is read from the request, and every request builds the document anew, with the
//! counts of the process's site facts. The words are [`llms_index_body`]'s (`src/lib/llms-txt.ts`); callers without HTTP (`/md/home`,
//! `/md/index`, the documentation tools) take them from there. Where TypeScript sends the headers ahead of the counts, they leave here
//! with the body, which also has a `Content-Length`. The services edition is not ported.
#![warn(clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    response::{IntoResponse, Response},
};
use eno_base::site_identity::SiteCfg;
use eno_core::cx::Cx;
use eno_guard::only_get;
use eno_listings::site_facts::SiteFactsCache;

use crate::llms_txt::{LLMS_LIVE_HEADERS, llms_index_body};

/// `facts` is the one of the process, shared with the other readers of the counts.
pub fn routes(facts: SiteFactsCache) -> Router<Cx> {
    group(move |cx: Cx| async move {
        let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
        llms_index_body(&site, &facts).await
    })
}

/// Apart from [`routes`] so that a test needs no [`Cx`] and hands in the document itself.
fn group<S, F, Fut>(document: F) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    F: FnOnce(S) -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = String> + Send + 'static,
{
    let get = move |State(state): State<S>| {
        let body = document.clone()(state);
        async move { answer(body.await) }
    };
    Router::new().route("/llms.txt", only_get(get))
}

fn answer(body: String) -> Response {
    (LLMS_LIVE_HEADERS, body).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, header},
    };
    use eno_guard::as_next_sends;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript route answered, as Next runs its module (`w/shared-app_llms_txt-1/oracle/x.ts`).
    const RECORDED: &str = include_str!("../../tests/fixtures/shared-app_llms_txt-1.jsonl");

    /// A stand-in for the document, long enough to be compressed and with letters outside ASCII.
    fn document() -> String {
        "# eno.vn \u{2014} \u{111}\u{1ed3}ng \u{201c}x\u{201d}\n".repeat(64)
    }

    /// The route around the stand-in, and how often it was asked for.
    fn counted() -> (Router, Arc<AtomicUsize>) {
        let reads = Arc::new(AtomicUsize::new(0));
        let counter = reads.clone();
        let routes = group(move |()| {
            counter.fetch_add(1, Ordering::SeqCst);
            async { document() }
        });
        (routes, reads)
    }

    async fn read(response: Response) -> (u16, BTreeMap<String, String>, Vec<u8>) {
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_owned(), value)
            })
            .collect();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, body.to_vec())
    }

    #[tokio::test]
    async fn every_request_as_typescript() {
        let mut documents = BTreeSet::new();
        let mut rows = 0;
        for line in RECORDED.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let method = Method::try_from(row["method"].as_str().unwrap()).unwrap();
            let mut request = Request::builder()
                .method(method.clone())
                .uri(row["uri"].as_str().unwrap());
            for (name, value) in row["headers"].as_object().unwrap() {
                request = request.header(name, value.as_str().unwrap());
            }
            let (routes, reads) = counted();
            let request = request.body(Body::empty()).unwrap();
            let (status, mut headers, body) = read(routes.oneshot(request).await.unwrap()).await;
            // Added by the server, not by the handler; TypeScript's is added on the wire as well.
            headers.remove("content-length");
            assert_eq!(u64::from(status), row["status"].as_u64().unwrap(), "{line}");
            let expected: BTreeMap<String, String> =
                serde_json::from_value(row["got"].clone()).unwrap();
            assert_eq!(headers, expected, "{line}");
            let runs_get = method == Method::GET || method == Method::HEAD;
            assert_eq!(
                reads.load(Ordering::SeqCst),
                usize::from(runs_get),
                "{line}"
            );
            if row["empty"].as_bool().unwrap() {
                assert!(body.is_empty(), "{line}");
            } else {
                assert_eq!(body, document().into_bytes(), "{line}");
                documents.insert(row["body_sha256"].as_str().unwrap().to_owned());
            }
            rows += 1;
        }
        assert_eq!(rows, 35);
        // TypeScript reads nothing from the request either: one document for every GET.
        assert_eq!(documents.len(), 1);
    }

    #[tokio::test]
    async fn as_the_server_sends_it() {
        for (method, compressed) in [(Method::GET, true), (Method::HEAD, false)] {
            let request = Request::builder()
                .method(method)
                .uri("/llms.txt")
                .header(header::ACCEPT_ENCODING, "gzip");
            let routes = as_next_sends(counted().0);
            let response = routes.oneshot(request.body(Body::empty()).unwrap());
            let response = response.await.unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(
                response.headers().contains_key(header::CONTENT_ENCODING),
                compressed
            );
            assert_eq!(
                response.headers()[header::VARY],
                "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Accept-Encoding"
            );
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
        }
    }
}
