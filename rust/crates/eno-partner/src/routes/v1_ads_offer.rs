//! `src/app/api/v1/ads/offer/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! What an ad costs and where it is shown, for everybody: an agent reads it before it signs in or pays.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ads::{offer::ad_offer, x402_config::X402Config};
use eno_core::cx::Cx;
use eno_db::{BoxFuture, DbTime};
use eno_guard::{Json, exports};
use serde_json::{Value, json};

use super::v1_ads::for_sale;

/// The offer under these settings, or why there is none.
pub(super) trait Offer:
    Fn(Cx, Option<X402Config>) -> BoxFuture<'static, Result<Value, String>>
    + Clone
    + Send
    + Sync
    + 'static
{
}

impl<F> Offer for F where
    F: Fn(Cx, Option<X402Config>) -> BoxFuture<'static, Result<Value, String>>
        + Clone
        + Send
        + Sync
        + 'static
{
}

pub fn routes() -> Router<Cx> {
    group(
        |cx: Cx, cfg: Option<X402Config>| -> BoxFuture<'static, Result<Value, String>> {
            Box::pin(async move {
                let offer = ad_offer(&cx, cfg.as_ref(), DbTime::now()).await;
                let offer = offer.map_err(|error| format!("{error:?}"))?;
                serde_json::to_value(offer).map_err(|error| error.to_string())
            })
        },
    )
}

/// Apart from [`routes`] so that a test can say what the offer is.
pub(super) fn group(offer: impl Offer) -> Router<Cx> {
    let get = async move |State(cx): State<Cx>| read(cx, offer).await;
    Router::new().route("/api/v1/ads/offer", exports().get(get).done())
}

async fn read(cx: Cx, offer: impl Offer) -> Response {
    let offer = match for_sale(&cx) {
        Ok(cfg) => offer(cx, cfg).await,
        Err(error) => Err(error.to_string()),
    };
    match offer {
        Ok(offer) => {
            let kept = [(header::CACHE_CONTROL, "public, max-age=60, s-maxage=300")];
            (kept, Json(offer)).into_response()
        }
        Err(error) => {
            tracing::error!(error, op = "ads.offer", "the offer could not be made");
            let message = "The offer is not available right now.";
            let error = json!({ "error": { "code": "unavailable", "message": message } });
            (StatusCode::SERVICE_UNAVAILABLE, Json(error)).into_response()
        }
    }
}
