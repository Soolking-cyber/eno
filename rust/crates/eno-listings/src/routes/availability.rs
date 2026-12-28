//! `src/app/api/listings/availability/route.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! The daily availability review: what the seller confirms goes back to the top of the feed, what they ticked as sold is marked
//! sold. Only rows of the caller's own shop, and only live ones. While the account may not post, no confirm is applied.

#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::enforcement_machine::{EnforcementState, blocks_posting, normalize_state};
use eno_base::stale::{BUMP_COOLDOWN_DAYS, in_availability_review};
use eno_bridge::Purge;
use eno_core::cx::{Cx, Error};
use eno_core::listing_index::remove_from_index;
use eno_core::ranking::recompute_rank_score_for_listings;
use eno_db::{DbError, DbTime, Window, sqlx};
use eno_guard::{ApiError, Json, code, error_text, exports, read_bytes};
use eno_session::admin::{Profile, put_set_cookies};
use futures_util::{StreamExt, stream};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::saved_listings::{Own, caller};

/// Next cuts a longer body off, and what is left of it parses as nothing.
const MOST_READ: usize = 10 * 1024 * 1024;
/// Of each list.
const MOST_IDS: usize = 500;
/// The search index is told about this many sold listings at a time.
const AT_ONCE: usize = 4;
const AFTER_ANSWER: Duration = Duration::from_secs(120);

pub fn routes() -> Router<Cx> {
    let own = Arc::new(Own::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &own, &request);
        let db = cx.db.clone();
        // As in Next, a visitor who leaves stops nothing.
        let done = db.run_to_end(async move {
            // route() with auth 'profile': no sign-in service is nobody.
            let profile = match &caller {
                Some(caller) => caller.profile().await,
                None => Ok(None),
            };
            let mut response = match profile {
                Ok(Some(profile)) => review(&cx, profile, request)
                    .await
                    .unwrap_or_else(|error| ApiError::from(error).into_response()),
                Ok(None) => ApiError::auth_required().into_response(),
                Err(error) => ApiError::from(error).into_response(),
            };
            if let Some(caller) = &caller {
                put_set_cookies(caller, response.headers_mut());
            }
            Ok::<_, DbError>(response)
        });
        done.await
            .unwrap_or_else(|error| ApiError::from(Error::from(error)).into_response())
    };
    Router::new().route("/api/listings/availability", exports().post(post).done())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Done {
    ok: bool,
    confirmed: u64,
    marked_sold: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirm_refused: Option<&'static str>,
}

/// The strings of an array field, the first 500; anything else is an empty list.
fn ids(body: &Value, name: &str) -> Vec<String> {
    let list = body.get(name).and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(MOST_IDS)
        // An id with a NUL names no row; the database would refuse the whole question (decision 27).
        .filter(|id| !id.contains('\0'))
        .map(str::to_owned)
        .collect()
}

fn refusal_of(state: EnforcementState) -> Option<&'static str> {
    blocks_posting(state).then_some(if state == EnforcementState::Suspended {
        "account_suspended"
    } else {
        "account_held"
    })
}

async fn review(cx: &Cx, profile: Profile, request: Request) -> Result<Response, Error> {
    let seller: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(profile.id)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    let Some(seller) = seller else {
        let refused = ApiError::new(code!("no_storefront"), StatusCode::FORBIDDEN);
        return Ok(refused.into_response());
    };
    let key = profile.id.to_string();
    let limit = cx
        .db
        .rate_limit("availability-review", &key, 30, Window::hours(1));
    if !limit.await.success {
        // Thrown by the handler, so without the wrapper's `retryAfterSeconds`.
        let refused = ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
        return Ok(refused.into_response());
    }
    let invalid = || error_text(StatusCode::BAD_REQUEST, "Invalid body");
    let Ok(bytes) = read_bytes(request, MOST_READ).await else {
        return Ok(invalid());
    };
    let Ok(body) = js_compat::json::parse_bytes(&bytes) else {
        return Ok(invalid());
    };
    // TypeScript answers 500 to `null`: decision 27.
    if body.is_null() {
        return Ok(invalid());
    }
    let asked = Asked {
        confirm: ids(&body, "confirm"),
        sold: ids(&body, "sold"),
        seller,
        profile: profile.id,
        refusal: refusal_of(normalize_state(Some(&profile.enforcement_state))),
        skipped: profile.availability_skips > 0,
    };
    Ok(Json(apply(cx, asked).await?).into_response())
}

struct Asked {
    confirm: Vec<String>,
    sold: Vec<String>,
    seller: String,
    profile: Uuid,
    refusal: Option<&'static str>,
    skipped: bool,
}

async fn apply(cx: &Cx, asked: Asked) -> Result<Done, Error> {
    let Asked {
        confirm,
        sold,
        seller,
        profile,
        refusal,
        skipped,
    } = asked;
    // ⛔ A teacher's profile is never marked sold here: the review does not list it.
    let sold: Vec<String> = if sold.is_empty() {
        Vec::new()
    } else {
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT id, "listingType" FROM "Listing" WHERE id = ANY($1) AND "sellerId" = $2 AND status = 'active'"#,
        )
        .bind(&sold)
        .bind(&seller)
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
        rows.into_iter()
            .filter(|(_, kind)| in_availability_review(Some(kind)))
            .map(|(id, _)| id)
            .collect()
    };
    let now = DbTime::now();
    let mut marked_sold = 0;
    if !sold.is_empty() {
        let done = sqlx::query(
            r#"UPDATE "Listing" SET status = 'sold', "soldAt" = $3, "updatedAt" = $3
               WHERE id = ANY($1) AND "sellerId" = $2 AND status = 'active'"#,
        )
        .bind(&sold)
        .bind(&seller)
        .bind(now)
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
        marked_sold = done.rows_affected();
    }
    let mut confirmed = 0;
    if !confirm.is_empty() && refusal.is_none() {
        let cutoff =
            DbTime::from_millis(now.millis() - BUMP_COOLDOWN_DAYS * 86_400_000).unwrap_or(now);
        // Feed recency only for what was not bumped within the cooldown; the rest only records that it is still there.
        // Each its own statement and at the same time, as TypeScript: a row can be counted by both.
        let bumped = sqlx::query(
            r#"UPDATE "Listing" SET "postedAt" = $3, "availabilityConfirmedAt" = $3, "updatedAt" = $3
               WHERE id = ANY($1) AND "sellerId" = $2 AND status = 'active' AND "listingType" <> 'teacher' AND "postedAt" < $4"#,
        )
        .bind(&confirm)
        .bind(&seller)
        .bind(now)
        .bind(cutoff)
        .execute(cx.db.one_write());
        let refreshed = sqlx::query(
            r#"UPDATE "Listing" SET "availabilityConfirmedAt" = $3, "updatedAt" = $3
               WHERE id = ANY($1) AND "sellerId" = $2 AND status = 'active' AND "listingType" <> 'teacher' AND "postedAt" >= $4"#,
        )
        .bind(&confirm)
        .bind(&seller)
        .bind(now)
        .bind(cutoff)
        .execute(cx.db.one_write());
        let (bumped, refreshed) = tokio::join!(bumped, refreshed);
        confirmed = bumped.map_err(DbError::from)?.rows_affected()
            + refreshed.map_err(DbError::from)?.rows_affected();
        if confirmed > 0 {
            recompute_rank_score_for_listings(&cx.db, &confirm, Some(&seller)).await;
        }
    }
    // Only a sold page changes (it is gone); a confirmed one rides its time window.
    if !sold.is_empty() {
        let mut pages = Purge::default();
        for id in &sold {
            pages.path(&format!("/listings/{id}"));
        }
        cx.bridge.refresh(&cx.db, pages).await;
        let owned = cx.clone();
        cx.db
            .spawn_tracked("availability.index", AFTER_ANSWER, async move {
                stream::iter(sold)
                    .for_each_concurrent(AT_ONCE, |id| {
                        let cx = owned.clone();
                        async move { remove_from_index(&cx, &id).await }
                    })
                    .await;
            });
    }
    // The seller took part: the count of skipped reviews starts again.
    if skipped {
        let db = cx.db.clone();
        cx.db
            .spawn_tracked("availability.resetSkips", AFTER_ANSWER, async move {
                let reset = sqlx::query(
                    r#"UPDATE "Profile" SET "availabilitySkips" = 0, "updatedAt" = $2 WHERE id = $1"#,
                )
                .bind(profile)
                .bind(DbTime::now())
                .execute(db.one_write())
                .await;
                if let Err(error) = reset {
                    tracing::error!(%error, "availability.resetSkips");
                }
            });
    }
    Ok(Done {
        ok: true,
        confirmed,
        marked_sold,
        confirm_refused: refusal.filter(|_| !confirm.is_empty()),
    })
}
