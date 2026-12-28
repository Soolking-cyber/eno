//! The answers of `GET /api/auth/providers` that TypeScript gave (`oracle/route.ts`), and what both route files here share in their tests.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{
        HeaderMap, Method,
        header::{ALLOW, CONTENT_TYPE},
    },
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_guard::JSON_CONTENT_TYPE;
use serde_json::Value;

use super::*;
use crate::facebook_connect::tests::Service;

pub(crate) const NOWHERE: &str = "postgresql://nobody@127.0.0.1:9/none";

/// The lines of the recording that have the field `name`.
pub(crate) fn cases(name: &str) -> Vec<Value> {
    let lines = include_str!("../../tests/fixtures/area-auth-2-routes.jsonl").lines();
    let cases = lines.map(|line| serde_json::from_str::<Value>(line).unwrap());
    cases.filter(|case| case.get(name).is_some()).collect()
}

/// `service` is the auth server too. None: no sign-in is configured.
pub(crate) fn cx(service: Option<&Service>, database: &str, more: &[(&str, &str)]) -> Cx {
    let url = service.map(|service| ("NEXT_PUBLIC_SUPABASE_URL", service.url.as_str()));
    let key = service.map(|_| ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    let settings = url.iter().chain(&key).chain(more);
    let settings = settings.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    let database = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&database).unwrap(),
        fetch: service.map_or_else(
            || eno_fetch::Fetch::public().unwrap(),
            |service| service.fetch.clone(),
        ),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

pub(crate) async fn send(routes: &Router, request: Request) -> (u16, HeaderMap, String) {
    let answer = Handler::call(any_service(routes.clone()), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 16).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

pub(crate) fn request(method: Method, path: &str) -> Request {
    let request = Request::builder().method(method).uri(path);
    request.body(Body::empty()).unwrap()
}

const PATH: &str = "/api/auth/providers";

#[tokio::test]
async fn the_answers_of_the_typescript() {
    let cases = cases("providers");
    assert_eq!(cases.len(), 14);
    for case in cases {
        let answer = &case["providers"];
        let service = Service::start();
        service.answers(&json!({ "settings": answer }));
        let configured = (!answer.is_null()).then_some(&service);
        let routes = routes().with_state(cx(configured, NOWHERE, &[]));
        for _ in 0..2 {
            let (status, headers, text) = send(&routes, request(Method::GET, PATH)).await;
            assert_eq!(json!(status), case["status"], "{case}");
            assert_eq!(json!(text), case["text"], "{case}");
            assert_eq!(headers[CACHE_CONTROL], *case["cache"].as_str().unwrap());
            assert_eq!(headers[CONTENT_TYPE], JSON_CONTENT_TYPE);
        }
        // One probe for the service: the second visitor asks nobody.
        assert_eq!(service.asked().len(), usize::from(configured.is_some()));
    }
}

#[tokio::test]
async fn only_get_is_there() {
    let routes = routes().with_state(cx(None, NOWHERE, &[]));
    for (method, status) in [
        (Method::HEAD, 200),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::DELETE, 405),
    ] {
        let (got, headers, body) = send(&routes, request(method.clone(), PATH)).await;
        assert_eq!((got, body.as_str()), (status, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(headers[ALLOW], "GET, HEAD, OPTIONS");
        }
    }
}
