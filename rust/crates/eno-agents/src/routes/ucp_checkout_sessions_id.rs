//! `src/app/api/ucp/checkout-sessions/[id]/route.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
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

use crate::ucp_checkout::{get_checkout, update_checkout};
use crate::ucp_checkout_http::{Op, checkout_options, outcome, ucp_checkout};

async fn get(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let own = cx.clone();
    let run = |_: Value, profile: String| async move {
        outcome(get_checkout(&own, &id, &profile, DbTime::now()).await)
    };
    ucp_checkout(&cx, &ip, request, Op::Read, run).await
}

async fn put(
    State(cx): State<Cx>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    let own = cx.clone();
    let run = |body: Value, profile: String| async move {
        outcome(update_checkout(&own, &id, &body, &profile, DbTime::now()).await)
    };
    ucp_checkout(&cx, &ip, request, Op::Change, run).await
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(checkout_options).put(put);
    Router::new().route("/api/ucp/checkout-sessions/{id}", methods.done())
}
