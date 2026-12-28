//! `src/lib/fb-import/jobs.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.
//!
//! No transaction, as in TypeScript. Every write of a row sets `updatedAt`: the sweep reads it.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use eno_base::log::{ErrorInfo, log_error};
use eno_db::{Db, DbError, DbErrorKind, DbTime, cuid, sqlx};
use js_compat::text::utf16_truncate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::fb_import_area::area_from_facebook;
use crate::fb_import_known::listings_from_facebook;
use crate::fb_import_shared::{
    ACTIVE_JOB_STATUSES, FB_IMPORT_LEASE_MINUTES, FB_IMPORT_MAX_ATTEMPTS, FB_IMPORT_MAX_ITEMS,
    FB_IMPORT_QUEUE_HOURS, FB_IMPORT_RETENTION_DAYS, ReportedItem, price_after_facebook_change,
    vnd_from_facebook,
};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobEnd {
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "unavailable")]
    Unavailable,
    #[serde(rename = "error")]
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimedJob {
    pub job_id: String,
    pub lease_id: String,
    pub name: String,
    pub picture_shas: Vec<String>,
    pub max_items: usize,
    pub known: Vec<String>,
}

/// `{ ok: false, reason: 'active' }`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Active;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Swept {
    pub timed_out: u64,
    pub deleted: u64,
    pub unstuck: u64,
}

/// `now` moved by `millis`; at the ends of time it stays.
fn moved(now: DbTime, millis: i64) -> DbTime {
    DbTime::from_millis(now.millis().saturating_add(millis)).unwrap_or(now)
}

pub async fn create_import_job(
    db: &Db,
    profile_id: Uuid,
    fb_name: &str,
    picture_shas: &[String],
) -> Result<Result<String, Active>, DbError> {
    let since = moved(DbTime::now(), -DAY);
    let recent: Vec<String> = sqlx::query_scalar(
        r#"SELECT status FROM "FacebookImportJob" WHERE "profileId" = $1 AND "createdAt" >= $2"#,
    )
    .bind(profile_id)
    .bind(since)
    .fetch_all(db)
    .await?;
    if recent
        .iter()
        .any(|s| ACTIVE_JOB_STATUSES.contains(&s.as_str()))
    {
        return Ok(Err(Active));
    }
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "FacebookImportJob" (id, "profileId", "fbName", "pictureShas", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $5)"#,
    )
    .bind(&id)
    .bind(profile_id)
    .bind(utf16_truncate(fb_name, 200))
    .bind(picture_shas)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(Ok(id))
}

/// The oldest job, for one worker. A lease that ran out re-queues its job; after three attempts it fails, or goes on to
/// sorting with what was read.
pub async fn claim_import_job(db: &Db, now: DbTime) -> Result<Option<ClaimedJob>, DbError> {
    for sql in [
        r#"UPDATE "FacebookImportJob" j SET status = 'sorting', "leaseId" = NULL, "leaseUntil" = NULL, "updatedAt" = $3
           WHERE status = 'reading' AND "leaseUntil" < $1 AND attempts >= $2
             AND EXISTS (SELECT 1 FROM "FacebookImportItem" i WHERE i."jobId" = j.id)"#,
        r#"UPDATE "FacebookImportJob" SET status = 'failed', "leaseId" = NULL, "leaseUntil" = NULL, "updatedAt" = $3
           WHERE status = 'reading' AND "leaseUntil" < $1 AND attempts >= $2"#,
        r#"UPDATE "FacebookImportJob" SET status = 'queued', "leaseId" = NULL, "leaseUntil" = NULL, "updatedAt" = $3
           WHERE status = 'reading' AND "leaseUntil" < $1 AND $2::int IS NOT NULL"#,
    ] {
        sqlx::query(sql)
            .bind(now)
            .bind(FB_IMPORT_MAX_ATTEMPTS)
            .bind(DbTime::now())
            .execute(db.one_write())
            .await?;
    }
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random)
        .map_err(|_| sqlx::Error::Io(std::io::Error::other("no random numbers")))?;
    let lease_id = uuid::Builder::from_random_bytes(random)
        .into_uuid()
        .to_string();
    let row: Option<(String, Uuid, String, Vec<String>)> = sqlx::query_as(
        r#"UPDATE "FacebookImportJob" SET status = 'reading', "leaseId" = $1, "leaseUntil" = $2, attempts = attempts + 1, "updatedAt" = $3
           WHERE id = (SELECT id FROM "FacebookImportJob" WHERE status = 'queued' ORDER BY "createdAt" ASC, id ASC FOR UPDATE SKIP LOCKED LIMIT 1)
           RETURNING id, "profileId", "fbName", "pictureShas""#,
    )
    .bind(&lease_id)
    .bind(moved(now, FB_IMPORT_LEASE_MINUTES * MINUTE))
    .bind(now)
    .fetch_optional(db.one_write())
    .await?;
    let Some((job_id, profile_id, name, picture_shas)) = row else {
        return Ok(None);
    };
    // Only a saving: the job is leased already, and the report drops them whatever the worker read.
    let known = listings_from_facebook(db, profile_id)
        .await
        .unwrap_or_else(|error| {
            let mut context = Map::new();
            context.insert("op".to_owned(), Value::from("fb-import.known"));
            let error = ErrorInfo {
                name: Some("Error".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            log_error(error, context);
            Vec::new()
        });
    Ok(Some(ClaimedJob {
        job_id,
        lease_id,
        name,
        picture_shas,
        max_items: FB_IMPORT_MAX_ITEMS,
        known: known.into_iter().map(|k| k.fb_item_id).collect(),
    }))
}

/// Only the worker holding the current lease, on a job still being read. Extends the lease.
async fn fence(db: &Db, job_id: &str, lease_id: &str, now: DbTime) -> Result<bool, DbError> {
    let done = sqlx::query(
        r#"UPDATE "FacebookImportJob" SET "leaseUntil" = $4, "updatedAt" = $5
           WHERE id = $1 AND "leaseId" = $2 AND status = 'reading' AND "leaseUntil" >= $3"#,
    )
    .bind(job_id)
    .bind(lease_id)
    .bind(now)
    .bind(moved(now, FB_IMPORT_LEASE_MINUTES * MINUTE))
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(done.rows_affected() == 1)
}

/// `id, fbItemId, raw, price, reason`.
type DraftRow = (String, String, String, Option<f64>, Option<String>);

#[derive(Clone)]
struct WaitingDraft {
    id: String,
    raw: String,
    price: Option<f64>,
    reason: Option<String>,
}

/// Replay-safe: the same item twice is one row. Refuses past the cap across every batch. Only what is new becomes a
/// draft: a listing on eno.vn is left out, a waiting draft is moved into this import.
pub async fn add_reported_items(
    db: &Db,
    job_id: &str,
    lease_id: &str,
    items: &[ReportedItem],
    now: DbTime,
) -> Result<bool, DbError> {
    if !fence(db, job_id, lease_id, now).await? {
        return Ok(false);
    }
    let profile_id: Option<Uuid> =
        sqlx::query_scalar(r#"SELECT "profileId" FROM "FacebookImportJob" WHERE id = $1"#)
            .bind(job_id)
            .fetch_optional(db)
            .await?;
    let Some(profile_id) = profile_id else {
        return Ok(false);
    };
    let held: Vec<String> =
        sqlx::query_scalar(r#"SELECT "fbItemId" FROM "FacebookImportItem" WHERE "jobId" = $1"#)
            .bind(job_id)
            .fetch_all(db)
            .await?;
    let room = FB_IMPORT_MAX_ITEMS.saturating_sub(held.len());
    let mut left: HashSet<String> = held.into_iter().collect();
    let listed = listings_from_facebook(db, profile_id).await?;
    left.extend(listed.into_iter().map(|k| k.fb_item_id));
    let wanted: Vec<&ReportedItem> = items
        .iter()
        .filter(|i| !left.contains(&i.fb_item_id))
        .take(room)
        .collect();
    if wanted.is_empty() {
        return Ok(true);
    }
    let ids: Vec<&str> = wanted.iter().map(|i| i.fb_item_id.as_str()).collect();
    // Being published counts: a copy made now would hide the edited draft if that publish fails.
    let drafts: Vec<DraftRow> = sqlx::query_as(
        r#"SELECT i.id, i."fbItemId", i.raw::text, i.price, i.reason
           FROM "FacebookImportItem" i JOIN "FacebookImportJob" j ON j.id = i."jobId"
           WHERE i.status IN ('draft', 'publishing') AND i."jobId" <> $1 AND j."profileId" = $2 AND i."fbItemId" = ANY($3)
           ORDER BY i."createdAt" DESC, i.id DESC"#,
    )
    .bind(job_id)
    .bind(profile_id)
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let mut waiting = HashMap::new();
    for (id, fb_item_id, raw, price, reason) in drafts {
        waiting.entry(fb_item_id).or_insert(WaitingDraft {
            id,
            raw,
            price,
            reason,
        });
    }
    let mut fresh = Vec::new();
    for item in wanted {
        match waiting.get(&item.fb_item_id) {
            Some(draft) => keep_draft(db, job_id, draft, item).await?,
            None => fresh.push(item),
        }
    }
    if !fresh.is_empty() {
        insert_fresh(db, job_id, &fresh).await?;
    }
    Ok(true)
}

/// A `ReportedItem` of strings cannot fail to be written.
fn written(item: &ReportedItem) -> Result<String, DbError> {
    serde_json::to_string(item).map_err(|error| DbError::from(sqlx::Error::Encode(error.into())))
}

async fn insert_fresh(db: &Db, job_id: &str, fresh: &[&ReportedItem]) -> Result<(), DbError> {
    let (mut ids, mut items, mut raws) = (Vec::new(), Vec::new(), Vec::new());
    let (mut prices, mut districts, mut cities) = (Vec::new(), Vec::new(), Vec::new());
    for item in fresh {
        ids.push(cuid());
        items.push(item.fb_item_id.as_str());
        raws.push(written(item)?);
        prices.push(
            vnd_from_facebook(item.price_amount.as_deref(), item.currency.as_deref())
                .map(|p| p as f64),
        );
        let area = area_from_facebook(item.location.as_deref());
        districts.push(area.district);
        cities.push(area.city);
    }
    sqlx::query(
        r#"INSERT INTO "FacebookImportItem" (id, "jobId", "fbItemId", raw, price, district, city, "createdAt", "updatedAt")
           SELECT t.id, $1, t.fb, t.raw::jsonb, t.price, t.district, t.city, $8, $8
           FROM unnest($2::text[], $3::text[], $4::text[], $5::float8[], $6::text[], $7::text[])
             AS t(id, fb, raw, price, district, city)
           ON CONFLICT DO NOTHING"#,
    )
    .bind(job_id)
    .bind(ids)
    .bind(items)
    .bind(raws)
    .bind(prices)
    .bind(districts)
    .bind(cities)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// Still a draft, in every WHERE. Only what Facebook owns is written; the words stay the seller's.
async fn keep_draft(
    db: &Db,
    job_id: &str,
    draft: &WaitingDraft,
    item: &ReportedItem,
) -> Result<(), DbError> {
    let raw = written(item)?;
    let was: Value = serde_json::from_str(&draft.raw).unwrap_or_default();
    let was = |key: &str| was.get(key).and_then(Value::as_str);
    let price = price_after_facebook_change(
        draft.price,
        (was("priceAmount"), was("currency")),
        (item.price_amount.as_deref(), item.currency.as_deref()),
    );
    let expired = draft.reason.as_deref() == Some("photos_expired");
    let kept = async {
        // The price with the row it came from, in one write, and only over the price that was read.
        if price != draft.price {
            let done = sqlx::query(
                r#"UPDATE "FacebookImportItem" SET "jobId" = $2, raw = $3::jsonb, reason = CASE WHEN $4 THEN NULL ELSE reason END,
                     "updatedAt" = $5, price = $6
                   WHERE id = $1 AND status = 'draft' AND price IS NOT DISTINCT FROM $7"#,
            )
            .bind(&draft.id)
            .bind(job_id)
            .bind(&raw)
            .bind(expired)
            .bind(DbTime::now())
            .bind(price)
            .bind(draft.price)
            .execute(db.one_write())
            .await?;
            if done.rows_affected() > 0 {
                return Ok(());
            }
        }
        sqlx::query(
            r#"UPDATE "FacebookImportItem" SET "jobId" = $2, raw = $3::jsonb, reason = CASE WHEN $4 THEN NULL ELSE reason END,
                 "updatedAt" = $5
               WHERE id = $1 AND status = 'draft'"#,
        )
        .bind(&draft.id)
        .bind(job_id)
        .bind(&raw)
        .bind(expired)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
        Ok::<(), sqlx::Error>(())
    };
    match kept.await.map_err(DbError::from) {
        // This import already holds that listing: nothing to keep, and no reason to fail the others.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => Ok(()),
        other => other,
    }
}

pub async fn end_import_job(
    db: &Db,
    job_id: &str,
    lease_id: &str,
    end: JobEnd,
    now: DbTime,
) -> Result<bool, DbError> {
    if !fence(db, job_id, lease_id, now).await? {
        return Ok(false);
    }
    // Stopped part way: what was already read is the seller's.
    let mut partial = false;
    if matches!(end, JobEnd::Error | JobEnd::Unavailable) {
        let read: i64 =
            sqlx::query_scalar(r#"SELECT count(*) FROM "FacebookImportItem" WHERE "jobId" = $1"#)
                .bind(job_id)
                .fetch_one(db)
                .await?;
        partial = read > 0;
    }
    let status = match end {
        _ if partial => "sorting",
        JobEnd::Finished => "sorting",
        JobEnd::NotFound => "not_found",
        JobEnd::Unavailable => "unavailable",
        JobEnd::Error => "failed",
    };
    // By id only. A row that is gone is an error, as Prisma's `update`.
    let _: String = sqlx::query_scalar(
        r#"UPDATE "FacebookImportJob" SET status = $2, "leaseId" = NULL, "leaseUntil" = NULL, "updatedAt" = $3
           WHERE id = $1 RETURNING id"#,
    )
    .bind(job_id)
    .bind(status)
    .bind(DbTime::now())
    .fetch_one(db.one_write())
    .await?;
    Ok(true)
}

/// The cron's housekeeping: a queue nobody read says so; old imports leave.
pub async fn sweep_import_jobs(db: &Db, now: DbTime) -> Result<Swept, DbError> {
    let gone = moved(now, -FB_IMPORT_QUEUE_HOURS * HOUR);
    let change = async |sql: &'static str, before: DbTime| {
        sqlx::query(sql)
            .bind(before)
            .bind(DbTime::now())
            .execute(db.one_write())
            .await
            .map(|done| done.rows_affected())
    };
    // One with listings, queued again after a lost lease, is read on or sorted below.
    let timed_out = change(
        r#"UPDATE "FacebookImportJob" j SET status = 'unavailable', "updatedAt" = $2
           WHERE status = 'queued' AND "createdAt" < $1
             AND NOT EXISTS (SELECT 1 FROM "FacebookImportItem" i WHERE i."jobId" = j.id)"#,
        gone,
    )
    .await?;
    change(
        r#"UPDATE "FacebookImportJob" j SET status = 'sorting', "leaseId" = NULL, "leaseUntil" = NULL, "updatedAt" = $2
           WHERE status IN ('reading', 'queued') AND "updatedAt" < $1
             AND EXISTS (SELECT 1 FROM "FacebookImportItem" i WHERE i."jobId" = j.id)"#,
        gone,
    )
    .await?;
    let lost = change(
        r#"UPDATE "FacebookImportJob" SET status = 'unavailable', "leaseId" = NULL, "leaseUntil" = NULL, "updatedAt" = $2
           WHERE status = 'reading' AND "leaseUntil" < $1"#,
        gone,
    )
    .await?;
    let deleted = sqlx::query(r#"DELETE FROM "FacebookImportJob" WHERE "createdAt" < $1"#)
        .bind(moved(now, -FB_IMPORT_RETENTION_DAYS * DAY))
        .execute(db.one_write())
        .await?
        .rows_affected();
    // A publish killed half way: back to draft.
    let unstuck = change(
        r#"UPDATE "FacebookImportItem" SET status = 'draft', "publishingSince" = NULL, "updatedAt" = $2
           WHERE status = 'publishing' AND "publishingSince" < $1"#,
        moved(now, -10 * MINUTE),
    )
    .await?;
    Ok(Swept {
        timed_out: timed_out + lost,
        deleted,
        unstuck,
    })
}
