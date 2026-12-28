//! `src/app/schema-feed.jsonl/route.ts`; unit `area:page-schema_feed_jsonl#1`, note `area-page-schema_feed_jsonl-1.md`.
//!
//! The NLWeb Schema Feed. The body is held in this process: fresh for 10 minutes; then served stale while the next one is built, up to
//! 30 minutes of age; after a failed build no other starts for 60 seconds. Never an older body than 30 minutes: 503 instead.

use std::{
    fmt::Display,
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use eno_base::edition::EditionConfig;
use eno_core::{
    cx::Cx,
    edition_scope::{DeskResolutionError, EditionScope, ScopeError},
};
use eno_guard::{as_next_sends, only_get};
use eno_listings::{schema_feed::schema_feed_body, sitemap::site_origin};
use tokio::{sync::watch, time::Instant};

const PATH: &str = "/schema-feed.jsonl";
const TTL: Duration = Duration::from_millis(600_000);
/// A taken-down listing must leave the feed: past this age a body is never served, stale or not.
const MAX_STALE: Duration = Duration::from_millis(1_800_000);
/// After a failed read, wait before the next one.
const RETRY: Duration = Duration::from_millis(60_000);
/// A stalled read must not hold the single flight for ever.
const BUILD_LIMIT: Duration = Duration::from_millis(60_000);

const REBUILDING: &str = "The feed is being rebuilt. Try again shortly.";
const ROBOTS: HeaderName = HeaderName::from_static("x-robots-tag");

/// What a build in flight tells those who wait: nothing yet, then the body or that it failed.
type Flight = watch::Receiver<Option<Option<Bytes>>>;

#[derive(Default)]
struct Held {
    /// The body and when its build ended.
    body: Option<(Bytes, Instant)>,
    building: Option<Flight>,
    failed_at: Option<Instant>,
}

/// One of these for each process: the body, and the one build that may be under way.
#[derive(Default)]
struct FeedCache {
    held: Mutex<Held>,
}

impl FeedCache {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The body to send, or `None` for 503. `build` is called only where a build is due.
    async fn body<F, Fut, E>(self: &Arc<Self>, build: F) -> Option<Bytes>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, E>> + Send + 'static,
        E: Display + Send + 'static,
    {
        let mut flight = {
            let now = Instant::now();
            let mut held = self.held();
            let age = held.body.as_ref().map(|(_, at)| now.duration_since(*at));
            if age.is_some_and(|age| age < TTL) {
                return held.body.as_ref().map(|(body, _)| body.clone());
            }
            let waited = held
                .failed_at
                .is_none_or(|at| now.duration_since(at) >= RETRY);
            if held.building.is_none() && waited {
                held.building = Some(self.start(build));
            }
            if age.is_some_and(|age| age < MAX_STALE) {
                return held.body.as_ref().map(|(body, _)| body.clone());
            }
            held.building.clone()?
        };
        let end = flight.wait_for(Option::is_some).await.ok()?;
        end.clone().flatten()
    }

    /// Starts a build that needs nobody to wait for it.
    fn start<F, Fut, E>(self: &Arc<Self>, build: F) -> Flight
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<String, E>> + Send + 'static,
        E: Display + Send + 'static,
    {
        let (tell, flight) = watch::channel(None);
        let cache = Arc::clone(self);
        tokio::spawn(async move {
            // A task of its own: past the time limit it goes on and its result is dropped, as the read does in TypeScript.
            // A panic in it is a failed build like any other.
            let work = tokio::spawn(async move { build().await });
            let built = match tokio::time::timeout(BUILD_LIMIT, work).await {
                Ok(Ok(Ok(body))) => Ok(Bytes::from(body)),
                Ok(Ok(Err(error))) => Err(error.to_string()),
                Ok(Err(panic)) => Err(panic.to_string()),
                Err(_) => Err("schema feed read timed out".to_owned()),
            };
            let body = {
                let mut held = cache.held();
                held.building = None;
                match built {
                    Ok(body) => {
                        held.body = Some((body.clone(), Instant::now()));
                        Some(body)
                    }
                    Err(error) => {
                        held.failed_at = Some(Instant::now());
                        tracing::error!(%error, "schema-feed.jsonl rebuild failed");
                        None
                    }
                }
            };
            // Nobody may be listening.
            let _ = tell.send(Some(body));
        });
        flight
    }
}

pub(super) type Edition = Result<EditionConfig, ScopeError>;

/// From the real environment and not from `Config`, which drops empty values: an empty `HIDDEN_DESK_OWNER_EMAILS` must
/// refuse, not fall back to the desk lists.
pub(super) fn edition() -> Edition {
    EditionConfig::from_env(|name| std::env::var(name).ok()).map_err(|detail| {
        ScopeError::Desk(DeskResolutionError {
            detail,
            action: "serve a marketplace listing query",
        })
    })
}

/// One build from the database. [`eno_db::Db::run_to_end`] keeps it going, and the service waits for it before it stops.
async fn read(cx: Cx, edition: Edition) -> Result<String, ScopeError> {
    // Without the desks' settings there is no feed: a wrong set is never served.
    let edition = edition?;
    let db = cx.db.clone();
    cx.db
        .run_to_end(async move {
            let origin = site_origin(&cx.config);
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            let now_ms = now.map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX));
            let scope = EditionScope::new(db.clone(), &edition);
            Ok(schema_feed_body(&db, &scope, &origin, now_ms).await?)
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
        // The spec's MIME type for a `.jsonl` feed (Schema Feeds v0.1, Appendix B).
        (
            header::CONTENT_TYPE,
            "application/x-jsonlines; charset=utf-8",
        ),
        (
            header::CACHE_CONTROL,
            "public, s-maxage=600, stale-while-revalidate=60",
        ),
        // Data for agents, not a page: the listing pages are what search should rank.
        (ROBOTS, "noindex"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

fn mounted<S: Clone + Send + Sync + 'static>(route: MethodRouter<S>) -> Router<S> {
    Router::new().route(PATH, route)
}

/// The request is not read: no query, header or cookie changes the answer.
pub fn routes() -> Router<Cx> {
    let cache = Arc::new(FeedCache::default());
    let edition = edition();
    mounted(only_get(move |State(cx): State<Cx>| {
        let (cache, edition) = (Arc::clone(&cache), edition.clone());
        async move { answer(cache.body(move || read(cx, edition)).await) }
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::{
        collections::BTreeMap,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use axum::{
        body::to_bytes,
        http::{Method, Request},
    };
    use eno_db::{Db, DbConfig, RoleCheck};
    use serde_json::Value;
    use tokio::{sync::oneshot, task::JoinHandle};
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript route answered, event by event (`w/area-page-schema_feed_jsonl-1/oracle/x.ts`). The first line holds the
    /// headers of each status; every other line is one scenario.
    const RECORDED: &str = include_str!("../../tests/fixtures/schema_feed_jsonl_cache.jsonl");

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
        let cache = Arc::new(FeedCache::default());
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
            .uri("/schema-feed.jsonl?x=1")
            .header(header::ACCEPT_ENCODING, "gzip")
            .header(header::COOKIE, "a=b");
        routes
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn the_route_sends_the_recorded_headers_and_never_compresses_the_feed() {
        let recorded: BTreeMap<String, BTreeMap<String, String>> =
            serde_json::from_str(RECORDED.split('\n').next().unwrap()).unwrap();
        let feed = "{\"a\":1}\n".repeat(400);
        for (status, body) in [("200", Some(feed.clone())), ("503", None)] {
            let held = body.clone().map(Bytes::from);
            let routes: Router =
                as_next_sends(mounted(only_get(move || async move { answer(held) })));
            let response = ask(&routes, Method::GET).await;
            assert_eq!(response.status().as_str(), status);
            let headers = response.headers();
            for (name, value) in &recorded[status] {
                assert_eq!(headers[name.as_str()], value.as_str(), "{status} {name}");
            }
            // The 503 is plain text, which is compressed.
            assert_eq!(
                headers.contains_key(header::CONTENT_ENCODING),
                body.is_none()
            );
            let compressible = headers[header::VARY]
                .to_str()
                .unwrap()
                .contains("Accept-Encoding");
            assert_eq!(compressible, body.is_none(), "{status}");
            // Nothing but the recorded headers, `Vary` and the length.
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
            let sent = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            match body {
                Some(feed) => assert_eq!(sent, feed),
                None => {
                    let mut text = String::new();
                    let mut packed = flate2::read::GzDecoder::new(&sent[..]);
                    std::io::Read::read_to_string(&mut packed, &mut text).unwrap();
                    assert_eq!(text, REBUILDING);
                }
            }
            let options = ask(&routes, Method::OPTIONS).await;
            assert_eq!(options.status(), StatusCode::NO_CONTENT);
            assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
            let post = ask(&routes, Method::POST).await;
            assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
        }
    }

    /// `HIDDEN_DESK_OWNER_EMAILS` set and empty: no desk, so no feed. Not the desk lists in its place, as when it is unset.
    /// The setting is the process's own, so the test starts itself again with it.
    #[tokio::test]
    async fn an_empty_hide_list_refuses() {
        const NAME: &str = "routes::schema_feed_jsonl::tests::an_empty_hide_list_refuses";
        if std::env::var_os("ENO_SCHEMA_FEED_CHILD").is_none() {
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME, "--nocapture"])
                .env("ENO_SCHEMA_FEED_CHILD", "1")
                .env("NEXT_PUBLIC_ENO_EDITION", "marketplace")
                .env("HIDDEN_DESK_OWNER_EMAILS", "")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&child.stdout);
            assert!(child.status.success(), "{said}");
            assert!(said.contains("1 passed"), "{said}");
            return;
        }
        let nowhere = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
        let db = Db::open(&nowhere.role_check(RoleCheck::Off)).unwrap();
        let scope = EditionScope::new(db, &edition().unwrap());
        let refused = scope.marketplace_listing_scope(None).await;
        assert!(matches!(refused, Err(ScopeError::Desk(_))), "{refused:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_build_that_panics_is_a_failed_build_and_frees_the_next() {
        let cache = Arc::new(FeedCache::default());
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
        tokio::time::advance(RETRY).await;
        assert_eq!(cache.body(good(&calls)).await, Some(Bytes::from("x\n")));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_caller_who_leaves_does_not_end_the_build() {
        let cache = Arc::new(FeedCache::default());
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
}
