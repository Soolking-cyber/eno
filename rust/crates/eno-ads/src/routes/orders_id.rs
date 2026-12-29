//! `src/app/api/ads/orders/[id]/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! One bank order of the shop, with the code while it waits for its transfer. Another shop's order is a 404, as one that never was.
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
use eno_guard::only_get;
use serde_json::json;
use uuid::Uuid;

use crate::{
    bank::get_bank_order,
    dashboard::{Door, Refusal, not_found, own_shop, private_json},
};

const PATH: &str = "/api/ads/orders/{id}";

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>,
                          id: Result<Path<String>, PathRejection>,
                          request: Request| {
        // An address that is no text names no order, as an empty one.
        let id = id.map(|Path(id)| id).unwrap_or_default();
        let work = |me, _| read(&cx, &id, me);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, only_get(get))
}

async fn read(cx: &Cx, id: &str, me: Uuid) -> Result<Response, Refusal> {
    let shop = own_shop(&cx.db, me).await?.ok_or_else(not_found)?;
    let order = get_bank_order(cx, id, &shop, DbTime::now()).await?;
    let order = order.ok_or_else(not_found)?;
    Ok(private_json(StatusCode::OK, &json!({ "order": order })))
}
