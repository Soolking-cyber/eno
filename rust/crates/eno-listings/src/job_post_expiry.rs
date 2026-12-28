//! `src/lib/job-post-expiry.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.
//!
//! A job post leaves the listings when its poster has not been here for 30 days: no sign-in and no message. The poster finds a notice
//! that says why and how to post it again.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use eno_base::admin_macros::{Locale2, pick_locale};
use eno_base::feed_text::cut_text;
use eno_bridge::{BridgeError, Purge};
use eno_core::cx::{Cx, Error};
use eno_core::listing_index::reindex_listing;
use eno_db::{Db, DbError, DbTime};
use eno_send::webhooks::{ListingEvent, dispatch_listing_event};
use js_compat::text::trim;
use serde_json::json;
use uuid::Uuid;

/// `JOB_EXPIRED_NOTICE_COPY.untitled`, the words of the "Apply by" notice as well.
pub(crate) fn untitled(l: Locale2) -> &'static str {
    match l {
        Locale2::En => "Your job post",
        Locale2::Vi => "Tin tuyển dụng của bạn",
    }
}

/// The job's own title, as long as one line of the bell.
pub(crate) fn bell_title(title: &str, l: Locale2) -> String {
    let title = cut_text(trim(title), 80.0);
    if title.is_empty() {
        untitled(l).to_owned()
    } else {
        title
    }
}

fn body(l: Locale2) -> &'static str {
    match l {
        Locale2::En => {
            "Taken off the jobs board: 30 days with no sign-in or reply. Choose “Relist” in My listings to post it again."
        }
        Locale2::Vi => {
            "Tin đã gỡ khỏi bảng việc làm: 30 ngày không đăng nhập hay trả lời. Chọn “Đăng lại” ở Tin của tôi để đăng tiếp."
        }
    }
}

/// What a listing that is gone sets off elsewhere. The first can fail; the others log their own failures.
trait Elsewhere: Sync {
    fn refresh(&self, pages: Purge) -> impl Future<Output = Result<(), BridgeError>> + Send;
    fn reindex(&self, id: &str) -> impl Future<Output = ()> + Send;
    fn tell_partners(&self, id: &str) -> impl Future<Output = ()> + Send;
}

impl Elsewhere for Cx {
    async fn refresh(&self, pages: Purge) -> Result<(), BridgeError> {
        self.bridge.refresh_or_fail(pages).await
    }

    async fn reindex(&self, id: &str) {
        reindex_listing(self, id).await;
    }

    async fn tell_partners(&self, id: &str) {
        let status = json!({ "status": "expired" });
        dispatch_listing_event(self, &ListingEvent::StatusChanged, id, None, Some(&status)).await;
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Expired {
    id: String,
    title: String,
    owner_id: Option<Uuid>,
    locale: Option<String>,
}

/// Expires every such post and answers their ids. A failed notice is logged and undoes nothing. `now` only dates the notices; the 30 days
/// are counted by the database's clock.
///
/// # Errors
/// The database's, and then nothing has changed; or the page refresh's after its last try, and then the posts have expired and all the
/// rest is done.
pub async fn expire_away_job_posts(cx: &Cx, now: DbTime) -> Result<Vec<String>, Error> {
    expire(&cx.db, cx, now).await
}

async fn expire(db: &Db, elsewhere: &impl Elsewhere, now: DbTime) -> Result<Vec<String>, Error> {
    let mut rows: Vec<Expired> = sqlx::query_as(
        r#"UPDATE "Listing" l SET "status" = 'expired', "updatedAt" = (now() at time zone 'utc')
           WHERE l."status" = 'active' AND l."listingType" = 'job' AND l."affiliateUrl" IS NULL
             AND l."postedAt" < now() - interval '30 days'
             AND EXISTS (SELECT 1 FROM "Seller" s JOIN "Profile" p ON p."id" = s."ownerId" WHERE s."id" = l."sellerId"
               AND (p."lastSeenAt" IS NULL OR p."lastSeenAt" < now() - interval '30 days')
               AND NOT EXISTS (SELECT 1 FROM "Message" m WHERE m."senderProfileId" = p."id" AND m."createdAt" >= now() - interval '30 days'))
           RETURNING l."id", l."title",
             (SELECT s."ownerId" FROM "Seller" s WHERE s."id" = l."sellerId") AS "ownerId",
             (SELECT p."locale" FROM "Seller" s JOIN "Profile" p ON p."id" = s."ownerId" WHERE s."id" = l."sellerId") AS "locale""#,
    )
    .fetch_all(db.one_write())
    .await
    .map_err(DbError::from)?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    // Postgres answers them in any order.
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    if let Err(error) = leave_notices(db, &rows, now).await {
        tracing::error!(%error, "[job-post-expiry] bells");
    }
    let mut pages = Purge::default();
    for row in &rows {
        pages.listing(&row.id);
    }
    pages.path("/");
    pages.category("jobs");
    let refreshed = elsewhere.refresh(pages).await;
    // Also when the pages stay old, and when the service is stopping: no later run finds these posts again.
    for row in &rows {
        elsewhere.reindex(&row.id).await;
        elsewhere.tell_partners(&row.id).await;
    }
    refreshed?;
    Ok(rows.into_iter().map(|row| row.id).collect())
}

/// One notice for each post and day (in UTC, where the "Apply by" notice counts in Vietnam's days).
async fn leave_notices(db: &Db, rows: &[Expired], now: DbTime) -> Result<(), DbError> {
    let mut day = now.to_string();
    day.truncate(10);
    let (mut ids, mut owners, mut titles) = (Vec::new(), Vec::new(), Vec::new());
    let (mut bodies, mut listings) = (Vec::new(), Vec::new());
    for row in rows {
        let Some(owner) = row.owner_id else {
            continue;
        };
        let l = pick_locale(row.locale.as_deref());
        ids.push(format!("job-expired-{}-{day}", row.id));
        owners.push(owner);
        titles.push(bell_title(&row.title, l));
        bodies.push(body(l));
        listings.push(row.id.as_str());
    }
    if ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "listingId", url, read, "createdAt")
           SELECT b.id, b.owner, 'system', b.title, b.body, b.listing, '/dashboard/listings', false, $6
             FROM unnest($1::text[], $2::uuid[], $3::text[], $4::text[], $5::text[]) AS b(id, owner, title, body, listing)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(ids)
    .bind(owners)
    .bind(titles)
    .bind(bodies)
    .bind(listings)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "job_post_expiry_tests.rs"]
pub(crate) mod tests;
