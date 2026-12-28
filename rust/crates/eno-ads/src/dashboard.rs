//! `src/lib/ads/dashboard.ts`; unit `area:ads#1`, note `area-ads-1.md`.

use crate::stats::AdEventKind;
use crate::stats::AdFigures;
use axum::http::StatusCode;
use axum::response::Response;
use eno_core::cx::Cx;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Serialize;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdsReadError {}

/// The only query most handlers own. Put it beside Caller: every ads route needs it.
pub async fn own_shop(db: &Db, profile_id: Uuid) -> Result<Option<String>, DbError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct DashboardAd {
    pub figures: AdFigures,
    pub hours: i64,
    pub target: Option<AdTargetView>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AdTargetView {
    Creative {
        headline: String,
        advertiser_name: String,
        image_url: String,
        status: String,
    },
    Listing {
        title: Option<String>,
    },
}

pub async fn dashboard_ads(
    cx: &Cx,
    seller_id: &str,
    now: DbTime,
) -> Result<Vec<DashboardAd>, AdsReadError> {
    todo!()
}

pub fn beacon(body_start: &[u8]) -> Option<(AdEventKind, Option<String>)> {
    todo!()
}

pub fn private_json(status: StatusCode, body: &impl Serialize) -> Response {
    todo!()
}
