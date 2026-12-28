//! Beside `feed_xml.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
};

use axum::{
    body::to_bytes,
    http::{Method, Request},
};
use serde_json::Value;
use tokio::{sync::oneshot, task::JoinHandle};
use tower::ServiceExt;

use std::{future::Future, sync::Mutex, time::Duration};

use eno_guard::as_next_sends;

use super::*;

/// What the TypeScript route answered, event by event (`w/area-page-feed_xml-1/oracle/cache.ts`). The first line holds the
/// headers of each status; every other line is one scenario.
const RECORDED: &str = include_str!("../../tests/fixtures/area-page-feed_xml-1-cache.jsonl");

type Finish = oneshot::Sender<Result<String, String>>;
type Builds = Arc<Mutex<Vec<Option<Finish>>>>;

fn build(
    builds: &Builds,
) -> impl FnOnce() -> std::pin::Pin<Box<dyn Future<Output = Result<String, String>> + Send>>
+ Send
+ 'static {
    let builds = Arc::clone(builds);
    move || {
        let (finish, end) = oneshot::channel();
        builds.lock().unwrap().push(Some(finish));
        Box::pin(async move { end.await.unwrap() })
    }
}

/// Lets every task run as far as it can, without letting the paused clock move on by itself.
async fn settle() {
    for _ in 0..30 {
        tokio::task::yield_now().await;
    }
}

async fn replay(events: &[Value], line: usize) {
    let cache = Arc::new(AtomFeedCache::default());
    let builds: Builds = Arc::default();
    let mut waiting: Vec<(u64, JoinHandle<Option<Bytes>>)> = Vec::new();
    let mut requests = 0;
    for (step, event) in events.iter().enumerate() {
        let at = format!("scenario {line}, event {step}: {event}");
        match event[0].as_str().unwrap() {
            "get" => {
                let (cache, build) = (Arc::clone(&cache), build(&builds));
                let asked = tokio::spawn(async move { cache.body(build).await });
                waiting.push((requests, asked));
                requests += 1;
            }
            "wait" => {
                tokio::time::advance(Duration::from_millis(event[1].as_u64().unwrap())).await;
            }
            "finish" => {
                let index = usize::try_from(event[1].as_u64().unwrap()).unwrap();
                let finish = builds.lock().unwrap()[index].take().unwrap();
                let end = event[2]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("down".to_owned());
                finish.send(end).unwrap();
            }
            other => panic!("{other}"),
        }
        settle().await;
        let fields = event.as_array().unwrap();
        let started = fields[fields.len() - 2].as_u64().unwrap();
        assert_eq!(builds.lock().unwrap().len() as u64, started, "builds, {at}");
        let mut answered = Vec::new();
        let mut still = Vec::new();
        for (request, asked) in waiting {
            if !asked.is_finished() {
                still.push((request, asked));
                continue;
            }
            let response = answer(asked.await.unwrap());
            let status = response.status().as_u16();
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let body = String::from_utf8(body.to_vec()).unwrap();
            answered.push(serde_json::json!([request, status, body]));
        }
        waiting = still;
        assert_eq!(
            Value::Array(answered),
            fields[fields.len() - 1],
            "answers, {at}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn the_cache_answers_and_builds_as_the_typescript_route_does() {
    let mut scenarios = 0;
    for (line, scenario) in RECORDED.split('\n').enumerate().skip(1) {
        if !scenario.is_empty() {
            let events: Vec<Value> = serde_json::from_str(scenario).unwrap();
            replay(&events, line).await;
            scenarios += 1;
        }
    }
    assert!(scenarios > 90, "{scenarios}");
}

async fn ask(routes: &Router, method: Method) -> Response {
    let request = Request::builder()
        .method(method)
        .uri("/feed.xml?x=1")
        .header(header::ACCEPT_ENCODING, "gzip")
        .header(header::COOKIE, "a=b");
    routes
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn the_route_sends_the_recorded_headers_and_compresses_as_next_does() {
    let recorded: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_str(RECORDED.split('\n').next().unwrap()).unwrap();
    for (status, body) in [
        ("200", Some("<entry/>\n".repeat(400))),
        ("200", Some("<feed/>\n".to_owned())),
        ("503", None),
    ] {
        let held = body.clone().map(Bytes::from);
        let routes: Router = as_next_sends(mounted(only_get(move || async move { answer(held) })));
        let response = ask(&routes, Method::GET).await;
        assert_eq!(response.status().as_str(), status);
        let headers = response.headers();
        for (name, value) in &recorded[status] {
            assert_eq!(headers[name.as_str()], value.as_str(), "{status} {name}");
        }
        // `atom+xml` is text to Next, so every answer is compressed.
        assert!(headers.contains_key(header::CONTENT_ENCODING));
        assert!(
            headers[header::VARY]
                .to_str()
                .unwrap()
                .contains("Accept-Encoding")
        );
        // Nothing but the recorded headers, `Vary`, the coding and the length.
        let others = headers
            .keys()
            .filter(|name| !recorded[status].contains_key(name.as_str()))
            .filter(|name| {
                ![
                    header::VARY,
                    header::CONTENT_LENGTH,
                    header::CONTENT_ENCODING,
                ]
                .contains(name)
            })
            .count();
        assert_eq!(others, 0, "{headers:?}");
        let packed = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let mut sent = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&packed[..]), &mut sent)
            .unwrap();
        assert_eq!(sent, body.unwrap_or_else(|| REBUILDING.to_owned()));
        let options = ask(&routes, Method::OPTIONS).await;
        assert_eq!(options.status(), StatusCode::NO_CONTENT);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
        let post = ask(&routes, Method::POST).await;
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}

#[tokio::test(start_paused = true)]
async fn a_build_that_panics_is_a_failed_build_and_frees_the_next() {
    let cache = Arc::new(AtomFeedCache::default());
    let panics = || async {
        if true {
            panic!("broken builder");
        }
        Ok::<String, String>(String::new())
    };
    assert_eq!(cache.body(panics).await, None);
    let calls = Arc::new(AtomicUsize::new(0));
    let good = |calls: &Arc<AtomicUsize>| {
        let calls = Arc::clone(calls);
        move || {
            calls.fetch_add(1, Ordering::SeqCst);
            async { Ok::<_, String>("x\n".to_owned()) }
        }
    };
    assert_eq!(cache.body(good(&calls)).await, None);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    tokio::time::advance(Duration::from_millis(60_000)).await;
    assert_eq!(cache.body(good(&calls)).await, Some(Bytes::from("x\n")));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn a_caller_who_leaves_does_not_end_the_build() {
    let cache = Arc::new(AtomFeedCache::default());
    let builds: Builds = Arc::default();
    let (shared, first) = (Arc::clone(&cache), build(&builds));
    let asked = tokio::spawn(async move { shared.body(first).await });
    settle().await;
    asked.abort();
    settle().await;
    let finish = builds.lock().unwrap()[0].take().unwrap();
    finish.send(Ok("kept\n".to_owned())).unwrap();
    settle().await;
    assert_eq!(
        cache.body(build(&builds)).await,
        Some(Bytes::from("kept\n"))
    );
    assert_eq!(builds.lock().unwrap().len(), 1);
}
