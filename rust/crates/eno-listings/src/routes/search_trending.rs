//! `src/app/api/search/trending/route.ts`; unit `area:search#1`, note `area-search-1.md`.
//!
//! `getTrending`, `logSearch` and the categories are `area:search#2`'s; the write-origin guard of a POST is the server's.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_base::retired_categories::RETIRED_NAV_CATEGORIES;
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use serde::Serialize;

use crate::categories::{SerializedCategory, get_categories_by_demand};
use crate::routes::search_resolve::answer;
use crate::trending::{get_trending, post_trending_route};

const CACHE: &str = "public, s-maxage=300, stale-while-revalidate=600";

/// `counts`: whether a search is counted here. Where it is not, a POST is a 405, not a 204 that counts nothing.
pub fn routes(counts: bool) -> Router<Cx> {
    let only_read = exports().get(get);
    let all = if counts {
        only_read.post(post)
    } else {
        only_read
    };
    Router::new().route("/api/search/trending", all.done())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Shortcut {
    slug: String,
    name: String,
    name_vi: String,
}

#[derive(Serialize)]
struct Answer {
    trending: Vec<String>,
    categories: Vec<Shortcut>,
}

/// The first six categories of the home grid that have live listings and are not retired.
fn shortcuts(categories: Vec<SerializedCategory>) -> Vec<Shortcut> {
    categories
        .into_iter()
        .filter(|c| c.verified_count > 0 && !RETIRED_NAV_CATEGORIES.contains(&c.slug.as_str()))
        .take(6)
        .map(|c| Shortcut {
            slug: c.slug,
            name: c.name,
            name_vi: c.name_vi,
        })
        .collect()
}

async fn get(State(cx): State<Cx>) -> Response {
    let (trending, categories) =
        futures_util::future::join(get_trending(&cx, 6), get_categories_by_demand(&cx)).await;
    let body = Answer {
        trending,
        // Any failure, the desks' too, costs the chips and not the trending row.
        categories: categories.map(shortcuts).unwrap_or_default(),
    };
    answer(&body, Some(CACHE))
}

async fn post(
    State(cx): State<Cx>,
    Extension(client): Extension<ClientIp>,
    request: Request,
) -> StatusCode {
    post_trending_route(&cx.db, &client, request).await
}

#[cfg(test)]
#[path = "search_trending_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
