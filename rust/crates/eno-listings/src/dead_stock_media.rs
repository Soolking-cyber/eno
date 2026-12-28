//! `src/lib/core/dead-stock-media.ts`; unit `area:cron-dead-stock#1`, note `area-cron-dead-stock-1.md`.
//!
//! Where it differs from TypeScript:
//! - Rows due at one moment are claimed in `id` order (decision 5).
//! - The storage client deletes 100 names a call, not a whole bucket's share in one, and has a time limit (decision 7).
//!   A failure in a later call leaves the earlier files gone and every row queued; the next run asks for them again.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::{Duration, Instant};

use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, Row, postgres::PgRow};
use eno_db::{DbError, DbTime};
use eno_trust::storage_purge::is_still_referenced;
use serde::Serialize;
use serde_json::Map;

const BATCH: i64 = 1000;
/// `TOMBSTONE_GRACE_MS`
const LEASE_MS: i64 = 60 * 60 * 1000;
const BUCKETS: [&str; 2] = ["listings", "listing-videos"];

/// Which of `$1` (`<bucket>/<path>`) a live row still names.
const REFERENCED: &str = r##"with refs as materialized (
    select distinct m[1] as k from (
      select l.images as t from "Listing" l union all select l.video from "Listing" l
      union all select s."avatarUrl" from "Seller" s union all select s."bannerUrl" from "Seller" s
      union all select s."bannerMobileUrl" from "Seller" s
      union all select p."avatarUrl" from "Profile" p) x
    cross join lateral regexp_matches(x.t, '/storage/v1/object/public/([^"\\?#[:space:]]+)', 'g') m)
  select u.k from unnest($1::text[]) as u(k) where u.k in (select k from refs)"##;

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct MediaResult {
    pub removed: u64,
    pub dropped: u64,
    pub failed: u64,
    pub remaining: i64,
    pub queued: i64,
}

struct Claimed {
    id: String,
    bucket: String,
    path: String,
}

impl Claimed {
    fn read(rows: &[PgRow]) -> Result<Vec<Self>, DbError> {
        rows.iter()
            .map(|row| {
                Ok(Self {
                    id: row.try_get("id")?,
                    bucket: row.try_get("bucket")?,
                    path: row.try_get("path")?,
                })
            })
            .collect::<Result<_, sqlx::Error>>()
            .map_err(DbError::from)
    }

    fn key(&self) -> String {
        format!("{}/{}", self.bucket, self.path)
    }
}

/// Deletes the rows that still carry this run's lease: how many went.
async fn delete_leased(cx: &Cx, ids: Vec<String>, lease: DbTime) -> Result<u64, DbError> {
    let done = sqlx::query(
        r#"delete from "StorageTombstone" where id = any($1::text[]) and "notBefore" = $2"#,
    )
    .bind(ids)
    .bind(lease)
    .execute(cx.db.one_write())
    .await?;
    Ok(done.rows_affected())
}

/// One claimed batch: judge it, then remove what nothing holds. `r` keeps what was counted before an error.
async fn settle(
    cx: &Cx,
    host: &str,
    lease: DbTime,
    batch: &[Claimed],
    r: &mut MediaResult,
) -> Result<(), Error> {
    let keys: Vec<String> = batch.iter().map(Claimed::key).collect();
    let rows = sqlx::query(REFERENCED)
        .bind(keys)
        .fetch_all(&cx.db)
        .await
        .map_err(DbError::from)?;
    let mut held = rows
        .iter()
        .map(|row| row.try_get::<String, _>("k"))
        .collect::<Result<HashSet<_>, _>>()
        .map_err(DbError::from)?;
    // An ad's reviewed picture is held by its AdCreative: those few are asked one by one.
    for t in batch.iter().filter(|t| t.path.starts_with("ads/")) {
        let url = format!("{host}/storage/v1/object/public/{}/{}", t.bucket, t.path);
        if is_still_referenced(cx, &url).await? {
            held.insert(t.key());
        }
    }
    let (keep, go): (Vec<&Claimed>, Vec<&Claimed>) =
        batch.iter().partition(|t| held.contains(&t.key()));
    if !keep.is_empty() {
        let ids = keep.iter().map(|t| t.id.clone()).collect();
        r.dropped += delete_leased(cx, ids, lease).await?;
    }
    for bucket in BUCKETS {
        let ids: Vec<String> = go
            .iter()
            .filter(|t| t.bucket == bucket)
            .map(|t| t.id.clone())
            .collect();
        if ids.is_empty() {
            continue;
        }
        // The lease again, right before this bucket's objects go: a row a writer refreshed since the claim is not ours.
        let rows = sqlx::query(
            r#"update "StorageTombstone" t set "notBefore" = $1
          where t.id = any($2::text[]) and t."notBefore" = $1 and t.reason = 'dead_stock' returning t.id, t.bucket, t.path"#,
        )
        .bind(lease)
        .bind(ids)
        .fetch_all(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
        let rows = Claimed::read(&rows)?;
        if rows.is_empty() {
            continue;
        }
        let Some(storage) = &cx.storage else {
            return Err(Error::Other("no storage login".to_owned()));
        };
        let paths: Vec<&str> = rows.iter().map(|t| t.path.as_str()).collect();
        storage
            .bucket(bucket)
            .remove(&paths, &mut Vec::new())
            .await
            .map_err(remove_failed)?;
        let ids = rows.into_iter().map(|t| t.id).collect();
        r.removed += delete_leased(cx, ids, lease).await?;
    }
    Ok(())
}

fn remove_failed(error: eno_fetch::storage::StorageError) -> Error {
    let message = match &error {
        eno_fetch::storage::StorageError::Answered { message, .. } => message.clone(),
        other => other.to_string(),
    };
    Error::Other(format!("storage_remove_failed: {message}"))
}

async fn count(cx: &Cx, before: Option<DbTime>) -> Result<i64, DbError> {
    let row = sqlx::query(
        r#"select count(*) as n from "StorageTombstone" where reason = 'dead_stock' and ($1::timestamp is null or "notBefore" < $1)"#,
    )
    .bind(before)
    .fetch_one(&cx.db)
    .await?;
    Ok(row.try_get("n")?)
}

pub async fn sweep_dead_stock_media(
    cx: &Cx,
    now: DbTime,
    budget: Duration,
) -> Result<MediaResult, Error> {
    let started = Instant::now();
    let lease = DbTime::from_millis(now.millis().saturating_add(LEASE_MS)).unwrap_or(now);
    let host = cx
        .config
        .get("NEXT_PUBLIC_SUPABASE_URL")
        .unwrap_or_default()
        .trim_end_matches('/');
    let mut r = MediaResult::default();
    // No host, no judgement: nothing is claimed.
    while !host.is_empty() && started.elapsed() < budget {
        // Claimed atomically: due rows only, never one another run holds.
        let rows = sqlx::query(
            r#"update "StorageTombstone" t set "notBefore" = $1
      where t.id in (select d.id from "StorageTombstone" d where d.reason = 'dead_stock' and d.bucket = any($2::text[]) and d."notBefore" < $3
        order by d."notBefore", d.id limit $4 for update skip locked)
      returning t.id, t.bucket, t.path"#,
        )
        .bind(lease)
        .bind(BUCKETS.map(str::to_owned).to_vec())
        .bind(now)
        .bind(BATCH)
        .fetch_all(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
        let batch = Claimed::read(&rows)?;
        if batch.is_empty() {
            break;
        }
        if let Err(error) = settle(cx, host, lease, &batch, &mut r).await {
            r.failed += batch.len() as u64;
            let mut context = Map::new();
            context.insert("op".to_owned(), "dead-stock.media".into());
            let error = ErrorInfo {
                name: Some("Error".to_owned()),
                message: error.to_string(),
                stack: None,
            };
            log_error(error, context);
            break;
        }
    }
    r.remaining = count(cx, Some(now)).await?;
    r.queued = count(cx, None).await?;
    Ok(r)
}

#[cfg(test)]
#[path = "dead_stock_media_tests.rs"]
pub(crate) mod tests;
