//! `src/app/api/ucp/checkout-sessions/[id]/cancel/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! Only before an order exists. The body is read and enters the hash of the call, nothing more.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Path, Request, State},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ClientIp, exports};
use serde_json::Value;

use crate::ucp_checkout::cancel_checkout;
use crate::ucp_checkout_http::{Op, checkout_options, outcome, ucp_checkout};

async fn post(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let own = cx.clone();
    let run = |_: Value, profile: String| async move {
        outcome(cancel_checkout(&own, &id, &profile, DbTime::now()).await)
    };
    ucp_checkout(&cx, &ip, request, Op::Change, run).await
}

pub fn routes() -> Router<Cx> {
    let methods = exports().options(checkout_options).post(post).done();
    Router::new().route("/api/ucp/checkout-sessions/{id}/cancel", methods)
}
