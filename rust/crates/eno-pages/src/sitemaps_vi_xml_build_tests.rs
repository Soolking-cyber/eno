#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{body::to_bytes, http::header};
use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct First {
    all: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    origin: String,
    entries: Option<Vec<String>>,
    kept: Option<Vec<usize>>,
    xml: Option<String>,
    #[serde(default)]
    error: bool,
}

#[test]
fn filters_as_typescript() {
    let mut lines = include_str!("../tests/fixtures/area-page-sitemaps-vi.jsonl").lines();
    let all = serde_json::from_str::<First>(lines.next().unwrap())
        .unwrap()
        .all;
    let lists = sitemap_vi_lists(Edition::Marketplace);
    let (mut cases, mut documents, mut inputs) = (0, 0, 0);
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        let entries = case.entries.as_ref().unwrap_or(&all);
        cases += 1;
        inputs += entries.len();
        let got = vi_sitemap_entries(entries, &case.origin, lists);
        if case.error {
            assert!(got.is_err(), "{}", case.origin);
            continue;
        }
        let want: Vec<&String> = case.kept.unwrap().iter().map(|at| &entries[*at]).collect();
        let got = got.unwrap();
        assert_eq!(got.iter().collect::<Vec<_>>(), want, "{}", case.origin);
        if let Some(xml) = case.xml {
            documents += 1;
            assert_eq!(vi_document(entries, &case.origin).unwrap(), xml);
        }
    }
    assert_eq!((cases, documents), (23, 3));
    assert!(inputs > 3000, "{inputs}");
}

/// A builder that fails while told to, and counts.
fn counted(fail: &Arc<Mutex<bool>>) -> (Arc<LastGood>, Arc<AtomicUsize>) {
    let builds = Arc::new(AtomicUsize::new(0));
    let (fail, count) = (Arc::clone(fail), Arc::clone(&builds));
    let copy = LastGood::new(
        "test:",
        Box::new(move || {
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            let fails = *fail.lock().unwrap();
            Box::pin(async move {
                tokio::time::sleep(Duration::from_secs(6)).await;
                if fails {
                    Err(PagesSitemapError::RentIndexUnavailable)
                } else {
                    Ok(format!("copy {n}"))
                }
            })
        }),
    );
    (copy, builds)
}

async fn settle() {
    tokio::time::sleep(Duration::from_secs(7)).await;
}

#[tokio::test(start_paused = true)]
async fn an_old_copy_is_served_and_rebuilt_behind_the_answer() {
    let fail = Arc::new(Mutex::new(false));
    let (copy, builds) = counted(&fail);
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    tokio::time::sleep(Duration::from_secs(SITEMAP_REVALIDATE_SECS - 1)).await;
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    tokio::time::sleep(Duration::from_secs(1)).await;
    // Old: both answer at once with the copy, and one build starts.
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    settle().await;
    assert_eq!(builds.load(Ordering::SeqCst), 2);
    assert_eq!(&*copy.get().await.unwrap(), "copy 2");
}

#[tokio::test(start_paused = true)]
async fn a_failed_rebuild_keeps_the_copy_and_waits_before_the_next() {
    let fail = Arc::new(Mutex::new(false));
    let (copy, builds) = counted(&fail);
    copy.get().await.unwrap();
    *fail.lock().unwrap() = true;
    tokio::time::sleep(Duration::from_secs(SITEMAP_REVALIDATE_SECS)).await;
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    settle().await;
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    settle().await;
    assert_eq!(builds.load(Ordering::SeqCst), 2);
    *fail.lock().unwrap() = false;
    tokio::time::sleep(Duration::from_secs(RETRY_SECS)).await;
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    settle().await;
    assert_eq!(&*copy.get().await.unwrap(), "copy 3");
}

#[tokio::test(start_paused = true)]
async fn without_a_copy_requests_share_one_build_and_a_failure_is_not_kept() {
    let fail = Arc::new(Mutex::new(true));
    let (copy, builds) = counted(&fail);
    let (one, two) = tokio::join!(copy.answer(), copy.answer());
    for answer in [one, two] {
        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!answer.headers().contains_key(header::CACHE_CONTROL));
    }
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    *fail.lock().unwrap() = false;
    let (one, two) = tokio::join!(copy.answer(), copy.answer());
    assert_eq!(builds.load(Ordering::SeqCst), 2);
    for answer in [one, two] {
        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(
            answer.headers()[header::CONTENT_TYPE],
            "application/xml; charset=utf-8"
        );
        assert_eq!(
            answer.headers()[header::CACHE_CONTROL],
            "public, s-maxage=3600, stale-while-revalidate=600"
        );
        let body = to_bytes(answer.into_body(), 100).await.unwrap();
        assert_eq!(&body[..], b"copy 2");
    }
}

#[tokio::test(start_paused = true)]
async fn a_visitor_who_leaves_does_not_stop_the_build() {
    let fail = Arc::new(Mutex::new(false));
    let (copy, builds) = counted(&fail);
    let left = tokio::time::timeout(Duration::from_secs(1), copy.get()).await;
    assert!(left.is_err());
    assert_eq!(&*copy.get().await.unwrap(), "copy 1");
    assert_eq!(builds.load(Ordering::SeqCst), 1);
}

/// Every file asked for at once, as a crawler does after a start: one build of `pages.xml` for all of them, and its failure is theirs too.
#[tokio::test(start_paused = true)]
async fn files_asked_at_the_same_time_share_one_build_of_the_pages() {
    let (entries, builds) = (PagesEntries::default(), AtomicUsize::new(0));
    let entry = |n: usize| vec![format!("build {n}")];
    let ask = async |fail: bool| {
        let build = || async {
            let n = builds.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(5)).await;
            if fail {
                Err(failure("away".to_owned()))
            } else {
                Ok(entry(n))
            }
        };
        let got = entries.get(build).await;
        got.map(|entries| entries.to_vec())
            .map_err(|e| e.to_string())
    };
    let away = Err("away".to_owned());
    let (a, b, c) = tokio::join!(ask(true), ask(true), ask(true));
    assert_eq!([&a, &b, &c], [&away; 3]);
    assert_eq!(builds.load(Ordering::SeqCst), 1);
    // The failure was not kept.
    let (a, b, c) = tokio::join!(ask(false), ask(false), ask(true));
    assert_eq!([a, b, c], [Ok(entry(1)), Ok(entry(1)), Ok(entry(1))]);
    // Counted from the start of the build.
    tokio::time::advance(PAGES_KEPT - Duration::from_secs(6)).await;
    assert_eq!(ask(true).await, Ok(entry(1)));
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(ask(false).await, Ok(entry(2)));
    assert_eq!(builds.load(Ordering::SeqCst), 3);
}
