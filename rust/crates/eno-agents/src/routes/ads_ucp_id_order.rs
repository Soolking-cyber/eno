//! `src/app/api/ads/ucp/[id]/order/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The shop presses Pay on a checkout that an AI agent started: one bank order for each checkout, however often it is pressed. The body is the
//! line as the page showed it, so that a change since then is not paid unseen.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::Response,
};
use eno_ads::{
    bank_periods::BankPeriod,
    dashboard::{Door, Refusal, own_shop, private_json, read_body, short_text},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, exports};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ucp_checkout::pay_checkout;

const PATH: &str = "/api/ads/ucp/{id}/order";

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>,
                           id: Result<Path<String>, PathRejection>,
                           request: Request| {
        // An address that is no text names no checkout, as an empty one.
        let id = id.map(|Path(id)| id).unwrap_or_default();
        let work = |me, request| pay(&cx, &id, me, request);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn pay(cx: &Cx, id: &str, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let body = read_body(request).await?;
    let listing = short_text(&body, "listingId")?.ok_or(ApiError::bad_request())?;
    let period = body.get("period").and_then(Value::as_str);
    let period = period.and_then(BankPeriod::parse);
    let period = period.ok_or(ApiError::bad_request())?;
    let shop = own_shop(&cx.db, me).await?;
    let done = pay_checkout(cx, id, shop.as_deref(), me, &listing, period, DbTime::now());
    Ok(match done.await? {
        Ok(order) => private_json(StatusCode::CREATED, &json!({ "order": order })),
        Err(refusal) => {
            // Its words are texts of their own, no codes of `errors.ts`.
            let mut body = json!({ "error": refusal.code });
            if let Some(reason) = refusal.reason {
                body["reason"] = reason.into();
            }
            let status = StatusCode::from_u16(refusal.status);
            private_json(status.unwrap_or(StatusCode::BAD_REQUEST), &body)
        }
    })
}
