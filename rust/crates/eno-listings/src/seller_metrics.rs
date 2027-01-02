//! `src/lib/seller-metrics.ts`; unit `shared:lib#50`, note `shared-lib-50.md`.
//!
//! The raw response rate never leaves the server: only a coarse label does, and none without a measured track record.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::app_review_gates::{Gate, Gates};
use eno_base::service_deal::ReviewBasis;
use eno_base::types::SerializedListingCard;
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo};
use eno_db::{Db, DbError, DbTime};
use js_compat::text::to_lower_case;
use serde::Deserialize;
use serde::Serialize;
use sqlx::{FromRow, Postgres, QueryBuilder};

use crate::c_category_category_data::push_scope;
use crate::serialize::{CARD_COLUMNS, CardRow, LISTING_FROM, serialize_listing_card};
use crate::teacher_shelf::ReadError;

pub const RESPONSE_MIN_CONVOS: i64 = 5;
/// From this rate "quickly" (with a sub-hour median) or "usually within a day".
const RESPONSE_FAST_RATE: i32 = 80;
/// Below this rate no label.
const RESPONSE_DAY_FLOOR: i32 = 50;

pub const RESPONSE_METRIC_IS_REAL: bool = true;

/// How many reviews are read before the verified ones are put first.
const REVIEW_SCAN: usize = 20;
const REVIEW_SCAN_PER_SHOWN: usize = 5;

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ResponseBucket {
    pub key: Option<String>,
    pub en: String,
    pub vi: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SellerMetrics {
    pub response_bucket: ResponseBucket,
    pub last_seen_day: Option<String>,
    pub member_since_year: f64,
    pub review_count: f64,
    pub rating: f64,
    pub trust_score: f64,
    pub trust_tier: String,
}

/// The seller columns [`seller_metrics`] reads.
#[derive(Clone, Debug)]
pub struct MetricsSeller {
    pub response_rate: Option<i32>,
    pub response_time: Option<String>,
    /// The nightly job's receipt: without it the stored rate is the default 100.
    pub response_metric_at: Option<DbTime>,
    pub member_since: DbTime,
    pub review_count: i32,
    pub rating: f64,
    pub trust_score: i32,
    pub trust_tier: String,
    /// The owner's presence heartbeat.
    pub last_seen_at: Option<DbTime>,
}

/// One review under the seller. `id` only while the `ugc-safety` gate is on, `basis` only where it has one.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SellerReviewPreview {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub author: String,
    pub rating: i32,
    pub text: String,
    pub verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis: Option<&'static str>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSellerReviews {
    pub reviews: Vec<SellerReviewPreview>,
    pub total: i64,
    pub avg: f64,
}

/// The coarse responsiveness label; an empty one shows nothing.
pub fn response_bucket(
    rate: Option<i32>,
    time: Option<&str>,
    has_receipt: bool,
    convos: i64,
) -> ResponseBucket {
    let label = |key: Option<&str>, en: &str, vi: &str| ResponseBucket {
        key: key.map(str::to_owned),
        en: en.to_owned(),
        vi: vi.to_owned(),
    };
    let nothing = label(None, "", "");
    if !RESPONSE_METRIC_IS_REAL || !has_receipt || convos < RESPONSE_MIN_CONVOS {
        return nothing;
    }
    // No number is no measurement, never a bad one.
    let Some(rate) = rate else {
        return nothing;
    };
    let time = to_lower_case(time.unwrap_or_default());
    // "min" also holds "minute".
    let sub_hour = time.contains("hour") || time.contains("min");
    if rate >= RESPONSE_FAST_RATE && sub_hour {
        label(Some("fast"), "Responds quickly", "Phản hồi nhanh")
    } else if rate >= RESPONSE_FAST_RATE {
        label(
            Some("usuallyDay"),
            "Usually replies within a day",
            "Thường trả lời trong ngày",
        )
    } else if rate >= RESPONSE_DAY_FLOOR {
        label(Some("day"), "Responds within a day", "Phản hồi trong ngày")
    } else {
        label(
            Some("seldom"),
            "Often no reply within a day",
            "Thường không phản hồi trong ngày",
        )
    }
}

/// The display bundle of a seller card. `convos` is the seller's conversations of the last 90 days. The year is UTC's (decision 20).
pub fn seller_metrics(s: &MetricsSeller, convos: i64) -> SellerMetrics {
    SellerMetrics {
        response_bucket: response_bucket(
            s.response_rate,
            s.response_time.as_deref(),
            s.response_metric_at.is_some(),
            convos,
        ),
        last_seen_day: day_coarse(s.last_seen_at.map(|at| at.millis() as f64)),
        member_since_year: f64::from(s.member_since.as_utc().year()),
        review_count: f64::from(s.review_count),
        rating: s.rating,
        trust_score: f64::from(s.trust_score),
        trust_tier: s.trust_tier.clone(),
    }
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReviewRow {
    id: String,
    author: String,
    rating: i32,
    text: String,
    created_at: DbTime,
    #[sqlx(default)]
    conversation_id: Option<String>,
    #[sqlx(default)]
    author_profile_id: Option<String>,
    #[sqlx(default)]
    basis: Option<String>,
}

/// The widest columns of a review, then the two narrower sets for a database without them.
const WITH_BASIS: &str = r#"SELECT id, author, rating, text, "createdAt", "conversationId", "authorProfileId"::text AS "authorProfileId", basis
 FROM "Review" WHERE "sellerId" = $1 ORDER BY "createdAt" DESC, id DESC LIMIT $2"#;
const WITHOUT_BASIS: &str = r#"SELECT id, author, rating, text, "createdAt", "conversationId", "authorProfileId"::text AS "authorProfileId"
 FROM "Review" WHERE "sellerId" = $1 ORDER BY "createdAt" DESC, id DESC LIMIT $2"#;
const PLAIN: &str = r#"SELECT id, author, rating, text, "createdAt" FROM "Review" WHERE "sellerId" = $1
 ORDER BY "createdAt" DESC, id DESC LIMIT $2"#;

/// As [`WITH_BASIS`], for the service's login, which reads no review itself (`scripts/rust-login-small-reads.sql`): instead of the chat and the account
/// only that there is one.
const SHOWN: &str = r#"SELECT id, author, rating, text, "createdAt", CASE WHEN verified THEN 'yes' END AS "conversationId", basis
 FROM public.shown_reviews_of($1, $2) ORDER BY "createdAt" DESC, id DESC"#;

async fn review_rows(
    db: &Db,
    widest: &'static str,
    seller_id: &str,
    scan: i64,
) -> Result<Vec<ReviewRow>, DbError> {
    let read = |sql: &'static str| async move {
        sqlx::query_as::<_, ReviewRow>(sql)
            .bind(seller_id)
            .bind(scan)
            .fetch_all(db)
            .await
            .map_err(DbError::from)
    };
    match read(widest).await {
        Ok(rows) => Ok(rows),
        // After any other failure the columns without `basis` would call a confirmed rental a verified purchase: no badge at all.
        Err(error) if !is_missing_relation(&error) => read(PLAIN).await,
        Err(_) => match read(WITHOUT_BASIS).await {
            Ok(rows) => Ok(rows),
            Err(_) => read(PLAIN).await,
        },
    }
}

/// The seller's `take` newest reviews, the verified ones first, with the stored count and average. `known` spares their read.
///
/// # Errors
/// [`DbError`].
pub async fn top_seller_reviews(
    db: &Db,
    gates: &Gates,
    seller_id: &str,
    take: usize,
    known: Option<(i32, f64)>,
) -> Result<TopSellerReviews, DbError> {
    let scan = scan_of(take);
    let totals = async {
        if known.is_some() {
            return Ok(None);
        }
        sqlx::query_as::<_, (i32, f64)>(
            r#"SELECT "reviewCount", rating FROM "Seller" WHERE id = $1"#,
        )
        .bind(seller_id)
        .fetch_optional(db)
        .await
        .map_err(DbError::from)
    };
    let (totals, rows) = tokio::join!(totals, review_rows(db, WITH_BASIS, seller_id, scan));
    let (totals, rows) = (totals?, rows?);
    let stored = known.or(totals);
    let total = stored.map_or_else(
        || i64::try_from(rows.len()).unwrap_or(i64::MAX),
        |(total, _)| i64::from(total),
    );
    let avg = stored.map_or(0.0, |(_, avg)| avg);
    Ok(TopSellerReviews {
        reviews: previews(gates, rows, take),
        total,
        avg,
    })
}

/// [`top_seller_reviews`] for the service's login. `known`: the stored count and average, which the caller has.
///
/// # Errors
/// [`DbError`].
pub async fn shown_seller_reviews(
    db: &Db,
    gates: &Gates,
    seller_id: &str,
    take: usize,
    known: (i32, f64),
) -> Result<TopSellerReviews, DbError> {
    let rows = review_rows(db, SHOWN, seller_id, scan_of(take)).await?;
    Ok(TopSellerReviews {
        reviews: previews(gates, rows, take),
        total: i64::from(known.0),
        avg: known.1,
    })
}

fn scan_of(take: usize) -> i64 {
    let scan = REVIEW_SCAN.max(take.saturating_mul(REVIEW_SCAN_PER_SHOWN));
    i64::try_from(scan).unwrap_or(i64::MAX)
}

/// The `take` first, the verified ones before the others.
fn previews(gates: &Gates, rows: Vec<ReviewRow>, take: usize) -> Vec<SellerReviewPreview> {
    let with_ids = gates.on(Gate::UgcSafety);
    let some_text = |v: &Option<String>| v.as_deref().is_some_and(|v| !v.is_empty());
    let mut reviews: Vec<SellerReviewPreview> = rows
        .into_iter()
        .map(|r| {
            let verified = some_text(&r.conversation_id) || some_text(&r.author_profile_id);
            let basis = verified
                .then(|| review_basis(r.basis.as_deref()))
                .flatten()
                .map(basis_word);
            SellerReviewPreview {
                id: with_ids.then_some(r.id),
                author: r.author,
                rating: r.rating,
                text: r.text,
                verified,
                basis,
                created_at: r.created_at.to_string(),
            }
        })
        .collect();
    // Stable: the rows came newest first.
    reviews.sort_by_key(|r| !r.verified);
    reviews.truncate(take);
    reviews
}

fn basis_word(basis: ReviewBasis) -> &'static str {
    match basis {
        ReviewBasis::Rental => "rental",
        ReviewBasis::Lesson => "lesson",
        ReviewBasis::Service => "service",
        ReviewBasis::Chat => "chat",
    }
}

/// Which part of the shop's listings one read of the shelf takes.
enum Narrow<'a> {
    /// Posted before the current one.
    Older(DbTime),
    /// Any but these.
    Others(&'a [String]),
}

async fn shelf_read(
    db: &Db,
    scope: &ListingScope,
    seller_id: &str,
    exclude: &str,
    narrow: Narrow<'_>,
    take: usize,
) -> Result<Vec<CardRow>, sqlx::Error> {
    let mut q = QueryBuilder::<Postgres>::new(format!(
        r#"SELECT {CARD_COLUMNS} FROM {LISTING_FROM} WHERE l."sellerId" = "#
    ));
    q.push_bind(seller_id);
    q.push(r#" AND l.verified AND l.status = 'active'"#);
    match narrow {
        Narrow::Older(after) => {
            q.push(" AND l.id <> ");
            q.push_bind(exclude);
            q.push(r#" AND (l."postedAt" < "#);
            q.push_bind(after);
            q.push(r#" OR (l."postedAt" = "#);
            q.push_bind(after);
            q.push(" AND l.id < ");
            q.push_bind(exclude);
            q.push("))");
        }
        Narrow::Others(ids) => {
            q.push(" AND l.id <> ALL(");
            q.push_bind(ids.to_vec());
            q.push(")");
        }
    }
    push_scope(&mut q, scope);
    q.push(r#" ORDER BY l."postedAt" DESC, l.id DESC LIMIT "#);
    q.push_bind(i64::try_from(take).unwrap_or(i64::MAX));
    q.build_query_as().fetch_all(db).await
}

/// Other live listings of the same seller as cards. With `after` (the current one's `postedAt`) those posted just before it, going round to
/// the newest once the oldest is reached; the shelf stays newest first.
///
/// # Errors
/// [`ReadError`]. A stored `images` that is no list fails the whole shelf.
#[allow(clippy::too_many_arguments)]
pub async fn same_seller_listings(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    now: DbTime,
    seller_id: &str,
    exclude: &str,
    take: usize,
    after: Option<DbTime>,
) -> Result<Vec<SerializedListingCard>, ReadError> {
    let scope = scope.scoped_listing(memo, false).await?;
    let rows = shelf_rows(db, &scope, seller_id, exclude, take, after).await?;
    Ok(rows
        .iter()
        .map(|row| serialize_listing_card(row, now))
        .collect::<Result<Vec<_>, _>>()?)
}

/// The shelf's rows, newest first.
async fn shelf_rows(
    db: &Db,
    scope: &ListingScope,
    seller_id: &str,
    exclude: &str,
    take: usize,
    after: Option<DbTime>,
) -> Result<Vec<CardRow>, sqlx::Error> {
    let older = match after {
        Some(after) => {
            shelf_read(db, scope, seller_id, exclude, Narrow::Older(after), take).await?
        }
        None => Vec::new(),
    };
    let mut rows = Vec::new();
    if older.len() < take {
        let mut out: Vec<String> = vec![exclude.to_owned()];
        out.extend(older.iter().map(|r| r.id.clone()));
        let narrow = Narrow::Others(&out);
        rows = shelf_read(db, scope, seller_id, exclude, narrow, take - older.len()).await?;
    }
    rows.extend(older);
    Ok(rows)
}

use eno_base::service_deal::{is_missing_relation, review_basis};

use eno_base::last_seen::day_coarse;

#[cfg(test)]
#[path = "seller_metrics_tests.rs"]
pub(crate) mod tests;
