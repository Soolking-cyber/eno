//! `src/app/api/ads/mine/route.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! What `/dashboard/ads` asks for every ten seconds: the shop's ads with their live figures, and its bank orders that still wait for their
//! transfer. ⛔ It is given the same [`AdStats`] as the route that takes the events, and moves together with it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{DbErrorKind, DbTime};
use eno_guard::only_get;
use serde::Serialize;
use uuid::Uuid;

use crate::{
    bank::{ShopOrder, shop_bank_orders},
    dashboard::{DashboardAd, Door, Refusal, dashboard_ads, own_shop, private_json},
    stats::{AdStats, AdStatsError},
};

const PATH: &str = "/api/ads/mine";

pub fn routes(stats: Arc<AdStats>) -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>, request: Request| {
        let work = |me, _| mine(&cx, &stats, me);
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, only_get(get))
}

/// No shop: both lists are empty.
#[derive(Default, Serialize)]
struct Lists {
    ads: Vec<DashboardAd>,
    orders: Vec<ShopOrder>,
}

#[derive(Serialize)]
struct Mine {
    #[serde(flatten)]
    lists: Lists,
    updated_at: DbTime,
}

async fn mine(cx: &Cx, stats: &AdStats, me: Uuid) -> Result<Response, Refusal> {
    let lists = match own_shop(&cx.db, me).await? {
        None => Lists::default(),
        Some(shop) => match read(cx, stats, &shop).await {
            // Before the tables of the ads exist.
            Err(AdStatsError::Db(error)) if error.kind() == DbErrorKind::SchemaMismatch => {
                tracing::error!(%error, op = "ads.mine.before-ddl");
                Lists::default()
            }
            read => read?,
        },
    };
    let updated_at = DbTime::now();
    Ok(private_json(StatusCode::OK, &Mine { lists, updated_at }))
}

/// One after the other: together they would take five places of the pool.
async fn read(cx: &Cx, stats: &AdStats, shop: &str) -> Result<Lists, AdStatsError> {
    let ads = dashboard_ads(&cx.db, stats, shop, DbTime::now()).await?;
    let orders = shop_bank_orders(cx, shop, DbTime::now()).await;
    let orders = orders.map_err(AdStatsError::Db)?;
    Ok(Lists { ads, orders })
}

#[cfg(test)]
#[path = "ads_tests.rs"]
mod tests;
