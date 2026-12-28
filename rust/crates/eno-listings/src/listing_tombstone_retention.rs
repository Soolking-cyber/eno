//! `src/lib/core/listing-tombstone-retention.ts`; unit `area:cron-listing-tombstone-retention#1`, note
//! `area-cron-listing-tombstone-retention-1.md`.
//!
//! The end of a listing tombstone's retention. After [`LISTING_MEDIA_RETENTION_DAYS`] its photos and video are blanked and queued for
//! deletion; after [`LISTING_TOMBSTONE_RETENTION_DAYS`] (a sold, ordered or agreed one: [`SOLD_TOMBSTONE_RETENTION_DAYS`]) its personal
//! text too. The row stays. Each write has its row in the audit log, in the same transaction.
//!
//! ⛔ The investigation hold: nothing is blanked while a report about the listing, its shop or its owner is open, while the owner is held,
//! suspended or flagged, or while the listing is under review or a takedown order.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_base::listing_image::ObjectKey;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbTime, Tx, TxOptions};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use eno_trust::listing_tombstone::{PERSONAL_SCRUB_SET, media_objects_of};
use eno_trust::storage_tombstones::{TombstoneReason, TombstoneRef, write_tombstones};
use serde::Serialize;
use serde_json::json;
use sqlx::AssertSqlSafe;

pub const LISTING_TOMBSTONE_RETENTION_DAYS: i64 = 366;
/// Photos and video go two weeks before the year ends.
pub const LISTING_MEDIA_RETENTION_DAYS: i64 = 350;
/// A listing that was sold, ordered or agreed on in chat is part of a transaction's record.
pub const SOLD_TOMBSTONE_RETENTION_DAYS: i64 = 3 * 365 + 1;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const PAGE: i64 = 500;
/// Looked at before each batch, so a run can end up to `TX_BATCH - 1` above it.
const MAX_PER_RUN: u32 = 1000;
const TX_BATCH: usize = 100;
const TX_LIMIT: Duration = Duration::from_secs(60);

/// A row that is not blanked yet: every personal column of this test differs from its blanked value.
const NOT_SCRUBBED: &str = r#"NOT (l.title = '[removed]' AND l.description = '' AND l.images = '[]' AND l.video IS NULL AND l."searchText" = '')"#;
const NO_OPEN_REPORT: &str =
    r#"NOT EXISTS (SELECT 1 FROM "Report" r WHERE r."listingId" = l.id AND r.status = 'open')"#;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingRetentionResult {
    /// Tombstones blanked.
    pub scrubbed: u32,
    /// Tombstones whose photos and video alone were blanked.
    pub media_purged: u32,
    /// Due, but under a hold.
    pub held: u32,
    /// Due and not reached this run.
    pub remaining: u32,
    /// Due by `updatedAt`, with no `listing.removed` row in the audit log.
    pub no_audit_row: u32,
}

#[derive(Clone, Debug)]
struct Due {
    id: String,
    removed: DbTime,
    retention_days: i64,
    media_only: bool,
}

#[derive(sqlx::FromRow)]
struct Candidate {
    id: String,
    #[sqlx(rename = "updatedAt")]
    updated_at: DbTime,
    images: String,
    video: Option<String>,
    transacted: bool,
}

#[derive(sqlx::FromRow)]
struct Before {
    id: String,
    images: String,
    video: Option<String>,
    #[sqlx(rename = "updatedAt")]
    updated_at: DbTime,
}

/// What is due for one tombstone: `None` is nothing. All comparisons are strict.
fn due(row: &Candidate, audited: Option<DbTime>, now: DbTime) -> Option<Due> {
    let removed = audited.unwrap_or(row.updated_at);
    let older = |days: i64| removed.millis() < now.millis() - days * DAY_MS;
    let text_days = if row.transacted {
        SOLD_TOMBSTONE_RETENTION_DAYS
    } else {
        LISTING_TOMBSTONE_RETENTION_DAYS
    };
    let lapsed = older(text_days);
    // `images || '[]'`, `!!video`: the empty text is nothing.
    let has_media = !matches!(row.images.as_str(), "" | "[]")
        || row.video.as_deref().is_some_and(|video| !video.is_empty());
    let media_only = !lapsed && older(LISTING_MEDIA_RETENTION_DAYS) && has_media;
    (lapsed || media_only).then(|| Due {
        id: row.id.clone(),
        removed,
        retention_days: if media_only {
            LISTING_MEDIA_RETENTION_DAYS
        } else {
            text_days
        },
        media_only,
    })
}

/// Every due tombstone, in id order, and how many of them have no audit row.
async fn collect(cx: &Cx, now: DbTime) -> Result<(Vec<Due>, u32), DbError> {
    let page_sql = format!(
        r#"SELECT l.id, l."updatedAt", l.images, l.video,
             (l."soldAt" IS NOT NULL OR l."soldToProfileId" IS NOT NULL OR coalesce(l."soldChannel", '') <> ''
              OR l."saleConfirmedAt" IS NOT NULL
              OR EXISTS (SELECT 1 FROM "Order" o WHERE o."listingId" = l.id)
              OR EXISTS (SELECT 1 FROM "Conversation" c WHERE c."listingId" = l.id AND (
                   EXISTS (SELECT 1 FROM "Message" m WHERE m."conversationId" = c.id AND m.kind = 'offer' AND m."offerStatus" = 'accepted')
                   OR EXISTS (SELECT 1 FROM "DealConfirmation" d WHERE d."conversationId" = c.id AND d."confirmedAt" IS NOT NULL)))
             ) AS transacted
           FROM "Listing" l
           WHERE l.status = 'removed' AND {NOT_SCRUBBED} AND ($1::text IS NULL OR l.id > $1)
           ORDER BY l.id ASC LIMIT $2"#
    );
    let mut eligible = Vec::new();
    let mut unaudited = 0;
    let mut cursor: Option<String> = None;
    loop {
        let page: Vec<Candidate> = sqlx::query_as(AssertSqlSafe(page_sql.as_str()))
            .bind(cursor.as_deref())
            .bind(PAGE)
            .fetch_all(&cx.db)
            .await?;
        let Some(last) = page.last() else { break };
        cursor = Some(last.id.clone());
        let ids: Vec<&str> = page.iter().map(|row| row.id.as_str()).collect();
        let audited: Vec<(String, DbTime)> = sqlx::query_as(
            r#"SELECT "subjectId", max("occurredAt") FROM compliance_audit
               WHERE action = 'listing.removed' AND "subjectType" = 'listing' AND "subjectId" = ANY($1)
               GROUP BY "subjectId""#,
        )
        .bind(ids)
        .fetch_all(&cx.db)
        .await?;
        let audited: HashMap<String, DbTime> = audited.into_iter().collect();
        for row in &page {
            let at = audited.get(&row.id).copied();
            if let Some(found) = due(row, at, now) {
                unaudited += u32::from(at.is_none());
                eligible.push(found);
            }
        }
    }
    Ok((eligible, unaudited))
}

/// The listings of a batch that still exist, each with whether it is held.
async fn holds(cx: &Cx, ids: &[&str]) -> Result<HashMap<String, bool>, DbError> {
    let rows: Vec<(String, bool)> = sqlx::query_as(
        r#"SELECT l.id, coalesce(
             EXISTS (SELECT 1 FROM "Report" r WHERE r.status = 'open'
                     AND (r."listingId" = l.id OR r."targetSellerId" = l."sellerId" OR r."targetProfileId" = s."ownerId"))
             OR p."enforcementState" IN ('held', 'suspended')
             OR coalesce(p."complianceFlag", '') <> ''
             OR l."complianceStatus" IN ('under_review', 'taken_down')
             OR coalesce(l."takedownOrderId", '') <> '', false)
           FROM "Listing" l
           JOIN "Seller" s ON s.id = l."sellerId"
           LEFT JOIN "Profile" p ON p.id = s."ownerId"
           WHERE l.id = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(&cx.db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Blanks one batch, queues its files and writes its audit rows. Answers `(scrubbed, media_purged)`.
async fn write_batch(
    cx: &Cx,
    tx: &mut Tx<'_>,
    storage_host: &str,
    go: &[Due],
) -> Result<(u32, u32), Error> {
    let by_id: HashMap<&str, &Due> = go.iter().map(|due| (due.id.as_str(), due)).collect();
    let ids: Vec<&str> = go.iter().map(|due| due.id.as_str()).collect();
    // Asked again here: still a tombstone, still not blanked, no report on the listing since the hold check.
    let sql = format!(
        r#"SELECT l.id, l.images, l.video, l."updatedAt" FROM "Listing" l
           WHERE l.id = ANY($1) AND l.status = 'removed' AND {NOT_SCRUBBED} AND {NO_OPEN_REPORT}
           ORDER BY l.id"#
    );
    let before: Vec<Before> = sqlx::query_as(AssertSqlSafe(sql))
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
    let found: Vec<(&Before, &Due)> = before
        .iter()
        .filter_map(|row| Some((row, *by_id.get(row.id.as_str())?)))
        .collect();

    let mut wrote: HashSet<String> = HashSet::new();
    let whole: Vec<&str> = found
        .iter()
        .filter(|(_, due)| !due.media_only)
        .map(|(row, _)| row.id.as_str())
        .collect();
    if !whole.is_empty() {
        let sql = format!(
            r#"UPDATE "Listing" AS l SET {PERSONAL_SCRUB_SET}, "updatedAt" = $2
               WHERE l.id = ANY($1) AND l.status = 'removed' AND {NO_OPEN_REPORT} RETURNING l.id"#
        );
        let changed: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
            .bind(whole)
            .bind(DbTime::now())
            .fetch_all(&mut **tx)
            .await
            .map_err(DbError::from)?;
        wrote.extend(changed);
    }
    // ⛔ `updatedAt` is kept: for a tombstone without an audit row it is the removal date.
    let sql = format!(
        r#"UPDATE "Listing" AS l SET images = '[]', video = NULL, "updatedAt" = $2
           WHERE l.id = $1 AND l.status = 'removed' AND {NO_OPEN_REPORT} RETURNING l.id"#
    );
    for (row, _) in found.iter().filter(|(_, due)| due.media_only) {
        let changed: Option<String> = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
            .bind(&row.id)
            .bind(row.updated_at)
            .fetch_optional(&mut **tx)
            .await
            .map_err(DbError::from)?;
        wrote.extend(changed);
    }

    // Only what this write blanked has its files queued and gets an audit row.
    let written: Vec<(&Due, Vec<ObjectKey>)> = found
        .into_iter()
        .filter(|(row, _)| wrote.contains(&row.id))
        .map(|(row, due)| {
            // `row.video ? [row.video] : []`: the empty text names no file.
            let video = row.video.as_deref().filter(|video| !video.is_empty());
            let files = media_objects_of(Some(&row.images), video, storage_host);
            (due, files)
        })
        .collect();
    let refs: Vec<TombstoneRef> = written
        .iter()
        .flat_map(|(_, files)| files)
        .map(|object| TombstoneRef {
            bucket: object.bucket.to_owned(),
            path: object.key.clone(),
        })
        .collect();
    if !refs.is_empty() {
        let reason = TombstoneReason::ListingRetentionExpired;
        write_tombstones(cx, tx, &refs, &reason, DbTime::now(), &json!({})).await?;
    }
    let (mut scrubbed, mut media_purged) = (0, 0);
    for (due, files) in written {
        let action = if due.media_only {
            media_purged += 1;
            "listing.media_purged"
        } else {
            scrubbed += 1;
            "listing.purged"
        };
        let detail = json!({
            "reason": "retention_expired",
            "removedAt": due.removed.to_string(),
            "retentionDays": due.retention_days,
            "mediaQueued": files.len(),
        });
        let row = AuditInput {
            actor_type: ActorType::System,
            actor_id: Some("cron:listing-tombstone-retention"),
            actor_ip: None,
            action,
            subject_type: SubjectType::Listing,
            subject_id: &due.id,
            detail: &detail,
            legal_basis: Some(LegalBasisKey::EcommerceLaw),
        };
        append_audit(tx, row).await?;
    }
    Ok((scrubbed, media_purged))
}

/// One run. `storage_host`: `NEXT_PUBLIC_SUPABASE_URL`, which says which files are ours. A batch that fails is rolled back and ends the
/// run with its error; the batches before it stay.
///
/// The caller runs it with [`eno_db::Db::run_to_end`], so that one who hangs up does not stop it between two batches.
pub async fn sweep_listing_tombstone_retention(
    cx: &Cx,
    storage_host: &str,
    now: DbTime,
) -> Result<ListingRetentionResult, Error> {
    let host = storage_host.trim_end_matches('/');
    let (eligible, no_audit_row) = collect(cx, now).await?;
    let mut result = ListingRetentionResult {
        no_audit_row,
        ..ListingRetentionResult::default()
    };
    for batch in eligible.chunks(TX_BATCH) {
        // Between two batches is the safe point where a stopping service ends the run; the next run takes the rest.
        if cx.db.is_stopping() || result.scrubbed + result.media_purged >= MAX_PER_RUN {
            result.remaining += count(batch.len());
            continue;
        }
        let ids: Vec<&str> = batch.iter().map(|due| due.id.as_str()).collect();
        let held = holds(cx, &ids).await?;
        result.held += count(held.values().filter(|held| **held).count());
        let go: Vec<Due> = batch
            .iter()
            .filter(|due| held.get(&due.id) == Some(&false))
            .cloned()
            .collect();
        if go.is_empty() {
            continue;
        }
        let (cx_in, host) = (cx.clone(), host.to_owned());
        let (scrubbed, media_purged) = cx
            .db
            .transaction_with(TxOptions::limit(TX_LIMIT), move |tx| {
                Box::pin(async move { write_batch(&cx_in, tx, &host, &go).await })
            })
            .await?;
        result.scrubbed += scrubbed;
        result.media_purged += media_purged;
    }
    Ok(result)
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "listing_tombstone_retention_tests.rs"]
mod tests;
