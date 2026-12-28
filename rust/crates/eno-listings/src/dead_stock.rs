//! `src/lib/core/dead-stock.ts`; unit `area:cron-dead-stock#1`, note `area-cron-dead-stock-1.md`.
//!
//! Where it differs from TypeScript:
//! - Rows of one `updatedAt` are picked in `id` order (decision 5).
//! - `?seed=1` is not ported: `DEAD_STOCK_SEED_UNTIL` (2026-12-10) has passed (DECISIONS-2 57). Nor is `maxRows`, which no
//!   caller sets (decision 2).
//! - The archive is a brotli stream of stored (uncompressed) blocks: the workspace has no brotli encoder yet. It decodes with
//!   `brotliDecompressSync` as before, and is larger.
//! - The archive's id is Postgres' `gen_random_uuid()`, a version 4 UUID like `randomUUID()`.
//! - The batch's transaction waits up to its own 120 s for a lock (decision 17).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::{Duration, Instant};

use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, AssertSqlSafe, Row};
use eno_db::{DbError, DbTime, Tx, TxOptions};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use eno_trust::listing_tombstone::media_objects_of;
use eno_trust::storage_tombstones::{TombstoneReason, TombstoneRef, write_tombstones};
use futures_util::FutureExt;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::secondhand_showcase::CAP_POOL_TABLE;

/// `DEAD_STOCK`.
pub const FAST_DAYS: i64 = 7;
pub const HIDDEN_DAYS: i64 = 14;
const ACTIVE_IMPORTER_DAYS: i64 = 30;
const GAP_MS: i64 = DAY_MS;
pub const ARCHIVE_DAYS: i64 = 366;
const BATCH: u64 = 500;
const MAX_PER_RUN: u64 = 20_000;
const ROW_BUDGET: Duration = Duration::from_millis(120_000);
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const TX_LIMIT: Duration = Duration::from_millis(120_000);

/// SDC_store, VinWonders, eno Trading.
const PROTECTED_SELLERS: [&str; 3] = [
    "cmtckzkuc01wm01s7ub6f0xsi",
    "cmt6v9x4o00004fq4v6qokman",
    "98d8c622-777a-4852-856b-9200a1474ae6",
];
/// Claimed storefronts whose expired and stale rows are a feed's alone: GoPlus.
const OWNED_FEEDS: [&str; 1] = ["1f82663d-0bf3-4da0-9adf-91b1ae6a82a8"];
/// Hidden rows the owner named for deletion although their storefront is claimed: that backlog only.
const CLEARED_SELLERS: [&str; 1] = ["cmt78nvif0000gpq48kvzmxjw"];
/// 2026-12-02T00:00:00Z
const CLEARED_BEFORE_MS: i64 = 1_796_169_600_000;
/// The eSIM shelf, as `LIKE` patterns.
const PROTECTED_PREFIXES: [&str; 2] = ["esim:%", "plan:%"];

#[derive(Clone, Copy, Debug)]
pub struct DeadStockOptions {
    pub dry_run: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeadStockResult {
    pub archive_expired: u64,
    pub deleted: u64,
    pub media_queued: u64,
    pub seen: u64,
    pub revived: u64,
    pub remaining: i64,
    pub dry_run: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub if_seeded: Option<i64>,
}

/// The three rules. `$1`..`$6` are bound by [`Params::base`], `$7` and `$8` by [`Params::aged`]; a statement's own values
/// start after the last one it uses.
struct Rules {
    /// Dead now, and nothing keeps it. Over `"Listing" l`.
    base: String,
    /// [`Rules::base`] and unchanged long enough.
    aged: String,
    /// [`Rules::aged`] and seen dead long enough.
    seen: String,
}

impl Rules {
    /// Every keep-list is a `not in`, a hashed subplan: as anti-joins they took minutes on production.
    fn new() -> Self {
        let cleared =
            r#"(l.status = 'hidden' and l."sellerId" = any($2::text[]) and l."updatedAt" < $3)"#;
        let base = format!(
            r#"l."externalId" is not null
    and l.status in ('expired', 'stale', 'hidden')
    and l.verified
    and l."soldToProfileId" is null and l."soldChannel" is null and l."saleConfirmedAt" is null
    and ({cleared} or l.status <> 'hidden' or l."sellerId" <> all(array(select distinct x."sellerId" from "Listing" x where x."externalId" is not null and (x."createdAt" > $1 or (x.status = 'active' and x."updatedAt" > $1)))))
    and ({cleared} or l."sellerId" = any($4::text[]) and l.status <> 'hidden' or exists (select 1 from "Seller" s where s.id = l."sellerId" and s."ownerId" is null))
    and l.id not in (select h.id from "{CAP_POOL_TABLE}" h where h.id is not null)
    and l."sellerId" <> all($5::text[])
    and not (l."externalId" like any($6::text[]))
    and l."takedownOrderId" is null
    and coalesce(l."complianceStatus", 'clear') = 'clear'
    and l."verificationNotes" is distinct from 'licence:held'
    and l.id not in (select c."listingId" from "Conversation" c where c."listingId" is not null)
    and l.id not in (select o."listingId" from "Order" o where o."listingId" is not null)
    and l.id not in (select r."listingId" from "Report" r where r."listingId" is not null)
    and l."sellerId" not in (select r."targetSellerId" from "Report" r where r.status = 'open' and r."targetSellerId" is not null)
    and l."sellerId" not in (select s.id from "Seller" s join "Report" r on r."targetProfileId" = s."ownerId" where r.status = 'open')
    and ({cleared} or l.id not in (select p."listingId" from "PartnerPurchaseLink" p where p."listingId" is not null))
    and l.id not in (select t."listingId" from "TeacherProfile" t where t."listingId" is not null)"#
        );
        let cutoff = r#"(case when l.status = 'hidden' then $7 else $8 end)"#;
        let aged = format!(r#"{base} and l."updatedAt" < {cutoff}"#);
        let seen = format!(
            r#"{aged} and exists (select 1 from "DeadStockSeen" s where s."listingId" = l.id and s."firstSeenAt" < {cutoff})"#
        );
        Self { base, aged, seen }
    }
}

type Query<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

#[derive(Clone, Copy)]
struct Params {
    now: DbTime,
}

impl Params {
    /// `now` moved by whole milliseconds; a moment outside the calendar stays `now`.
    fn after(self, ms: i64) -> DbTime {
        DbTime::from_millis(self.now.millis().saturating_add(ms)).unwrap_or(self.now)
    }

    fn base<'q>(self, sql: String) -> Query<'q> {
        sqlx::query(AssertSqlSafe(sql))
            .bind(self.after(-ACTIVE_IMPORTER_DAYS * DAY_MS))
            .bind(CLEARED_SELLERS.map(str::to_owned).to_vec())
            .bind(DbTime::from_millis(CLEARED_BEFORE_MS).unwrap_or(self.now))
            .bind(OWNED_FEEDS.map(str::to_owned).to_vec())
            .bind(PROTECTED_SELLERS.map(str::to_owned).to_vec())
            .bind(PROTECTED_PREFIXES.map(str::to_owned).to_vec())
    }

    fn aged<'q>(self, sql: String) -> Query<'q> {
        self.base(sql)
            .bind(self.after(-HIDDEN_DAYS * DAY_MS))
            .bind(self.after(-FAST_DAYS * DAY_MS))
    }
}

async fn count(cx: &Cx, p: Params, rule: &str) -> Result<i64, DbError> {
    let sql = format!(r#"select count(*) as n from "Listing" l where {rule}"#);
    let row = p.aged(sql).fetch_one(&cx.db).await?;
    Ok(row.try_get("n")?)
}

pub async fn purge_dead_stock(
    cx: &Cx,
    now: DbTime,
    o: DeadStockOptions,
) -> Result<DeadStockResult, Error> {
    let p = Params { now };
    let rules = Rules::new();
    if o.dry_run {
        let remaining = count(cx, p, &rules.seen).await?;
        let aged = count(cx, p, &rules.aged).await?;
        return Ok(DeadStockResult {
            archive_expired: 0,
            deleted: 0,
            media_queued: 0,
            seen: 0,
            revived: 0,
            remaining,
            dry_run: true,
            if_seeded: Some(aged),
        });
    }

    // A clock is only worth what it watched: after a gap every clock restarts.
    let last_run = sqlx::query(r#"select 1 from "DeadStockRun" where "lastRunAt" > $1"#)
        .bind(p.after(-GAP_MS))
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
    if last_run.is_none() {
        sqlx::query(r#"delete from "DeadStockSeen""#)
            .execute(cx.db.one_write())
            .await
            .map_err(DbError::from)?;
    }
    let base = &rules.base;
    let revived = p
        .base(format!(
            r#"delete from "DeadStockSeen" s
    where (s."listingId", s."status") not in (select l.id, l.status from "Listing" l where {base})"#
        ))
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();
    let seen = p
        .base(format!(
            r#"insert into "DeadStockSeen" ("listingId", "firstSeenAt", "status")
    select l.id, $7, l.status from "Listing" l where {base} on conflict ("listingId") do nothing"#
        ))
        .bind(now)
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();
    // Written last: a run whose clock statements failed watched nothing.
    sqlx::query(
        r#"insert into "DeadStockRun" ("id", "lastRunAt") values (1, $1) on conflict ("id") do update set "lastRunAt" = excluded."lastRunAt""#,
    )
    .bind(now)
    .execute(cx.db.one_write())
    .await
    .map_err(DbError::from)?;

    let archive_expired = sqlx::query(r#"delete from "ListingArchive" where "keepUntil" < $1"#)
        .bind(now)
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?
        .rows_affected();

    let started = Instant::now();
    let mut deleted = 0;
    let mut media_queued = 0;
    while deleted < MAX_PER_RUN && started.elapsed() < ROW_BUDGET {
        let take = BATCH.min(MAX_PER_RUN - deleted);
        let seen_rule = &rules.seen;
        let sql = format!(
            r#"select l.id from "Listing" l where {seen_rule} order by l."updatedAt", l.id limit $9"#
        );
        let rows = p
            .aged(sql)
            .bind(i64::try_from(take).unwrap_or_default())
            .fetch_all(&cx.db)
            .await
            .map_err(DbError::from)?;
        let ids = rows
            .iter()
            .map(|row| row.try_get::<String, _>("id"))
            .collect::<Result<Vec<_>, _>>()
            .map_err(DbError::from)?;
        if ids.is_empty() {
            break;
        }
        let (gone, media) = delete_batch(cx, p, ids, seen_rule.clone()).await?;
        deleted += gone;
        media_queued += media;
        // The picked rows all gained a reason to stay: nothing more to do this run.
        if gone == 0 {
            break;
        }
    }
    Ok(DeadStockResult {
        archive_expired,
        deleted,
        media_queued,
        seen,
        revived,
        remaining: count(cx, p, &rules.seen).await?,
        dry_run: false,
        if_seeded: None,
    })
}

struct Gone {
    id: String,
    images: Option<String>,
    video: Option<String>,
    info: String,
}

/// One batch in one transaction: how many rows went and how many of their files were queued.
async fn delete_batch(
    cx: &Cx,
    p: Params,
    ids: Vec<String>,
    rule: String,
) -> Result<(u64, u64), Error> {
    let inner = cx.clone();
    cx.db
        .transaction_with(TxOptions::limit(TX_LIMIT), move |tx| {
            async move { delete_in(&inner, tx, p, ids, &rule).await }.boxed()
        })
        .await
}

async fn delete_in(
    cx: &Cx,
    tx: &mut Tx<'_>,
    p: Params,
    ids: Vec<String>,
    rule: &str,
) -> Result<(u64, u64), Error> {
    // Lock first, then re-check: the DELETE is a new statement with a new snapshot, so it sees every chat, order and
    // report committed before the lock.
    sqlx::query(r#"select l.id from "Listing" l where l.id = any($1::text[]) for update"#)
        .bind(ids.clone())
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
    let sql = format!(
        r#"delete from "Listing" l where l.id = any($9::text[]) and {rule}
        returning l.id, l.images, l.video, (to_jsonb(l) - array['images', 'video', 'searchText'])::text as info"#
    );
    let rows = p
        .aged(sql)
        .bind(ids)
        .fetch_all(&mut **tx)
        .await
        .map_err(DbError::from)?;
    let gone = rows
        .iter()
        .map(|row| {
            Ok(Gone {
                id: row.try_get("id")?,
                images: row.try_get("images")?,
                video: row.try_get("video")?,
                info: row.try_get("info")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(DbError::from)?;
    let Some(first) = gone.first() else {
        return Ok((0, 0));
    };

    let mut lines = String::new();
    for row in &gone {
        let info: Value = js_compat::json::parse(&row.info)?;
        lines.push_str(&js_compat::json::stringify(&info)?);
        lines.push('\n');
    }
    let data = brotli_stored(lines.as_bytes());
    let sha256: String = Sha256::digest(&data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let count = gone.len() as u64;
    sqlx::query(
        r#"insert into "ListingArchive" ("id", "archivedAt", "keepUntil", "encoding", "rows", "sha256", "data")
        values (gen_random_uuid()::text, $1, $2, 'jsonl+br', $3, $4, $5)"#,
    )
    .bind(p.now)
    .bind(p.after(ARCHIVE_DAYS * DAY_MS))
    .bind(i32::try_from(count).unwrap_or(i32::MAX))
    .bind(sha256)
    .bind(data)
    .execute(&mut **tx)
    .await
    .map_err(DbError::from)?;

    let host = cx
        .config
        .get("NEXT_PUBLIC_SUPABASE_URL")
        .unwrap_or_default();
    let refs: Vec<TombstoneRef> = gone
        .iter()
        .flat_map(|row| media_objects_of(row.images.as_deref(), row.video.as_deref(), host))
        .map(|object| TombstoneRef {
            bucket: object.bucket.to_owned(),
            path: object.key,
        })
        .collect();
    // 1,000 at a time: one upsert binds several values a row.
    for some in refs.chunks(1000) {
        let reason = TombstoneReason::DeadStock;
        write_tombstones(cx, tx, some, &reason, DbTime::now(), &Value::Null).await?;
    }
    let detail = json!({
        "count": count,
        "ids": gone.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        "mediaQueued": refs.len(),
        "fastDays": FAST_DAYS,
        "hiddenDays": HIDDEN_DAYS,
    });
    append_audit(
        tx,
        AuditInput {
            actor_type: ActorType::System,
            actor_id: Some("cron:dead-stock"),
            actor_ip: None,
            action: "listing.dead_stock_deleted",
            subject_type: SubjectType::Listing,
            subject_id: &first.id,
            detail: &detail,
            legal_basis: None,
        },
    )
    .await?;
    Ok((count, refs.len() as u64))
}

/// A brotli stream (RFC 7932) that stores `data` as it is: meta-blocks of at most 65,536 bytes, marked uncompressed.
pub(crate) fn brotli_stored(data: &[u8]) -> Vec<u8> {
    if data.is_empty() {
        // A window of 16 bits, the last meta-block, empty.
        return vec![0x06];
    }
    let mut out = Vec::with_capacity(data.len() + data.len() / 65_536 * 3 + 4);
    for (at, block) in data.chunks(65_536).enumerate() {
        // Bits from the lowest: (first block only: the window, one 0 bit), ISLAST 0, two bits for "four nibbles",
        // sixteen for the length less one, ISUNCOMPRESSED 1; zeros up to the next byte.
        let length = u32::try_from(block.len() - 1).unwrap_or_default();
        let header = if at == 0 {
            length << 4 | 1 << 20
        } else {
            length << 3 | 1 << 19
        };
        out.extend_from_slice(&header.to_le_bytes()[..3]);
        out.extend_from_slice(block);
    }
    // ISLAST 1, ISLASTEMPTY 1.
    out.push(0x03);
    out
}

#[cfg(test)]
#[path = "dead_stock_tests.rs"]
pub(crate) mod tests;
