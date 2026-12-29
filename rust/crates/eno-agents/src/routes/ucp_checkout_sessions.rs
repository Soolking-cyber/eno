//! `src/app/api/ucp/checkout-sessions/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ClientIp, exports};
use serde_json::Value;

use crate::ucp_checkout::create_checkout;
use crate::ucp_checkout_http::{Op, checkout_options, outcome, ucp_checkout};

async fn post(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
) -> Response {
    let own = cx.clone();
    let run = |body: Value, profile: String| async move {
        let made = create_checkout(&own, &body, &profile, DbTime::now()).await;
        outcome(made.map(Some))
    };
    ucp_checkout(&cx, &ip, request, Op::Create, run).await
}

pub fn routes() -> Router<Cx> {
    let methods = exports().options(checkout_options).post(post).done();
    Router::new().route("/api/ucp/checkout-sessions", methods)
}
