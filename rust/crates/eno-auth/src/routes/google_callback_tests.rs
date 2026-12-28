//! Google itself is `google_oauth_tests.rs`'s. The other two routes are here because they need nobody but the auth server.
#![allow(clippy::unwrap_used, reason = "test code")]

use tower::ServiceExt;

use super::*;
use crate::routes::{
    confirm, google_start,
    return_tests::{Case, compare, text},
};

const RECORDED: &str = include_str!("../../tests/fixtures/area-page-lang-1-google.jsonl");

#[tokio::test]
async fn google_brings_a_visitor_back_as_in_typescript() {
    compare("google/callback", RECORDED, 20, async |case: Case| {
        let visit = Visit::new(&case.request);
        let origin = AuthOrigin::new(&case.cx.config).canonical(&visit.headers, &visit.url);
        let server = AuthServer::new(&case.cx.config).unwrap();
        let exchange = async |code: &str, verifier: &str| {
            let event = json!(["exchange", code, origin, verifier]);
            case.events.lock().unwrap().push(event);
            text(&case.world["exchange"]).ok_or(ExchangeFailure::Network)
        };
        callback(&case.cx, &origin, server, &visit, exchange).await
    })
    .await;
}

#[tokio::test]
async fn a_visitor_goes_to_google_as_in_typescript() {
    compare("google/start", RECORDED, 10, async |case: Case| {
        google_start::routes()
            .with_state(case.cx)
            .oneshot(case.request)
            .await
            .unwrap()
    })
    .await;
}

#[tokio::test]
async fn a_link_from_a_mail_signs_in_as_in_typescript() {
    compare("confirm", RECORDED, 20, async |case: Case| {
        confirm::routes()
            .with_state(case.cx)
            .oneshot(case.request)
            .await
            .unwrap()
    })
    .await;
}
