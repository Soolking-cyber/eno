//! `src/lib/ads/dashboard.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The ads of a shop with their live figures, for `/dashboard/ads`. What the routes under `/api/ads/` share stands here as well, because
//! two of them live in `eno-agents`: who asks ([`Door`]), which shop is theirs, and the answer that no cache keeps.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, fmt, future::Future, net::IpAddr, sync::OnceLock};

use axum::{
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, ClientIp, JSON_BODY_CAP, Json, Limit, code, enforce, read_json_within};
use eno_session::admin::{Caller, put_set_cookies};
use indexmap::IndexSet;
use js_compat::number;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    bank::Closed,
    book::AdError,
    stats::{AdFacts, AdFigures, AdStats, AdStatsError, HourRow},
};

/// A paid ad's statuses. ⛔ Never a bank order's own (`awaiting_transfer`, `cancelled`): an order has no figures, and the page lists those
/// that wait apart.
const LIVE: [&str; 4] = ["active", "pending", "unknown", "review"];
const MOST_ADS: i64 = 50;
/// Older hours of a long ad stay in its own `GET /api/v1/ads/{id}/stats`.
const HOURS_BACK_MS: i64 = 14 * 86_400_000;
/// More than [`MOST_ADS`] ads have in that time. The newest first, so that a cap ever reached drops the oldest.
const MOST_HOURS: i64 = 20_000;
/// The longest id that a body may name, in characters: zod counts no UTF-16 units.
const LONGEST_ID: usize = 64;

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
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct AdHourRow {
    ad_id: String,
    #[sqlx(flatten)]
    hour: HourRow,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Shown {
    id: String,
    headline: String,
    advertiser_name: String,
    image_url: String,
    status: String,
}

/// The shop's last 50 ads, the newest first. `stats` is the one of this process: what it counted and has not written yet is in the figures.
/// Impressions and clicks are those of the whole run, invalid traffic and reach those of the last 14 days.
///
/// # Errors
/// Those of the database, and an amount that is no number.
pub async fn dashboard_ads(
    db: &Db,
    stats: &AdStats,
    seller_id: &str,
    now: DbTime,
) -> Result<Vec<DashboardAd>, AdStatsError> {
    let ads: Vec<ShopAd> = sqlx::query_as(
        r#"SELECT id, "listingId", "creativeId", status, "startsAt", "endsAt", amount, asset, impressions, clicks, "durationSec"
           FROM "ListingAd" WHERE "sellerId" = $1 AND status = ANY($2) ORDER BY "createdAt" DESC, id DESC LIMIT $3"#,
    )
    .bind(seller_id)
    .bind(LIVE)
    .bind(MOST_ADS)
    .fetch_all(db)
    .await?;
    if ads.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = ads.iter().map(|ad| ad.facts.id.as_str()).collect();
    let named = |id: fn(&AdFacts) -> Option<&str>| -> Vec<&str> {
        let ids: IndexSet<&str> = ads.iter().filter_map(|ad| id(&ad.facts)).collect();
        ids.into_iter().collect()
    };
    let creative_ids = named(creative_of);
    let listing_ids = named(listing_of);
    let since = DbTime::from_millis(now.millis().saturating_sub(HOURS_BACK_MS));

    let hours = async {
        let rows = sqlx::query_as::<_, AdHourRow>(
            r#"SELECT "adId", bucket, impressions, clicks, invalid, "reachNew" FROM "AdStat"
               WHERE "adId" = ANY($1) AND bucket >= $2 ORDER BY bucket DESC LIMIT $3"#,
        );
        let rows = rows.bind(&ids).bind(since).bind(MOST_HOURS);
        rows.fetch_all(db).await
    };
    let creatives = async {
        if creative_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, Shown>(
            r#"SELECT id, headline, "advertiserName", "imageUrl", status FROM "AdCreative"
               WHERE id = ANY($1) AND "sellerId" = $2"#,
        );
        rows.bind(&creative_ids).bind(seller_id).fetch_all(db).await
    };
    let listings = async {
        if listing_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query_as::<_, (String, String)>(
            r#"SELECT id, title FROM "Listing" WHERE id = ANY($1) AND "sellerId" = $2"#,
        );
        rows.bind(&listing_ids).bind(seller_id).fetch_all(db).await
    };
    let (hours, creatives, listings) = tokio::try_join!(hours, creatives, listings)?;

    let mut hours_of: HashMap<String, Vec<HourRow>> = HashMap::new();
    for row in hours {
        hours_of.entry(row.ad_id).or_default().push(row.hour);
    }
    let creatives: HashMap<&str, &Shown> = creatives.iter().map(|c| (c.id.as_str(), c)).collect();
    let titles: HashMap<String, String> = listings.into_iter().collect();
    let ads = ads.iter().map(
        |ShopAd {
             facts,
             duration_sec,
         }| {
            let creative = creative_of(facts).and_then(|id| creatives.get(id));
            let target = match (creative, listing_of(facts)) {
                (Some(c), _) => Some(AdTargetView::Creative {
                    headline: c.headline.clone(),
                    advertiser_name: c.advertiser_name.clone(),
                    image_url: c.image_url.clone(),
                    status: c.status.clone(),
                }),
                (None, Some(id)) => Some(AdTargetView::Listing {
                    title: titles.get(id).cloned(),
                }),
                (None, None) => None,
            };
            let rows = hours_of.get(&facts.id).map_or(&[][..], Vec::as_slice);
            Ok(DashboardAd {
                figures: stats.figures(facts, rows, now)?,
                hours: number::round(f64::from(*duration_sec) / 3600.0) as i64,
                target,
            })
        },
    );
    ads.collect()
}

/// An id that is "" is none.
fn creative_of(ad: &AdFacts) -> Option<&str> {
    ad.creative_id.as_deref().filter(|id| !id.is_empty())
}

fn listing_of(ad: &AdFacts) -> Option<&str> {
    ad.listing_id.as_deref().filter(|id| !id.is_empty())
}

// ── What the routes share ──

/// The id of this person's shop. A person has at most one.
///
/// # Errors
/// Those of the database.
pub async fn own_shop(db: &Db, profile_id: Uuid) -> Result<Option<String>, DbError> {
    let shop = sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE "ownerId" = $1"#);
    Ok(shop.bind(profile_id).fetch_optional(db).await?)
}

/// JSON that no cache may keep.
pub fn private_json(status: StatusCode, body: &impl Serialize) -> Response {
    let mut answer = (status, Json(body)).into_response();
    let headers = answer.headers_mut();
    let private = HeaderValue::from_static("private, no-store");
    headers.insert(header::CACHE_CONTROL, private);
    answer
}

/// Why a route gives no answer of its own.
#[derive(Debug)]
pub enum Refusal {
    Code(ApiError),
    /// Nobody expected it: the log gets these words, the visitor `internal_error`.
    Fault(String),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Code(error)
    }
}

/// An error of the program. Not of any type: [`ApiError`] is an answer.
macro_rules! faults {
    ($($error:ty),*) => {$(
        impl From<$error> for Refusal {
            fn from(error: $error) -> Self {
                Self::Fault(error.to_string())
            }
        }
    )*};
}
faults!(DbError, AdStatsError, AdError, Error);

/// `throw new ApiError('not_found', 404)`
#[must_use]
pub fn not_found() -> Refusal {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into()
}

/// Why an order did not change, as an answer. ⛔ It names no time to wait, also for the order that others kept writing.
#[must_use]
pub fn not_changed(why: Closed) -> Refusal {
    match why {
        Closed::NotFound => not_found(),
        Closed::OrderClosed => ApiError::new(code!("order_closed"), StatusCode::CONFLICT).into(),
        Closed::Busy => ApiError::new(code!("busy"), StatusCode::SERVICE_UNAVAILABLE).into(),
    }
}

/// `route({ auth: 'userId' })`: who asks, then the limit, then the work. One for each route.
pub struct Door {
    path: &'static str,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

impl fmt::Debug for Door {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Door").field(&self.path).finish()
    }
}

impl Door {
    #[must_use]
    pub const fn new(path: &'static str) -> Self {
        Self {
            path,
            auth: OnceLock::new(),
        }
    }

    /// The token is enough, and its `sub` is the key of the limit. `work` gets the person and the request, its body unread.
    pub async fn person<F>(
        &self,
        cx: &Cx,
        limit: Option<&Limit>,
        request: Request,
        work: impl FnOnce(Uuid, Request) -> F,
    ) -> Response
    where
        F: Future<Output = Result<Response, Refusal>>,
    {
        // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!(path = self.path, "no sign-in with these settings");
            return ApiError::auth_required().into_response();
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        let caller = Caller::new(cx, http, request.headers(), visitor);
        let method = request.method().clone();
        let done = async {
            let me = caller.profile_id().await.filter(|id| !id.is_empty());
            let me = me.ok_or(ApiError::auth_required())?;
            if let Some(limit) = limit {
                enforce(&cx.db, limit, me).await?;
            }
            let me = Uuid::parse_str(me)
                .map_err(|_| Refusal::Fault("a session that names no account".to_owned()))?;
            work(me, request).await
        };
        let mut answer = match done.await {
            Ok(answer) => answer,
            Err(Refusal::Code(error)) => error.into_response(),
            Err(Refusal::Fault(error)) => {
                tracing::error!(op = "route.unhandled", %error, path = self.path, %method);
                ApiError::internal().into_response()
            }
        };
        put_set_cookies(&caller, answer.headers_mut());
        answer
    }
}

/// The JSON of a request whose route has a schema. What is wrong with it is told as `route()` does: 413 for too much, 400 for the rest.
///
/// # Errors
/// That answer.
pub async fn read_body(request: Request) -> Result<Value, ApiError> {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    body.map_err(|fault| fault.or(code!("bad_request")))
}

/// `z.string().max(64)` of the field `name`; with `.optional()` a missing one is `None`, while `null` is refused.
///
/// # Errors
/// 400.
pub fn short_text(body: &Value, name: &str) -> Result<Option<String>, ApiError> {
    match body.get(name) {
        None => Ok(None),
        Some(Value::String(text)) if text.chars().count() <= LONGEST_ID => Ok(Some(text.clone())),
        Some(_) => Err(ApiError::bad_request()),
    }
}
