//! `src/lib/deal-request-reminders.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! The seller hears at most twice of a buyer's "I bought this": at once, and once more when two days passed without an answer. The rows
//! in the bell carry no text of their own (the bell words them itself); the push speaks the seller's language.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use eno_core::cx::{Cx, Error};
use eno_db::{BoxFuture, Db, DbError, DbErrorKind, DbTime, cuid, sqlx};
use eno_trust::push::PushPayload;
use eno_trust::user_blocks::is_blocked_between;
use serde::Serialize;
use uuid::Uuid;

const HOUR_MS: i64 = 3_600_000;
/// `DEAL_REQUEST_REMINDER`
const REMIND_AFTER_HOURS: i64 = 48;
const GIVE_UP_DAYS: i64 = 14;
const MAX_PER_RUN: i64 = 500;

const REQUEST: &str = "deal_request";
const REMINDER: &str = "deal_request_reminder";

/// `sendPushToProfile` without delivery options: every device of the profile. Answers how many browsers took it, as TypeScript counts.
pub trait Push: Send + Sync {
    fn send_to_profile(
        &self,
        profile: Uuid,
        payload: PushPayload,
    ) -> BoxFuture<'_, Result<u32, Error>>;
}

#[derive(Clone, Copy, Debug)]
pub struct DealRequestNotice<'a> {
    pub seller_profile_id: Uuid,
    pub conversation_id: &'a str,
    pub listing_id: &'a str,
    pub kind: &'a str,
}

/// The title and the text of the push, and the title of the row.
fn words(vi: bool, reminder: bool, purchase: bool) -> (&'static str, &'static str) {
    let title = match (reminder, vi) {
        (true, true) => "Người mua vẫn đang chờ bạn xác nhận",
        (true, false) => "A buyer is still waiting for you to confirm",
        (false, true) => "Người mua nhờ bạn xác nhận",
        (false, false) => "A buyer asked you to confirm",
    };
    let body = match (purchase, vi) {
        (true, true) => {
            "Họ cho biết đã mua — xác nhận trong cuộc trò chuyện để họ có thể đánh giá bạn."
        }
        (true, false) => "They say they bought it — confirm in the chat so they can review you.",
        (false, true) => "Xác nhận trong cuộc trò chuyện để họ có thể đánh giá bạn.",
        (false, false) => "Confirm in the chat so they can review you.",
    };
    (title, body)
}

/// `notifyDealRequest`: a row in the bell and a push. Answers what [`Push`] answers. Runs after an answer, so in a tracked task.
///
/// # Errors
/// When a query or the push fails. The row stays when only the push failed.
pub async fn notify_deal_request(
    db: &Db,
    push: &dyn Push,
    r: DealRequestNotice<'_>,
    reminder: bool,
) -> Result<u32, Error> {
    let locale =
        sqlx::query_scalar::<_, Option<String>>(r#"SELECT locale FROM "Profile" WHERE id = $1"#)
            .bind(r.seller_profile_id)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    // The title is for a reader that does not know the type.
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, "conversationId", "listingId", read, "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(r.seller_profile_id)
    .bind(if reminder { REMINDER } else { REQUEST })
    .bind(words(false, reminder, false).0)
    .bind(r.conversation_id)
    .bind(r.listing_id)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    // `pickLocale`: every other language and none is English.
    let vi = locale.flatten().as_deref() == Some("vi");
    let (title, body) = words(vi, reminder, r.kind == "purchase");
    let payload = PushPayload {
        title: title.to_owned(),
        body: Some(body.to_owned()),
        url: Some(format!("/messages/{}", r.conversation_id)),
        tag: Some(format!("eno-deal-request-{}", r.conversation_id)),
        badge: None,
        silent: None,
        ring: None,
    };
    push.send_to_profile(r.seller_profile_id, payload).await
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReminderCount {
    pub reminded: u32,
    pub pushed: u32,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Waiting {
    conversation_id: String,
    listing_id: String,
    seller_profile_id: Uuid,
    buyer_profile_id: Uuid,
    kind: String,
    updated_at: DbTime,
}

/// `sendDealRequestReminders`: one reminder for each request that waits two days, none after two weeks, none twice, and none into a
/// closed chat. Never an error: what fails is logged. Two runs at the same time can remind twice.
pub async fn send_deal_request_reminders(cx: &Cx, push: &dyn Push, now: DbTime) -> ReminderCount {
    remind(&cx.db, push, now, |a, b| {
        is_blocked_between(cx, Some(a), Some(b))
    })
    .await
}

/// `blocked` says whether one of two profiles blocked the other.
async fn remind<F, Fut>(db: &Db, push: &dyn Push, now: DbTime, blocked: F) -> ReminderCount
where
    F: Fn(Uuid, Uuid) -> Fut,
    Fut: Future<Output = Result<bool, DbError>>,
{
    let mut count = ReminderCount::default();
    let requests = match waiting(db, now).await {
        Ok(requests) => requests,
        Err(error) => {
            // Without the table there is nothing to remind of.
            if error.kind() != DbErrorKind::SchemaMismatch {
                tracing::error!(%error, "[cron] deal-request reminders read failed");
            }
            return count;
        }
    };
    for r in requests {
        match remind_one(db, push, &r, &blocked).await {
            Ok(Some(pushed)) => {
                count.reminded += 1;
                count.pushed += pushed;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, "[cron] deal-request reminder failed for {}", r.conversation_id);
            }
        }
    }
    count
}

/// The requests nobody answered. The newest first: one that was reminded before stays in the window, and 500 of those must not keep out
/// the new ones.
async fn waiting(db: &Db, now: DbTime) -> Result<Vec<Waiting>, DbError> {
    let ago = |hours: i64| DbTime::from_millis(now.millis() - hours * HOUR_MS);
    Ok(sqlx::query_as(
        r#"SELECT "conversationId", "listingId", "sellerProfileId", "buyerProfileId", kind, "updatedAt"
             FROM "DealConfirmation"
            WHERE "confirmedAt" IS NULL AND "revokedAt" IS NULL AND "declinedAt" IS NULL AND "reviewId" IS NULL
              AND "updatedAt" <= $1 AND "updatedAt" >= $2
            ORDER BY "updatedAt" DESC, id
            LIMIT $3"#,
    )
    .bind(ago(REMIND_AFTER_HOURS))
    .bind(ago(GIVE_UP_DAYS * 24))
    .bind(MAX_PER_RUN)
    .fetch_all(db)
    .await?)
}

/// What the push answered, `None` for a request that gets no reminder.
async fn remind_one<F, Fut>(
    db: &Db,
    push: &dyn Push,
    r: &Waiting,
    blocked: &F,
) -> Result<Option<u32>, Error>
where
    F: Fn(Uuid, Uuid) -> Fut,
    Fut: Future<Output = Result<bool, DbError>>,
{
    let already: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Notification"
            WHERE "recipientId" = $1 AND type = $2 AND "conversationId" = $3 AND "createdAt" >= $4)"#,
    )
    .bind(r.seller_profile_id)
    .bind(REMINDER)
    .bind(&r.conversation_id)
    .bind(r.updated_at)
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    if already {
        return Ok(None);
    }
    let listing = async {
        sqlx::query_as::<_, (String, bool, Option<String>)>(
            r#"SELECT "complianceStatus", verified, "verificationNotes" FROM "Listing" WHERE id = $1"#,
        )
        .bind(&r.listing_id)
        .fetch_optional(db)
        .await
        .map_err(DbError::from)
    };
    let (listing, blocked) =
        tokio::try_join!(listing, blocked(r.seller_profile_id, r.buyer_profile_id))?;
    let open = listing.is_some_and(|(compliance, verified, notes)| {
        compliance != "taken_down" && verified && notes.as_deref() != Some("licence:held")
    });
    if !open || blocked {
        return Ok(None);
    }
    let notice = DealRequestNotice {
        seller_profile_id: r.seller_profile_id,
        conversation_id: &r.conversation_id,
        listing_id: &r.listing_id,
        kind: &r.kind,
    };
    notify_deal_request(db, push, notice, true).await.map(Some)
}

#[cfg(test)]
#[path = "deal_request_reminders_tests.rs"]
mod tests;
