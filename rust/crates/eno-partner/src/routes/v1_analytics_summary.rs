//! `src/app/api/v1/analytics/summary/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! The shop in seven numbers.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_base::listing_removed::LISTING_REMOVED;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ClientIp, exports};
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, or_500},
};
use serde::Serialize;
use serde_json::json;

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1/analytics/summary", exports().get(read).done())
}

#[derive(Serialize, sqlx::FromRow)]
struct Summary {
    /// Also those whose status is none of the three below.
    total_listings: i64,
    total_views: i64,
    total_leads: i64,
    /// The held ones too.
    active: i64,
    sold: i64,
    hidden: i64,
    held: i64,
}

async fn read(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("analytics:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let summary = summary(&grants.db, &auth.seller_id).await;
    let answer = summary
        .map(|summary| reply.ok(&json!({ "summary": summary }), Some(&rate), StatusCode::OK));
    or_500(answer, "v1.analytics.summary")
}

async fn summary(db: &Db, shop: &str) -> Result<Summary, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT count(*) AS total_listings, coalesce(sum(views), 0) AS total_views,
            coalesce(sum("contactCount"), 0) AS total_leads,
            count(*) FILTER (WHERE status = 'active') AS active, count(*) FILTER (WHERE status = 'sold') AS sold,
            count(*) FILTER (WHERE status = 'hidden') AS hidden,
            count(*) FILTER (WHERE status = 'active' AND NOT verified) AS held
            FROM "Listing" WHERE "sellerId" = $1 AND status <> $2"#,
    )
    .bind(shop)
    .bind(LISTING_REMOVED)
    .fetch_one(db)
    .await?)
}
