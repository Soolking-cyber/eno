//! `src/lib/ads/dashboard.ts`; unit `area:ads#1`, note `area-ads-1.md`.
//!
//! The ads of a person's shop with their live figures, and its orders that still wait for their bank transfer, for `/dashboard/ads`. Both are
//! read by functions that want the person's live session (`scripts/rust-login-ads.sql`): the service's login has no right on the tables. What the routes under `/api/ads/` share stands here as well, because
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
use js_compat::number;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    bank::{
        BANK_ORDER_TTL_MS, BankOrderStatus, Closed, OrderFacts, OrderKind, ShopOrder, later,
        said_paid,
    },
    bank_periods::BankPeriod,
    book::AdError,
    stats::{AdFacts, AdFigures, AdStats, AdStatsError, HourRow},
};

/// Older hours of a long ad stay in its own `GET /api/v1/ads/{id}/stats`.
const HOURS_BACK_MS: i64 = 14 * 86_400_000;
/// The longest id that a body may name, in characters: zod counts no UTF-16 units.
const LONGEST_ID: usize = 64;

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
/// those of the last 14 days. `stats` is the one of this process: what it counted and has not written yet is in the figures. What another
/// process has not written, up to ten seconds of it, is not.
///
/// # Errors
/// Those of the database, and an amount that is no number.
pub async fn dashboard_ads(
    db: &Db,
    stats: &AdStats,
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
            figures: stats.figures(&ad.facts, rows, now)?,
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
