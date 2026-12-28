//! `src/app/api/v1/analytics/listings/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! What each listing of the shop gained in views and leads, day by day.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::RawQuery,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::cx::Cx;
use eno_guard::{ClientIp, exports};
use eno_listings::listing_analytics::{AnalyticsOpts, InvalidRange, get_listing_analytics};
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, or_500},
};
use js_compat::url::Query;

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1/analytics/listings", exports().get(read).done())
}

async fn read(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("analytics:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let query = Query::parse(query.as_deref().unwrap_or_default());
    let asked = |name: &str| query.get(name).map(str::to_owned);
    let options = AnalyticsOpts {
        from: asked("from"),
        to: asked("to"),
        limit: asked("limit"),
        cursor: asked("cursor"),
    };
    let answer = get_listing_analytics(&grants.db, &auth.seller_id, options).await;
    let answer = answer.map(|figures| match figures {
        Ok(figures) => reply.ok(&figures, Some(&rate), StatusCode::OK),
        Err(InvalidRange) => {
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            let (code, message) = (InvalidRange::CODE, InvalidRange::MESSAGE);
            reply.error(status, code, message, Some(&rate))
        }
    });
    or_500(answer, "v1.analytics.listings")
}
