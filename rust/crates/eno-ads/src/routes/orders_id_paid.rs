//! `src/app/api/ads/orders/[id]/paid/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! "I've paid": the shop says that its transfer is sent, and the admins hear it, once. ⛔ It starts no ad. A second press gets the same
//! answer. Any body is ignored.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::exports;
use serde_json::json;
use uuid::Uuid;

use crate::{
    bank::mark_payer_paid,
    dashboard::{Door, Refusal, not_changed, not_found, own_shop, private_json},
};

const PATH: &str = "/api/ads/orders/{id}/paid";

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>,
                           id: Result<Path<String>, PathRejection>,
                           request: Request| {
        // An address that is no text names no order, as an empty one.
        let id = id.map(|Path(id)| id).unwrap_or_default();
        let work = |me, _| paid(&cx, &id, me);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn paid(cx: &Cx, id: &str, me: Uuid) -> Result<Response, Refusal> {
    let shop = own_shop(&cx.db, me).await?.ok_or_else(not_found)?;
    match mark_payer_paid(cx, id, &shop, DbTime::now()).await? {
        Ok((order, _)) => Ok(private_json(StatusCode::OK, &json!({ "order": order }))),
        Err(why) => Err(not_changed(why)),
    }
}
