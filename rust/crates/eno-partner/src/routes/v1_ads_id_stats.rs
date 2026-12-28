//! `src/app/api/v1/ads/[id]/stats/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! The figures of one ad of the shop, live: what this process counted and has not stored yet is in them. ⛔ So it is given the same
//! [`AdStats`] as the route that takes the events, and moves together with it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Extension, Router,
    extract::{Path, rejection::PathRejection},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::Response,
};
use eno_ads::stats::{AdStats, AdStatsError};
use eno_core::cx::Cx;
use eno_db::{DbErrorKind, DbTime};
use eno_guard::{ClientIp, exports};
use eno_oauth::{auth::resolve_api_key, respond::PartnerApi};
use serde_json::json;

pub fn routes(stats: Arc<AdStats>) -> Router<Cx> {
    let get =
        async move |api: PartnerApi,
                    ip: Extension<ClientIp>,
                    id: Result<Path<String>, PathRejection>,
                    headers: HeaderMap| read(api, ip, id, headers, &stats).await;
    Router::new().route("/api/v1/ads/{id}/stats", exports().get(get).done())
}

async fn read(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
    stats: &AdStats,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("analytics:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    // An address that is no text names no ad, as an empty one.
    let id = id.map(|Path(id)| id).unwrap_or_default();
    let figures = stats.shop_ad_figures(&id, &auth.seller_id, DbTime::now());
    match figures.await {
        Ok(Some(figures)) => {
            let mut answer = reply.ok(&json!({ "stats": figures }), Some(&rate), StatusCode::OK);
            let fresh = HeaderValue::from_static("private, no-store");
            answer.headers_mut().insert(header::CACHE_CONTROL, fresh);
            answer
        }
        Ok(None) => {
            let status = StatusCode::NOT_FOUND;
            let message = "Ad not found in this shop.";
            reply.error(status, "not_found", message, Some(&rate))
        }
        Err(AdStatsError::Db(error)) if error.kind() == DbErrorKind::SchemaMismatch => {
            let status = StatusCode::SERVICE_UNAVAILABLE;
            let message = "Ad figures are not available yet.";
            reply.error(status, "ads_unavailable", message, Some(&rate))
        }
        Err(error) => {
            tracing::error!(%error, op = "ads.stats", "the figures of an ad could not be read");
            let status = StatusCode::INTERNAL_SERVER_ERROR;
            reply.error(status, "internal", "Something went wrong.", Some(&rate))
        }
    }
}
