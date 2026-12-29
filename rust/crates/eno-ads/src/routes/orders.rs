//! `src/app/api/ads/orders/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The shop orders an ad and gets the code to pay it by bank transfer. Nothing is charged, and no ad starts: that waits for an admin who
//! sees the money. The rules are those of [`create_bank_order`].
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, exports};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    bank::{NewOrder, OrderRefusal, create_bank_order},
    bank_periods::BankPeriod,
    dashboard::{Door, Refusal, own_shop, private_json, read_body, short_text},
};

const PATH: &str = "/api/ads/orders";

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let work = |me, request| order(&cx, me, request);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

struct Asked {
    kind: String,
    listing_id: Option<String>,
    creative_id: Option<String>,
    period: String,
}

/// The schema. Other fields are ignored.
fn asked(body: &Value) -> Result<Asked, ApiError> {
    let word = |name: &str, known: &dyn Fn(&str) -> bool| {
        let word = body.get(name).and_then(Value::as_str);
        let word = word.filter(|word| known(word)).map(str::to_owned);
        word.ok_or(ApiError::bad_request())
    };
    Ok(Asked {
        kind: word("kind", &|kind| ["listing", "creative"].contains(&kind))?,
        listing_id: short_text(body, "listingId")?,
        creative_id: short_text(body, "creativeId")?,
        period: word("period", &|period| BankPeriod::parse(period).is_some())?,
    })
}

async fn order(cx: &Cx, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let asked = asked(&read_body(request).await?)?;
    let made = create_bank_order(
        cx,
        NewOrder {
            // Without a shop the rules decide: what is not on sale is told first.
            seller_id: own_shop(&cx.db, me).await?,
            profile_id: me,
            kind: Some(asked.kind),
            listing_id: asked.listing_id,
            creative_id: asked.creative_id,
            period: Some(asked.period),
            ucp_checkout: None,
            now: DbTime::now(),
        },
    );
    Ok(match made.await? {
        Ok(order) => private_json(StatusCode::CREATED, &json!({ "order": order })),
        Err(refusal) => refused(&refusal),
    })
}

/// ⛔ No [`ApiError`]: here a 429 names no time to wait, and all of them say that no cache may keep them.
fn refused(refusal: &OrderRefusal) -> Response {
    #[derive(Serialize)]
    struct Refused {
        error: crate::bank::OrderRefusalCode,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<&'static str>,
    }
    let status = StatusCode::from_u16(refusal.status).unwrap_or(StatusCode::BAD_REQUEST);
    let refused = Refused {
        error: refusal.code,
        reason: refusal.reason,
    };
    private_json(status, &refused)
}
