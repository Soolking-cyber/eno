#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use eno_base::lang_pinned::VI_PILOT;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::Value;
use tower::ServiceExt;

use super::*;
use crate::sitemaps_file_folder::{bing_folder_entries, folder_sitemap_entries};

const RECORDED: &str = include_str!("../../tests/fixtures/shared-app_sitemaps_file_-1.jsonl");

async fn text(answer: Response) -> String {
    let bytes = to_bytes(answer.into_body(), 1_000_000).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The TypeScript `GET` over fixed `pages.xml` entries and no listing: the same branch, bytes and headers for each name.
#[tokio::test]
async fn every_name_takes_the_branch_of_the_typescript() {
    let mut pages: Vec<String> = Vec::new();
    let mut names = 0;
    for line in RECORDED.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if case["kind"] == "pages" {
            pages = serde_json::from_value(case["entries"].clone()).unwrap();
        }
        if case["kind"] != "get" {
            continue;
        }
        let file = case["file"].as_str().unwrap();
        let answer = match child(file, &VI_PILOT) {
            None => not_found(),
            Some(Child::Bing) => {
                let kept = bing_folder_entries(&pages, "https://eno.vn", &VI_PILOT).unwrap();
                xml_response(urlset_xml(&kept, file))
            }
            Some(Child::Folder(folder)) => {
                let kept =
                    folder_sitemap_entries(&pages, folder, "https://eno.vn", &VI_PILOT).unwrap();
                xml_response(urlset_xml(&kept, file))
            }
            Some(Child::Listings(_)) => xml_response(urlset_xml(&[], file)),
        };
        assert_eq!(
            u64::from(answer.status().as_u16()),
            case["status"],
            "{file}"
        );
        let header = |name| answer.headers().get(name).map(|v| v.to_str().unwrap());
        // A 404 names no type itself; Next adds the one of the blob it keeps.
        let kind = case["type"]
            .as_str()
            .or((case["status"] == 404).then_some("text/plain;charset=utf-8"));
        assert_eq!(header(header::CONTENT_TYPE), kind, "{file}");
        // Nor how long it is kept: Next adds that too, from `revalidate`.
        let kept = case["cache"]
            .as_str()
            .or((case["status"] == 404).then_some(KEPT));
        assert_eq!(header(header::CACHE_CONTROL), kept, "{file}");
        assert_eq!(text(answer).await, case["body"].as_str().unwrap(), "{file}");
        names += 1;
    }
    assert!(names > 45, "{names}");
}

/// What Next sends with a file that does not exist.
const KEPT: &str = "s-maxage=86400, stale-while-revalidate=31449600";

/// Nothing listens at the database's address.
#[tokio::test]
async fn the_router_answers_404_and_500_and_keeps_no_failure() {
    let database = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let cx = Cx {
        db: Db::open(&database.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([])),
    };
    let listings: Router = listing_files().with_state(cx.clone());
    for (file, status) in [
        ("listings-0", 500),
        ("listings-200", 404),
        ("ko", 404),
        ("bing-folders", 404),
        ("pages", 404),
    ] {
        let request = Request::builder().uri(format!("/sitemaps/{file}.xml"));
        let answer = listings
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(answer.status().as_u16(), status, "{file}");
    }
    let router: Router = routes().with_state(cx);
    let ask = async |uri: &str| {
        let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
        router.clone().oneshot(request).await.unwrap()
    };
    let missing = ask("/sitemaps/listings-200.xml").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(missing.headers()[header::CACHE_CONTROL], KEPT);
    assert_eq!(text(missing).await, "Not Found");
    for _ in 0..2 {
        let failed = ask("/sitemaps/listings-0.xml").await;
        assert_eq!(failed.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!failed.headers().contains_key(header::CACHE_CONTROL));
    }
}

type Builds = Arc<AtomicUsize>;

async fn get(
    slot: &Arc<Slot>,
    builds: &Builds,
    result: Result<&'static str, ()>,
) -> Option<String> {
    let builds = Arc::clone(builds);
    let built = slot
        .get("x.xml", move || {
            builds.fetch_add(1, Ordering::SeqCst);
            async move {
                result
                    .map(str::to_owned)
                    .map_err(|()| SitemapError::Origin(url::ParseError::EmptyHost))
            }
        })
        .await;
    // Lets a build behind the answer end.
    for _ in 0..5 {
        tokio::task::yield_now().await;
    }
    built.map(|xml| String::from(&*xml))
}

#[tokio::test(start_paused = true)]
async fn an_old_copy_is_served_and_a_failed_rebuild_leaves_it() {
    let (slot, builds): (Arc<Slot>, Builds) = Default::default();
    let count = |builds: &Builds| builds.load(Ordering::SeqCst);
    assert_eq!(get(&slot, &builds, Err(())).await, None);
    assert_eq!(get(&slot, &builds, Ok("a")).await.as_deref(), Some("a"));
    assert_eq!(get(&slot, &builds, Ok("b")).await.as_deref(), Some("a"));
    assert_eq!(count(&builds), 2);
    tokio::time::advance(REVALIDATE).await;
    // The old copy, and a rebuild behind it that fails.
    assert_eq!(get(&slot, &builds, Err(())).await.as_deref(), Some("a"));
    assert_eq!(get(&slot, &builds, Ok("c")).await.as_deref(), Some("a"));
    assert_eq!(count(&builds), 3);
    tokio::time::advance(RETRY).await;
    assert_eq!(get(&slot, &builds, Ok("c")).await.as_deref(), Some("a"));
    assert_eq!(get(&slot, &builds, Ok("d")).await.as_deref(), Some("c"));
    assert_eq!(count(&builds), 4);
}
