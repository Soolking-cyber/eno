//! `src/app/api/ads/review/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The free review of the shop's own ad, before any order. The answer is always 200 with what [`AdReviewer::review_creative`] says, also when
//! that is a refusal, a full budget or a judge that is down. ⛔ While such ads are in their private test, nobody else gets as far as a review:
//! it pays two models.
#![warn(unused, clippy::all, clippy::todo)]

use std::{future::Future, sync::Arc};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_ai::import_photo_check;
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Limit, code, exports};
use eno_trust::{ai_moderation, media};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    creative_gate::creative_ads_allowed,
    creative_review::{AdReviewer, ReviewOutcome, ReviewView},
    dashboard::{Door, Refusal, own_shop, private_json, read_body},
};

const PATH: &str = "/api/ads/review";
/// For each person, counted before the body is read.
const PER_PERSON: Limit = Limit {
    bucket: "ad-review-form",
    max: 30,
    window_sec: 3600,
    strict: false,
};

/// [`AdReviewer`], or in the tests one that asks nobody.
pub trait Reviews: Send + Sync + 'static {
    fn review(
        &self,
        seller_id: &str,
        creative: &Value,
    ) -> impl Future<Output = Result<ReviewView, Error>> + Send;
}

impl<P> Reviews for AdReviewer<P>
where
    P: import_photo_check::Pixels + ai_moderation::Pixels + media::Pixels + Send + 'static,
{
    async fn review(&self, seller_id: &str, creative: &Value) -> Result<ReviewView, Error> {
        let done = self.review_creative(seller_id, creative, DbTime::now());
        Ok(match done.await? {
            ReviewOutcome::Approved { view, .. }
            | ReviewOutcome::Refused { view, .. }
            | ReviewOutcome::Unavailable(view)
            | ReviewOutcome::Limited(view) => view,
        })
    }
}

pub fn routes<R: Reviews>(reviewer: Arc<R>) -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let work = |me, request| review(&cx, &reviewer, me, request);
        door.person(&cx, Some(&PER_PERSON), request, work).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn review<R: Reviews>(
    cx: &Cx,
    reviewer: &Arc<R>,
    me: Uuid,
    request: Request,
) -> Result<Response, Refusal> {
    let mut body = read_body(request).await?;
    let creative = body.get_mut("creative").map(Value::take);
    let creative = creative.filter(Value::is_object);
    let creative = creative.ok_or(ApiError::bad_request())?;
    let forbidden = |code| ApiError::new(code, StatusCode::FORBIDDEN);
    let shop = own_shop(&cx.db, me).await?;
    let shop = shop.ok_or(forbidden(code!("no_shop")))?;
    if !creative_ads_allowed(cx, Some(&me.to_string())).await? {
        return Err(forbidden(code!("creative_ads_not_open")).into());
    }
    let reviewer = reviewer.clone();
    // Two judges are paid, so what they say is stored even when the visitor has gone.
    let done = async move { reviewer.review(&shop, &creative).await };
    let view = cx.db.run_to_end(done).await?;
    Ok(private_json(StatusCode::OK, &json!({ "review": view })))
}
