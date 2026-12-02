import 'server-only'
import { createHash, randomUUID } from 'node:crypto'
import { promisify } from 'node:util'
import { brotliCompress, constants as zlib } from 'node:zlib'
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { appendAudit } from '@/lib/compliance/audit'
import { mediaUrlsOf } from '@/lib/core/listing-tombstone'
import { writeTombstones } from '@/lib/core/storage-tombstones'
import { listingObjectKey } from '@/lib/listing-image'
import { CAP_POOL_TABLE } from '@/lib/secondhand-showcase'

/**
 * ── DEAD PARTNER STOCK IS DELETED, NOT KEPT ───────────────────────────────────────────────────────
 *
 * Owner, 2026-12-02 (Admin › Listings read "Showing 80 of 156209"; 7,971 were live): "we need only the live ones rest
 * cleanup", "also we should have auto delete option for fast moving partner stores like rentals so we dont keep dead
 * stock in memory". Asked, the owner chose "Delete outright" over archive-then-delete, told that it departs from Law
 * 122/2025 Art 17.1(e) (posted information kept at least a year) and the Quy chế's then "at least 3 years" — the
 * owner's call. The same day the owner settled the record: "make it a year only info no photos" (the Quy chế's version 12).
 *
 * ⛔ SO EVERY DELETE SAVES THE TEXT FIRST, IN THE SAME TRANSACTION: one `ListingArchive` row per batch (scripts/
 * listing-archive.mjs) — each listing's row as JSON without images, video and searchText, brotli-compressed (~170 bytes a
 * listing against ~3 photos of ~100 KB) — kept DEAD_STOCK.archiveDays and then deleted by this job. If the copy cannot be
 * written the batch is rolled back. `node scripts/listing-archive.mjs find <listing id>` reads one back. The 133,769 rows
 * deleted before this existed were saved from that morning's dump as one `tsv+zst` row.
 *
 * WHAT GOES: an IMPORTED row (externalId set — a partner's catalogue copy, never a listing a person posted here) SEEN
 * DEAD by this job for DEAD_STOCK.fastDays (expired / stale: the partner no longer lists it, or it was not refreshed) or
 * DEAD_STOCK.hiddenDays (hidden), and not changed for as long. Its first-party photos and video are queued as
 * `dead_stock` storage tombstones, swept by this job's own lane (sweepTombstones, reason `dead_stock` only) — the general
 * daily sweep never waits behind them — and an object goes only when NO remaining row references it.
 *
 * ⛔ "SEEN DEAD", NOT updatedAt ALONE (opus, commit gate): the importers' printed rollbacks (`UPDATE … SET status =
 * 'hidden' WHERE "sellerId" = …`) leave updatedAt as it was, so a shop hidden by hand a minute ago can carry an updatedAt
 * months old. DeadStockSeen (scripts/dead-stock-ddl.mjs) holds when this job first saw each row dead; a row that comes
 * back to life (or changes how it is dead) leaves it, and a day without a run restarts every clock, so it is continuous. The 2026-12-02 backlog is seeded once from updatedAt (the owner chose
 * to delete it: ?seed=1 on the route — honoured only while DeadStockSeen is empty, and until DEAD_STOCK_SEED_UNTIL).
 *
 * WHAT STAYS, whatever its age (the delete locks the rows and re-checks every one of these first):
 *   · a row with a conversation, an order (onDelete: Restrict), a report, a partner purchase link or a teacher profile;
 *   · a row with a sale RECORDED on it — a buyer, a channel or a confirmation — whatever its status now (a transaction's record,
 *     three years). ⚠️ NOT soldAt: an importer sets it when a partner's item is gone (5,658 rows, 2026-12-02: no buyer or channel);
 *   · every row of a storefront with an OPEN report on it or its owner (the Quy chế's Article 13: kept until it is settled);
 *   · a row under a compliance review, an authority takedown order or a licence hold (verificationNotes 'licence:held');
 *   · an UNVERIFIED row — moderation's Unverify / Unpublish, which file no report (25 rows on 2026-12-02);
 *   · a REMOVED row — a moderation tombstone, kept for the retention period (listing-tombstone-retention.ts), and the
 *     externalId that stops its importer bringing it back;
 *   · a HIDDEN row of a storefront whose importer still runs — an imported row created, or a live one touched, in the last
 *     DEAD_STOCK.activeImporterDays: deleting the hidden copy would let the next run bring it back live (opus, commit gate);
 *   · every row of a CLAIMED storefront (Seller.ownerId): its owner may have hidden it for the season. Only the feeds in
 *     DEAD_STOCK_OWNED_FEEDS go — GoPlus, whose daily import alone decides what is expired;
 *   · the second-hand showcase's restore pool (CAP_POOL_TABLE: its weekly run publishes replacements from these rows);
 *   · the owner's protected stores (owner 2026-10-03: "esim vinwonders sdc store eno trading dont touch") — by seller id,
 *     and the eSIM offers by their importer's externalId prefixes (scripts/import-esim.ts);
 *   · everything a person posted (no externalId), and every live or sold row.
 *
 * Journaled: one `listing.dead_stock_deleted` row per batch in the hash-chained audit log, with the ids.
 */
export const DEAD_STOCK = {
  /** expired / stale imports — fast-moving stock (rentals, vehicles, partner shops) */
  fastDays: 7,
  /** hidden imports */
  hiddenDays: 14,
  /** a storefront that imported a row this recently still has a running importer */
  activeImporterDays: 30,
  /** longer than this between two runs and every clock restarts */
  gapMs: 24 * 60 * 60 * 1000,
  /** the deleted listings' text is kept this long (a year, plus the leap day a year can hold), then deleted */
  archiveDays: 366,
  batch: 500,
  /** rows per run; the timer (every 15 minutes) drains a backlog */
  maxPerRun: 20_000,
  /** stop starting row batches after this; the media sweep gets the rest of the route's 300 s */
  rowBudgetMs: 120_000,
} as const

/** SDC_store, VinWonders, eno Trading (Seller ids, measured 2026-12-02). */
export const DEAD_STOCK_PROTECTED_SELLERS: readonly string[] = [
  'cmtckzkuc01wm01s7ub6f0xsi',
  'cmt6v9x4o00004fq4v6qokman',
  '98d8c622-777a-4852-856b-9200a1474ae6',
]
/** Claimed storefronts whose expired / stale rows are a feed's alone: GoPlus (scripts/import-goplus.ts, daily). */
export const DEAD_STOCK_OWNED_FEEDS: readonly string[] = ['1f82663d-0bf3-4da0-9adf-91b1ae6a82a8']
/**
 * Hidden rows the owner named for deletion although their storefront is claimed, its importer live and every row holds a
 * staff-only source link: CellphoneS's 9,046 (owner, 2026-12-02: "cellphones yes"). ⛔ That backlog only — a row hidden or
 * touched since `before` is under the ordinary rules. No scheduled job creates CellphoneS rows but import-new-apple, whose
 * `new:` rows are live; import-accesstrade.ts (by hand) skips its new goods.
 */
export const DEAD_STOCK_CLEARED_HIDDEN = { sellers: ['cmt78nvif0000gpq48kvzmxjw'] as readonly string[], before: new Date('2026-12-02T00:00:00Z') }
/** ?seed=1 is honoured until this moment only (and while DeadStockSeen is empty): it is for the 2026-12-02 backlog. */
export const DEAD_STOCK_SEED_UNTIL = new Date('2026-12-10T00:00:00Z')
/** The eSIM shelf: scripts/import-esim.ts writes `esim:<carrier>:<offer>` and `plan:<carrier>:<CODE>`. */
export const DEAD_STOCK_PROTECTED_EXTERNAL_PREFIXES: readonly string[] = ['esim:', 'plan:']

const compress = promisify(brotliCompress)
const DAY_MS = 24 * 60 * 60 * 1000
/** What the archive keeps of a listing: its whole row but the media and the derived search text. */
export const ARCHIVED_INFO = Prisma.sql`to_jsonb(l) - array['images', 'video', 'searchText']`
/** A `timestamp` (UTC wall clock, as Prisma writes it) — never left to the session's time zone (+07 on this box). */
const utc = (d: Date) => Prisma.sql`(${d.toISOString()}::timestamptz at time zone 'utc')`
const daysBefore = (now: Date, days: number) => utc(new Date(now.getTime() - days * DAY_MS))

/**
 * Dead now, and nothing keeps it — no age test. Over `"Listing" l`. ⚠️ The active-importer list is an UNCORRELATED array
 * (one scan per statement): as a correlated NOT EXISTS over storefronts of 50k rows it ran past two minutes on production
 * (2026-12-02). ⚠️ AND EVERY KEEP-LIST IS `NOT IN (…)`, A HASHED SUBPLAN, NEVER A NOT EXISTS ANTI-JOIN: the planner expects ~120
 * of these rows and finds 130,000, so it chose nested loops over the pool (864 million comparisons, 74 s, the first runs' 500).
 * Each list drops its NULLs, so `not in` can never turn unknown.
 */
export function deadStockBase(now: Date): Prisma.Sql {
  const prefixes = DEAD_STOCK_PROTECTED_EXTERNAL_PREFIXES.map((p) => `${p}%`)
  // Only the three keep-rules below that these rows would otherwise meet; every other one still holds.
  const cleared = Prisma.sql`(l.status = 'hidden' and l."sellerId" = any(${[...DEAD_STOCK_CLEARED_HIDDEN.sellers]}::text[]) and l."updatedAt" < ${utc(DEAD_STOCK_CLEARED_HIDDEN.before)})`
  return Prisma.sql`l."externalId" is not null
    and l.status in ('expired', 'stale', 'hidden')
    and l.verified
    and l."soldToProfileId" is null and l."soldChannel" is null and l."saleConfirmedAt" is null
    and (${cleared} or l.status <> 'hidden' or l."sellerId" <> all(array(select distinct x."sellerId" from "Listing" x where x."externalId" is not null and (x."createdAt" > ${daysBefore(now, DEAD_STOCK.activeImporterDays)} or (x.status = 'active' and x."updatedAt" > ${daysBefore(now, DEAD_STOCK.activeImporterDays)})))))
    and (${cleared} or l."sellerId" = any(${[...DEAD_STOCK_OWNED_FEEDS]}::text[]) and l.status <> 'hidden' or exists (select 1 from "Seller" s where s.id = l."sellerId" and s."ownerId" is null))
    and l.id not in (select h.id from ${Prisma.raw(`"${CAP_POOL_TABLE}"`)} h where h.id is not null)
    and l."sellerId" <> all(${[...DEAD_STOCK_PROTECTED_SELLERS]}::text[])
    and not (l."externalId" like any(${prefixes}::text[]))
    and l."takedownOrderId" is null
    and coalesce(l."complianceStatus", 'clear') = 'clear'
    and l."verificationNotes" is distinct from 'licence:held'
    and l.id not in (select c."listingId" from "Conversation" c where c."listingId" is not null)
    and l.id not in (select o."listingId" from "Order" o where o."listingId" is not null)
    and l.id not in (select r."listingId" from "Report" r where r."listingId" is not null)
    and l."sellerId" not in (select r."targetSellerId" from "Report" r where r.status = 'open' and r."targetSellerId" is not null)
    and l."sellerId" not in (select s.id from "Seller" s join "Report" r on r."targetProfileId" = s."ownerId" where r.status = 'open')
    and (${cleared} or l.id not in (select p."listingId" from "PartnerPurchaseLink" p where p."listingId" is not null))
    and l.id not in (select t."listingId" from "TeacherProfile" t where t."listingId" is not null)`
}

const cutoff = (now: Date) => Prisma.sql`(case when l.status = 'hidden' then ${daysBefore(now, DEAD_STOCK.hiddenDays)} else ${daysBefore(now, DEAD_STOCK.fastDays)} end)`

/** Dead and unchanged long enough — what a seeded first run would take (the dry run's `ifSeeded`). */
export const deadStockAged = (now: Date): Prisma.Sql => Prisma.sql`${deadStockBase(now)} and l."updatedAt" < ${cutoff(now)}`

/** Dead long enough: the base rule, SEEN dead and unchanged for its status's days. */
export const deadStockWhere = (now: Date): Prisma.Sql =>
  Prisma.sql`${deadStockAged(now)} and exists (select 1 from "DeadStockSeen" s where s."listingId" = l.id and s."firstSeenAt" < ${cutoff(now)})`

export type DeadStockResult = { archiveExpired: number; deleted: number; mediaQueued: number; seen: number; revived: number; remaining: number; dryRun: boolean; ifSeeded?: number }

export async function purgeDeadStock(now = new Date(), opts: { dryRun?: boolean; maxRows?: number; seedFromUpdatedAt?: boolean } = {}): Promise<DeadStockResult> {
  const base = deadStockBase(now)
  const where = deadStockWhere(now)
  const count = async (w = where) => Number((await db.$queryRaw<{ n: bigint }[]>`select count(*) as n from "Listing" l where ${w}`)[0]?.n ?? 0)
  if (opts.dryRun) return { archiveExpired: 0, deleted: 0, mediaQueued: 0, seen: 0, revived: 0, remaining: await count(), dryRun: true, ifSeeded: await count(deadStockAged(now)) }

  const seeding = !!opts.seedFromUpdatedAt && now < DEAD_STOCK_SEED_UNTIL && !(await db.$queryRaw<unknown[]>`select 1 from "DeadStockSeen" limit 1`).length
  // ⛔ A CLOCK IS ONLY WORTH WHAT IT WATCHED (opus, commit gate): after a gap (the timer off) a row may have lived and died
  // again unseen, so every clock restarts; a row no longer dead, or dead in another way, loses its own.
  const lastRun = await db.$queryRaw<unknown[]>`select 1 from "DeadStockRun" where "lastRunAt" > ${utc(new Date(now.getTime() - DEAD_STOCK.gapMs))}`
  if (!lastRun.length) await db.$executeRaw`delete from "DeadStockSeen"`
  // A hashed NOT IN, for deadStockBase's reason: as a NOT EXISTS it became a nested loop over the whole table once the
  // backlog had shrunk, and the 2026-12-02 run stopped at 100,000 deleted. Listing.id and .status are never null.
  const revived = await db.$executeRaw`delete from "DeadStockSeen" s
    where (s."listingId", s."status") not in (select l.id, l.status from "Listing" l where ${base})`
  const seenAt = seeding ? Prisma.sql`least(l."updatedAt", ${utc(now)})` : utc(now)
  const seen = await db.$executeRaw`insert into "DeadStockSeen" ("listingId", "firstSeenAt", "status")
    select l.id, ${seenAt}, l.status from "Listing" l where ${base} on conflict ("listingId") do nothing`
  // Written last: a run whose clock statements failed watched nothing.
  await db.$executeRaw`insert into "DeadStockRun" ("id", "lastRunAt") values (1, ${utc(now)}) on conflict ("id") do update set "lastRunAt" = excluded."lastRunAt"`

  const archiveExpired = await db.$executeRaw`delete from "ListingArchive" where "keepUntil" < ${utc(now)}`

  const started = Date.now()
  const maxRows = Math.min(opts.maxRows ?? DEAD_STOCK.maxPerRun, DEAD_STOCK.maxPerRun)
  let deleted = 0
  let mediaQueued = 0
  while (deleted < maxRows && Date.now() - started < DEAD_STOCK.rowBudgetMs) {
    const take = Math.min(DEAD_STOCK.batch, maxRows - deleted)
    const ids = (await db.$queryRaw<{ id: string }[]>`select l.id from "Listing" l where ${where} order by l."updatedAt" limit ${take}`).map((r) => r.id)
    if (!ids.length) break
    const done = await db.$transaction(async (tx) => {
      // ⛔ LOCK FIRST, THEN RE-CHECK (opus, commit gate): under READ COMMITTED a DELETE's NOT EXISTS reads its own
      // statement's snapshot, and a chat committed while it waited would be cascaded away with the row. FOR UPDATE holds
      // the rows (a new chat's FK check waits for it, then finds no listing); the DELETE that follows is a new statement
      // with a new snapshot, so it sees every chat, order and report committed before the lock.
      await tx.$queryRaw`select l.id from "Listing" l where l.id = any(${ids}::text[]) for update`
      const gone = await tx.$queryRaw<{ id: string; images: string | null; video: string | null; info: unknown }[]>`
        delete from "Listing" l where l.id = any(${ids}::text[]) and ${where}
        returning l.id, l.images, l.video, ${ARCHIVED_INFO} as info`
      if (!gone.length) return { rows: 0, media: 0 }
      // ⛔ ASYNC, AND NOT THE DEFAULT QUALITY 11 (opus, commit gate): this runs in the process that serves eno.vn. Off the event
      // loop, quality 5 packs a 500-listing batch in tens of milliseconds.
      const data = await compress(Buffer.from(gone.map((g) => JSON.stringify(g.info)).join('\n') + '\n', 'utf8'), { params: { [zlib.BROTLI_PARAM_QUALITY]: 5 } })
      await tx.$executeRaw`insert into "ListingArchive" ("id", "archivedAt", "keepUntil", "encoding", "rows", "sha256", "data")
        values (${randomUUID()}, ${utc(now)}, ${utc(new Date(now.getTime() + DEAD_STOCK.archiveDays * DAY_MS))}, 'jsonl+br', ${gone.length}, ${createHash('sha256').update(data).digest('hex')}, ${data})`
      const refs = gone.flatMap(mediaUrlsOf).map((u) => listingObjectKey(u)).filter((k): k is NonNullable<typeof k> => !!k).map((k) => ({ bucket: k.bucket, path: k.key }))
      // 1,000 at a time: one upsert binds three values a row, and a batch of photo-heavy rentals would pass the limit.
      for (let i = 0; i < refs.length; i += 1000) await writeTombstones(tx, refs.slice(i, i + 1000), 'dead_stock')
      await appendAudit(tx, {
        actorType: 'system',
        actorId: 'cron:dead-stock',
        action: 'listing.dead_stock_deleted',
        subjectType: 'listing',
        subjectId: gone[0].id,
        detail: { count: gone.length, ids: gone.map((g) => g.id), mediaQueued: refs.length, fastDays: DEAD_STOCK.fastDays, hiddenDays: DEAD_STOCK.hiddenDays },
      })
      return { rows: gone.length, media: refs.length }
    }, { timeout: 120_000 })
    deleted += done.rows
    mediaQueued += done.media
    if (done.rows === 0) break // the select's rows all gained a reason to stay — nothing more to do this run
  }
  return { archiveExpired, deleted, mediaQueued, seen, revived, remaining: await count(), dryRun: false }
}
