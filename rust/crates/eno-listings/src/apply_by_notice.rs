//! `src/lib/apply-by-notice.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.
//!
//! The day after a job's "Apply by" day the job is off Google Jobs and off our jobs board, while the listing stays. This tells the
//! employer, once for each day the job has named: a hidden row in `Notification` remembers it, also when the notice was deleted.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use eno_base::admin_macros::{Locale2, pick_locale};
use eno_core::edition_scope::ListingScope;
use eno_core::job_listing::is_hiring_post;
use eno_db::{Db, DbError, DbTime};
use serde_json::Value;
use uuid::Uuid;

use crate::apply_by::{is_iso_day, stored_apply_by, vn_day};
use crate::job_post_expiry::bell_title;

/// Notices of one run; the rest waits for tomorrow.
const MAX_PER_RUN: usize = 100;
/// Jobs read by one run, the newest first.
const SCAN_MAX: i64 = 2000;
/// The hidden row, which no bell shows or deletes.
const RECORD_TYPE: &str = "job_apply_by_noticed";

/// A job as the notice looks at it.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct NoticeRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub verified: bool,
    pub affiliate_url: Option<String>,
    pub listing_type: String,
    /// JSON.
    pub attributes: Option<String>,
    pub category_slug: String,
    pub owner_id: Option<Uuid>,
    pub locale: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApplyByResult {
    pub notified: u32,
    /// The jobs that were waiting for a notice, those told now among them.
    pub due: u32,
}

/// The columns of [`NoticeRow`] and the condition.
macro_rules! jobs {
    ($rest:literal) => {
        concat!(
            r#"SELECT l.id, l.title, l.status, l.verified, l."affiliateUrl", l."listingType", l.attributes,
                      c.slug AS "categorySlug", s."ownerId", p.locale
                 FROM "Listing" l
                 JOIN "Category" c ON c.id = l."categoryId"
                 JOIN "Seller" s ON s.id = l."sellerId"
                 LEFT JOIN "Profile" p ON p.id = s."ownerId" "#,
            $rest
        )
    };
}

fn body(l: Locale2) -> &'static str {
    match l {
        Locale2::En => {
            "“Apply by” day passed: it’s off Google Jobs and eno’s jobs board. Extend the date, or mark it sold in My listings."
        }
        Locale2::Vi => {
            "Quá hạn nộp hồ sơ, tin đã rời Google Jobs và bảng việc làm eno. Hãy gia hạn, hoặc chọn “Đã bán” ở Tin của tôi."
        }
    }
}

fn record_id(listing: &str, day: &str) -> String {
    format!("apply-by-noticed-{listing}-{day}")
}

/// The job's "Apply by" day when it lies before `today`, a day in Vietnam, on a live job somebody posted here. Otherwise none.
#[must_use]
pub fn past_apply_by(row: &NoticeRow, today: &str) -> Option<String> {
    let ours = row.status == "active"
        && row.verified
        && row.affiliate_url.is_none()
        && row.owner_id.is_some()
        && is_hiring_post(Some(&row.category_slug), Some(&row.listing_type));
    if !ours {
        return None;
    }
    match stored_apply_by(row.attributes.as_deref()) {
        Some(Value::String(day)) if is_iso_day(&day) && day.as_str() < today => Some(day),
        _ => None,
    }
}

/// Tells every employer who has not heard of the day yet. One that fails is logged and has its turn again tomorrow. `scope` is what
/// `scopedListingWhere` adds.
///
/// # Errors
/// The database's, while it looks for the jobs: nobody was told.
pub async fn send_apply_by_notices(
    db: &Db,
    scope: &ListingScope,
    now: DbTime,
) -> Result<ApplyByResult, DbError> {
    let today = vn_day(now.millis());
    let sellers = scope.seller.as_ref();
    let rows: Vec<NoticeRow> = sqlx::query_as(jobs!(
        r#"WHERE l.status = 'active' AND l.verified AND l."affiliateUrl" IS NULL AND l."listingType" = 'job'
             AND c.slug = 'jobs' AND s."ownerId" IS NOT NULL AND l.attributes LIKE '%"applyBy"%'
             AND ($1::text[] IS NULL OR l."sellerId" = ANY($1))
             AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2))
             AND ($3::text IS NULL OR l."categoryId" <> $3)
           ORDER BY l."postedAt" DESC, l.id LIMIT $4"#
    ))
    .bind(sellers.and_then(|sellers| sellers.r#in.as_deref()))
    .bind(sellers.and_then(|sellers| sellers.not_in.as_deref()))
    .bind(scope.category_not.as_deref())
    .bind(SCAN_MAX)
    .fetch_all(db)
    .await?;
    if i64::try_from(rows.len()).is_ok_and(|read| read >= SCAN_MAX) {
        tracing::warn!(
            scan_max = SCAN_MAX,
            "[cron] apply-by notices: the read hit SCAN_MAX — the oldest jobs were not looked at"
        );
    }
    let mut waiting: Vec<(String, String)> = rows
        .into_iter()
        .filter_map(|row| past_apply_by(&row, &today).map(|day| (row.id, day)))
        .collect();
    if waiting.is_empty() {
        return Ok(ApplyByResult::default());
    }
    let records: Vec<String> = waiting.iter().map(|(id, day)| record_id(id, day)).collect();
    let told: Vec<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Notification" WHERE id = ANY($1)"#)
            .bind(records)
            .fetch_all(db)
            .await?;
    let told: HashSet<String> = told.into_iter().collect();
    waiting.retain(|(id, day)| !told.contains(&record_id(id, day)));
    let mut result = ApplyByResult {
        notified: 0,
        due: u32::try_from(waiting.len()).unwrap_or(u32::MAX),
    };
    for (id, day) in waiting.into_iter().take(MAX_PER_RUN) {
        if db.is_stopping() {
            break;
        }
        match notice_once(db, &id, &day, &today).await {
            Ok(told) => result.notified += u32::from(told),
            Err(error) => {
                tracing::error!(listing = %id, %error, "[cron] apply-by notice failed for");
            }
        }
    }
    Ok(result)
}

/// The hidden row and the notice, both or none. True only when it told them: false when the job has changed since it was found, or when
/// somebody else was faster.
async fn notice_once(db: &Db, listing: &str, day: &str, today: &str) -> Result<bool, DbError> {
    let (listing, day, today) = (listing.to_owned(), day.to_owned(), today.to_owned());
    db.transaction(move |tx| {
        Box::pin(async move {
            let row: Option<NoticeRow> = sqlx::query_as(jobs!("WHERE l.id = $1"))
                .bind(&listing)
                .fetch_optional(&mut **tx)
                .await?;
            let Some((row, owner)) = row.and_then(|row| row.owner_id.map(|owner| (row, owner)))
            else {
                return Ok(false);
            };
            if past_apply_by(&row, &today).as_ref() != Some(&day) {
                return Ok(false);
            }
            let recorded = sqlx::query(
                r#"INSERT INTO "Notification" (id, "recipientId", type, title, "listingId", read, "createdAt")
                   VALUES ($1, $2, $3, '', $4, true, $5) ON CONFLICT DO NOTHING"#,
            )
            .bind(record_id(&listing, &day))
            .bind(owner)
            .bind(RECORD_TYPE)
            .bind(&listing)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            if recorded.rows_affected() == 0 {
                return Ok(false);
            }
            let l = pick_locale(row.locale.as_deref());
            sqlx::query(
                r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "listingId", url, read, "createdAt")
                   VALUES ($1, $2, 'system', $3, $4, $5, $6, false, $7) ON CONFLICT DO NOTHING"#,
            )
            .bind(format!("apply-by-bell-{listing}-{day}"))
            .bind(owner)
            .bind(bell_title(&row.title, l))
            .bind(body(l))
            .bind(&listing)
            .bind(format!("/listings/{listing}/edit"))
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            Ok(true)
        })
    })
    .await
}

#[cfg(test)]
#[path = "apply_by_notice_tests.rs"]
mod tests;
