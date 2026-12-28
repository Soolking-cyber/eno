//! `src/lib/response-rate.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.
//!
//! How often and how fast a storefront answers its buyers, measured every night: the first text or offer of anybody but the buyer, on
//! chats that are a day old. Fewer than five chats in 90 days say nothing, and nothing is written.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError};

/// Two statements, each saved on its own. Answers how many storefronts the first one wrote.
///
/// # Errors
/// The database's. After a failure of the second the rates are saved and only the old ones are not forgotten.
pub async fn recompute_response_rates(db: &Db) -> Result<u64, DbError> {
    let written = sqlx::query(
        r#"WITH conv AS (
             SELECT c."sellerId",
                    c."createdAt" AS opened_at,
                    (SELECT MIN(m."createdAt") FROM "Message" m
                      WHERE m."conversationId" = c.id
                        AND m."senderProfileId" <> c."buyerProfileId"
                        AND m.kind IN ('text', 'offer')) AS reply_at
             FROM "Conversation" c
             WHERE c."createdAt" >= now() - interval '90 days'
               AND c."createdAt" < now() - interval '24 hours'
           ),
           agg AS (
             SELECT "sellerId",
                    count(*) AS n,
                    count(*) FILTER (
                      WHERE reply_at IS NOT NULL
                        AND reply_at - opened_at <= interval '24 hours') AS replied,
                    percentile_cont(0.5) WITHIN GROUP (ORDER BY (reply_at - opened_at))
                      FILTER (WHERE reply_at IS NOT NULL) AS median_gap
             FROM conv GROUP BY "sellerId"
           )
           UPDATE "Seller" s
           SET "responseRate" = round(100.0 * a.replied / a.n)::int,
               "responseTime" = CASE
                 WHEN a.median_gap <= interval '1 hour' THEN 'within an hour'
                 WHEN a.median_gap <= interval '24 hours' THEN 'within a day'
                 ELSE 'within a few days' END,
               "responseMetricAt" = now()
           FROM agg a
           WHERE s.id = a."sellerId" AND a.n >= 5"#,
    )
    .execute(db.one_write())
    .await?
    .rows_affected();
    // Who has too few chats now is not written above, so the old measurement would stay for good.
    sqlx::query(
        r#"UPDATE "Seller" SET "responseMetricAt" = NULL
           WHERE "responseMetricAt" < now() - interval '8 days'"#,
    )
    .execute(db.one_write())
    .await?;
    Ok(written)
}
