//! `src/app/feed.xml/route.ts`; unit `area:page-feed_xml#1`, note `area-page-feed_xml-1.md`.
//!
//! GET /feed.xml. The body and its rules are in [`crate::atom_feed`].

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use eno_core::{cx::Cx, edition_scope::EditionScope};
use eno_guard::only_get;
use eno_listings::sitemap::site_origin;

use super::schema_feed_jsonl::{Edition, edition};
use crate::atom_feed::{ATOM_FEED_PATH, AtomFeedCache, FeedError, atom_feed_body};

const REBUILDING: &str = "The feed is being rebuilt. Try again shortly.";
const ROBOTS: HeaderName = HeaderName::from_static("x-robots-tag");

/// One build from the database. [`eno_db::Db::run_to_end`] keeps it going, and the service waits for it before it stops.
async fn read(cx: Cx, edition: Edition) -> Result<String, FeedError> {
    // Without the desks' settings there is no feed: a wrong set is never served.
    let edition = edition.map_err(FeedError::Desks)?;
    let db = cx.db.clone();
    cx.db
        .run_to_end(async move {
            let scope = EditionScope::new(db.clone(), &edition);
            atom_feed_body(&db, &scope, &site_origin(&cx.config)).await
        })
        .await
}

fn answer(body: Option<Bytes>) -> Response {
    let Some(body) = body else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
                (header::RETRY_AFTER, "60"),
            ],
            REBUILDING,
        )
            .into_response();
    };
    let mut response = Response::new(Body::from(body));
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, "application/atom+xml; charset=utf-8"),
        (
            header::CACHE_CONTROL,
            "public, s-maxage=600, stale-while-revalidate=60",
        ),
        // A list for feed readers and agents, not a page: the listing pages are what search should rank.
        (ROBOTS, "noindex"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

fn mounted<S: Clone + Send + Sync + 'static>(route: MethodRouter<S>) -> Router<S> {
    Router::new().route(ATOM_FEED_PATH, route)
}

/// The request is not read: no query, header or cookie changes the answer.
pub fn routes() -> Router<Cx> {
    let cache = Arc::new(AtomFeedCache::default());
    let edition = edition();
    mounted(only_get(move |State(cx): State<Cx>| {
        let (cache, edition) = (Arc::clone(&cache), edition.clone());
        async move { answer(cache.body(move || read(cx, edition)).await) }
    }))
}

#[cfg(test)]
#[path = "feed_xml_tests.rs"]
mod tests;
