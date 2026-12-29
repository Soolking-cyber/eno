//! `src/lib/ads/dashboard.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The ads of a person's shop with their figures, and its orders that still wait for their bank transfer, for `/dashboard/ads`. Both are read by
//! functions that want the person's live session (`scripts/rust-login-ads.sql`): the service's login has no right on the tables.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;

use eno_db::{Db, DbError, DbTime, sqlx};
use js_compat::number;
use serde::Serialize;
use uuid::Uuid;

use crate::{
    bank::{
        BANK_ORDER_TTL_MS, BankOrderStatus, OrderFacts, OrderKind, ShopOrder, later, said_paid,
    },
    bank_periods::BankPeriod,
    stats::{AdFacts, AdFigures, AdStatsError, HourRow, figures_of},
};

/// Older hours of a long ad stay in its own `GET /api/v1/ads/{id}/stats`.
const HOURS_BACK_MS: i64 = 14 * 86_400_000;

/// Whose shop: the person, and their session, which the database looks up. Both come from a token that was checked.
#[derive(Clone, Copy)]
pub struct Owner {
    pub person: Uuid,
    pub session: Option<Uuid>,
}

/// The figures, and what the ad shows. Write it with `js_compat::json::stringify`, as [`AdFigures`].
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DashboardAd {
    #[serde(flatten)]
    pub figures: AdFigures,
    /// Of the whole run that was bought.
    pub hours: i64,
    pub target: Option<AdTargetView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AdTargetView {
    Creative {
        headline: String,
        advertiser_name: String,
        /// "" for an ad that eno removed.
        image_url: String,
        status: String,
    },
    /// Without a title when the shop has no such listing any more.
    Listing { title: Option<String> },
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ShopAd {
    #[sqlx(flatten)]
    facts: AdFacts,
    duration_sec: i32,
    title: Option<String>,
    headline: Option<String>,
    advertiser_name: Option<String>,
    image_url: Option<String>,
    creative_status: Option<String>,
}

impl ShopAd {
    fn target(&mut self) -> Option<AdTargetView> {
        if let (Some(headline), Some(advertiser_name), Some(image_url), Some(status)) = (
            self.headline.take(),
            self.advertiser_name.take(),
            self.image_url.take(),
            self.creative_status.take(),
        ) {
            return Some(AdTargetView::Creative {
                headline,
                advertiser_name,
                image_url,
                status,
            });
        }
        // An id that is "" is none.
        let listing = self.facts.listing_id.as_deref();
        listing
            .filter(|id| !id.is_empty())
            .map(|_| AdTargetView::Listing {
                title: self.title.take(),
            })
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct AdHourRow {
    ad_id: String,
    #[sqlx(flatten)]
    hour: HourRow,
}

/// The shop's last 50 ads, the newest first; none without a shop. Impressions and clicks are those of the whole run, invalid traffic and reach
/// those of the last 14 days. What Next has counted and not yet written, up to ten seconds of it, is not in the figures.
///
/// # Errors
/// Those of the database, and an amount that is no number.
pub async fn dashboard_ads(
    db: &Db,
    owner: Owner,
    now: DbTime,
) -> Result<Vec<DashboardAd>, AdStatsError> {
    let ads: Vec<ShopAd> = sqlx::query_as(
        r#"SELECT id, "listingId", "creativeId", status, "startsAt", "endsAt", amount, asset, impressions, clicks, "durationSec", title, headline,
             "advertiserName", "imageUrl", "creativeStatus" FROM public.own_ads($1, $2)"#,
    )
    .bind(owner.person)
    .bind(owner.session)
    .fetch_all(db)
    .await?;
    if ads.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = ads.iter().map(|ad| ad.facts.id.as_str()).collect();
    let hours: Vec<AdHourRow> = sqlx::query_as(
        r#"SELECT "adId", bucket, impressions, clicks, invalid, "reachNew" FROM public.own_ad_hours($1, $2, $3, $4)"#,
    )
    .bind(owner.person)
    .bind(owner.session)
    .bind(&ids)
    .bind(later(now, -HOURS_BACK_MS))
    .fetch_all(db)
    .await?;
    let mut hours_of: HashMap<String, Vec<HourRow>> = HashMap::new();
    for row in hours {
        hours_of.entry(row.ad_id).or_default().push(row.hour);
    }
    let ads = ads.into_iter().map(|mut ad| {
        let rows = hours_of.get(&ad.facts.id).map_or(&[][..], Vec::as_slice);
        Ok(DashboardAd {
            figures: figures_of(&ad.facts, rows, &[], now)?,
            hours: number::round(f64::from(ad.duration_sec) / 3600.0) as i64,
            target: ad.target(),
        })
    });
    ads.collect()
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct OrderRow {
    id: String,
    reference: String,
    creative: bool,
    period: Option<String>,
    amount: String,
    created_at: DbTime,
    payer_paid_at: Option<String>,
    target: Option<String>,
}

/// The shop's last 20 orders that still wait for their transfer, the newest first.
///
/// # Errors
/// Those of the database.
pub async fn open_orders(db: &Db, owner: Owner, now: DbTime) -> Result<Vec<ShopOrder>, DbError> {
    let rows: Vec<OrderRow> = sqlx::query_as(
        r#"SELECT id, reference, creative, period, amount, "createdAt", "payerPaidAt", target FROM public.own_ad_orders($1, $2, $3)"#,
    )
    .bind(owner.person)
    .bind(owner.session)
    .bind(later(now, -BANK_ORDER_TTL_MS))
    .fetch_all(db)
    .await?;
    let shown = rows.into_iter().map(|row| ShopOrder {
        order: OrderFacts {
            id: row.id,
            reference: row.reference,
            status: BankOrderStatus::AwaitingTransfer,
            kind: if row.creative {
                OrderKind::Creative
            } else {
                OrderKind::Listing
            },
            period: row
                .period
                .as_deref()
                .and_then(BankPeriod::parse)
                .unwrap_or(BankPeriod::Week),
            amount_vnd: number::from_text(&row.amount),
            created_at: row.created_at,
            expires_at: later(row.created_at, BANK_ORDER_TTL_MS),
        },
        payer_paid_at: row.payer_paid_at.as_deref().and_then(said_paid),
        target: row.target,
    });
    Ok(shown.collect())
}
