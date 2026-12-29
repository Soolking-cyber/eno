//! `src/app/api/ads/ucp/[id]/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! What `/dashboard/ads/pay/[id]` shows of a checkout that an AI agent started: the ad, its price, and the order once this person's shop made
//! it. Whoever is signed in and has the link may read it, also without a shop.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::Response,
};
use eno_ads::dashboard::{Door, Refusal, not_found, own_shop, private_json};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::only_get;
use serde_json::json;
use uuid::Uuid;

use crate::ucp_checkout::pay_summary;

const PATH: &str = "/api/ads/ucp/{id}";

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>,
                          id: Result<Path<String>, PathRejection>,
                          request: Request| {
        // An address that is no text names no checkout, as an empty one.
        let id = id.map(|Path(id)| id).unwrap_or_default();
        let work = |me, _| read(&cx, &id, me);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, only_get(get))
}

async fn read(cx: &Cx, id: &str, me: Uuid) -> Result<Response, Refusal> {
    let shop = own_shop(&cx.db, me).await?;
    let summary = pay_summary(cx, id, shop.as_deref(), DbTime::now()).await?;
    let summary = summary.ok_or_else(not_found)?;
    Ok(private_json(
        StatusCode::OK,
        &json!({ "checkout": summary }),
    ))
}

#[cfg(test)]
#[path = "ads_ucp_tests.rs"]
mod tests;
