//! `src/app/api/admin/ads/bank/route.ts`; unit `area:admin-ads#1`, note `area-admin-ads-1.md`.
//!
//! `POST {adId, action}`: an admin settles one bank order. `paid`: the money is in our account, and the ad starts. `cancel`: eno closes the
//! order. A second press changes nothing (`already: true`). `status: "review"` is a 200 as well: the money came, but the ad cannot run.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, JSON_BODY_CAP, Json, code, exports, read_json_within};
use serde::Serialize;
use serde_json::Value;

use crate::{
    admin::{Auth, BankAction, admins_only, unhandled},
    bank::{Closed, admin_cancel_bank_order, mark_bank_order_paid},
    serve::AdServe,
};

pub(crate) const PATH: &str = "/api/admin/ads/bank";
/// In code points: zod's `max` does not count UTF-16 units.
const LONGEST_ID: usize = 64;

#[derive(Serialize)]
struct Cancelled {
    ok: bool,
    already: bool,
}

/// `serve`: the set of ads that the feed serves.
pub fn routes(serve: Arc<AdServe>) -> Router<Cx> {
    routes_for(move || serve.invalidate())
}

/// `cleared`: the ads that the server remembers are out of date.
pub(crate) fn routes_for(cleared: impl Fn() + Clone + Send + Sync + 'static) -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        admins_only(cx, &auth, PATH, request, move |cx, admin, request| {
            settle(cx, admin, request, cleared)
        })
        .await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn settle(
    cx: Cx,
    admin: String,
    request: Request,
    cleared: impl FnOnce() + Send + 'static,
) -> Result<Response, ApiError> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    let (id, action) = asked(&body).ok_or_else(ApiError::bad_request)?;
    let done = match action {
        BankAction::Paid => mark_bank_order_paid(&cx, id, &admin, DbTime::now(), cleared)
            .await
            .map_err(|error| unhandled(PATH, &error))?
            .map(|paid| Json(paid).into_response()),
        BankAction::Cancel => admin_cancel_bank_order(&cx, id, &admin)
            .await
            .map_err(|error| unhandled(PATH, &error))?
            .map(|already| Json(Cancelled { ok: true, already }).into_response()),
    };
    done.map_err(|why| match why {
        Closed::OrderClosed => ApiError::new(code!("order_closed"), StatusCode::CONFLICT),
        Closed::NotFound | Closed::Busy => ApiError::new(code!("not_found"), StatusCode::NOT_FOUND),
    })
}

/// The schema. An id of another form passes here and is not found, as in TypeScript.
fn asked(body: &Value) -> Option<(&str, BankAction)> {
    let id = body.get("adId")?.as_str()?;
    let action = match body.get("action")?.as_str()? {
        "paid" => BankAction::Paid,
        "cancel" => BankAction::Cancel,
        _ => return None,
    };
    (1..=LONGEST_ID)
        .contains(&id.chars().count())
        .then_some((id, action))
}
