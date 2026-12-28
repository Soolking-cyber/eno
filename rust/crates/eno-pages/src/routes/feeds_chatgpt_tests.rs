//! The two addresses of the ChatGPT feed, over a body that is already kept: no database is asked.

use std::{io::Read, sync::Arc, time::Duration};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request},
    response::Response,
};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use flate2::read::GzDecoder;
use tower::ServiceExt;

use super::*;
use crate::{chatgpt_feed_body::BodyCache, routes::feeds_chatgpt};

fn router(bodies: &Arc<BodyCache>) -> Router {
    let settings = FeedSettings::new(None, Arc::clone(bodies));
    let database = DbConfig::new("postgres://nobody@127.0.0.1:9/none").unwrap();
    let cx = Cx {
        db: Db::open(&database.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    feeds_chatgpt::router(settings.clone())
        .merge(super::router(settings))
        .with_state(cx)
}

async fn ask(router: &Router, method: Method, uri: &str) -> Response {
    let request = Request::builder().method(method).uri(uri);
    let request = request.body(Body::empty()).unwrap();
    router.clone().oneshot(request).await.unwrap()
}

async fn bytes(response: Response) -> Vec<u8> {
    let body = to_bytes(response.into_body(), usize::MAX).await;
    body.unwrap().to_vec()
}

fn header(response: &Response, name: &str) -> String {
    let value = response.headers().get(name);
    value
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_kept_body_is_sent_plain_and_packed() {
    let bodies = Arc::<BodyCache>::default();
    let body = "{\"item_id\":\"é 🏠\"}\n".repeat(200);
    bodies.put(true, &body, Duration::from_secs(3590));
    bodies.put(false, "all\n", Duration::ZERO);
    let router = router(&bodies);

    let plain = ask(&router, Method::GET, "/api/feeds/chatgpt").await;
    assert_eq!(plain.status(), 200);
    assert_eq!(
        header(&plain, "content-type"),
        "application/jsonl; charset=utf-8"
    );
    assert_eq!(
        header(&plain, "content-disposition"),
        "inline; filename=\"eno-chatgpt-products.jsonl\""
    );
    assert_eq!(header(&plain, "cache-control"), "public, max-age=300");
    assert_eq!(header(&plain, "x-robots-tag"), "noindex");
    assert_eq!(bytes(plain).await, body.as_bytes());

    // Only `0` turns the mock filter off, and the first value counts.
    for (query, want) in [
        ("?exclude_mock=0", "all\n"),
        ("?exclude_mock=0&exclude_mock=1", "all\n"),
        ("?exclude_mock=1&exclude_mock=0", body.as_str()),
        ("?exclude_mock=false", body.as_str()),
    ] {
        let answer = ask(&router, Method::GET, &format!("/api/feeds/chatgpt{query}")).await;
        assert_eq!(bytes(answer).await, want.as_bytes(), "{query}");
    }

    for _ in 0..2 {
        let packed = ask(
            &router,
            Method::GET,
            "/api/feeds/chatgpt.jsonl.gz?exclude_mock=0",
        )
        .await;
        assert_eq!(packed.status(), 200);
        assert_eq!(header(&packed, "content-type"), "application/gzip");
        assert_eq!(
            header(&packed, "content-disposition"),
            "attachment; filename=\"eno-chatgpt-products.jsonl.gz\""
        );
        assert_eq!(
            header(&packed, "cache-control"),
            "public, max-age=300, no-transform"
        );
        assert_eq!(header(&packed, "x-robots-tag"), "noindex");
        assert_eq!(header(&packed, "content-encoding"), "");
        let packed = bytes(packed).await;
        assert_eq!(packed.get(..2), Some(&[0x1f, 0x8b][..]));
        let mut text = String::new();
        GzDecoder::new(packed.as_slice())
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, body);
    }

    let head = ask(&router, Method::HEAD, "/api/feeds/chatgpt").await;
    assert_eq!(head.status(), 200);
    let post = ask(&router, Method::POST, "/api/feeds/chatgpt").await;
    assert_eq!(post.status(), 405);
}

#[tokio::test]
async fn an_empty_feed_is_a_503_and_is_kept() {
    let bodies = Arc::<BodyCache>::default();
    bodies.put(true, "", Duration::ZERO);
    let router = router(&bodies);
    for uri in ["/api/feeds/chatgpt", "/api/feeds/chatgpt.jsonl.gz"] {
        let answer = ask(&router, Method::GET, uri).await;
        assert_eq!(answer.status(), 503);
        assert_eq!(header(&answer, "content-type"), "application/json");
        assert_eq!(header(&answer, "retry-after"), "3600");
        assert_eq!(bytes(answer).await, br#"{"error":"feed_empty"}"#);
    }
}
