import 'server-only'
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { LISTINGS_BUCKET, LISTING_VIDEOS_BUCKET, getSupabaseAdmin } from '@/lib/supabase-admin'
import { STORAGE_HOST } from '@/lib/listing-image'
import { isStillReferenced } from '@/lib/core/storage-purge'
import { TOMBSTONE_GRACE_MS } from '@/lib/core/storage-tombstones'
import { logError } from '@/lib/log'

/**
 * ── THE DEAD-STOCK LANE'S SWEEP, IN BATCHES ───────────────────────────────────────────────────────
 *
 * storage-tombstones-sweep.svc.ts judges one object at a time (five LIKE scans, ~0.3 s): the 420,208 photos queued on
 * 2026-12-02 would have taken eleven days. Here a batch of up to 1,000 is CLAIMED, judged by ONE read, and removed in one
 * call per bucket. The rules are that sweep's:
 *   · an object goes only when no live row names it — listing photos and video, shop avatar and banner, profile avatar
 *     (storage-purge.ts isStillReferenced) — read afresh for every batch, just before it is removed;
 *   · a row is claimed first (its clock moved out by a lease) and removed only while the lease is still its clock;
 *   · a failure deletes nothing: the batch is left, due again when its lease ends, and the run stops.
 * ⚠️ THE READ COMPARES OBJECT KEYS, NOT SUBSTRINGS: every `…/object/public/<bucket>/<path>` in those columns, without its
 * query or fragment, against the queued `<bucket>/<path>`. Measured 2026-12-02 on production: 1,000 queued + 500 live → exactly
 * the 500, 3.1 s. An ad's reviewed picture (`listings/ads/…`) is held by its AdCreative: those few are asked one by one.
 */
export const DEAD_STOCK_MEDIA_BATCH = 1000
const LEASE_MS = TOMBSTONE_GRACE_MS
const utc = (d: Date) => Prisma.sql`(${d.toISOString()}::timestamptz at time zone 'utc')`

/** Which of `keys` (`<bucket>/<path>`) a live row still names. */
export const referencedKeysSql = (keys: string[]): Prisma.Sql => Prisma.sql`with refs as materialized (
    select distinct m[1] as k from (
      select l.images as t from "Listing" l union all select l.video from "Listing" l
      union all select s."avatarUrl" from "Seller" s union all select s."bannerUrl" from "Seller" s
      union all select s."bannerMobileUrl" from "Seller" s
      union all select p."avatarUrl" from "Profile" p) x
    cross join lateral regexp_matches(x.t, '/storage/v1/object/public/([^"\\\\?#[:space:]]+)', 'g') m)
  select u.k from unnest(${keys}::text[]) as u(k) where u.k in (select k from refs)`

export type DeadStockMediaResult = { removed: number; dropped: number; failed: number; remaining: number; queued: number }

type Claimed = { id: string; bucket: string; path: string }

export async function sweepDeadStockMedia(now = new Date(), opts: { budgetMs?: number } = {}): Promise<DeadStockMediaResult> {
  const started = Date.now()
  const buckets = [LISTINGS_BUCKET, LISTING_VIDEOS_BUCKET]
  const lease = new Date(now.getTime() + LEASE_MS)
  const r = { removed: 0, dropped: 0, failed: 0 }
  // No host, no judgement (as referenceVerdict): nothing is claimed.
  while (STORAGE_HOST && Date.now() - started < (opts.budgetMs ?? 120_000)) {
    // CLAIM, atomically: due rows only, never one another run holds.
    const batch = await db.$queryRaw<Claimed[]>`update "StorageTombstone" t set "notBefore" = ${utc(lease)}
      where t.id in (select d.id from "StorageTombstone" d where d.reason = 'dead_stock' and d.bucket = any(${buckets}::text[]) and d."notBefore" < ${utc(now)}
        order by d."notBefore" limit ${DEAD_STOCK_MEDIA_BATCH} for update skip locked)
      returning t.id, t.bucket, t.path`
    if (!batch.length) break
    try {
      const key = (t: Claimed) => `${t.bucket}/${t.path}`
      const held = new Set((await db.$queryRaw<{ k: string }[]>`${referencedKeysSql(batch.map(key))}`).map((x) => x.k))
      for (const t of batch.filter((b) => b.path.startsWith('ads/'))) {
        if (await isStillReferenced(`${STORAGE_HOST}/storage/v1/object/public/${t.bucket}/${t.path}`)) held.add(key(t))
      }
      const keep = batch.filter((t) => held.has(key(t))).map((t) => t.id)
      if (keep.length) r.dropped += (await db.storageTombstone.deleteMany({ where: { id: { in: keep }, notBefore: lease } })).count
      const go = batch.filter((t) => !held.has(key(t))).map((t) => t.id)
      for (const bucket of buckets) {
        // ⛔ THE LEASE AGAIN, RIGHT BEFORE THIS BUCKET'S OBJECTS GO: a row a writer refreshed since the claim is not ours any more.
        const ids = batch.filter((t) => t.bucket === bucket && go.includes(t.id)).map((t) => t.id)
        if (!ids.length) continue
        const rows = await db.$queryRaw<Claimed[]>`update "StorageTombstone" t set "notBefore" = ${utc(lease)}
          where t.id = any(${ids}::text[]) and t."notBefore" = ${utc(lease)} and t.reason = 'dead_stock' returning t.id, t.bucket, t.path`
        if (!rows.length) continue
        const { error } = await getSupabaseAdmin().storage.from(bucket).remove(rows.map((t) => t.path))
        if (error) throw new Error(`storage_remove_failed: ${error.message}`)
        r.removed += (await db.storageTombstone.deleteMany({ where: { id: { in: rows.map((t) => t.id) }, notBefore: lease } })).count
      }
    } catch (e) {
      r.failed += batch.length
      logError(e, { op: 'dead-stock.media' })
      break
    }
  }
  const [remaining, queued] = await Promise.all([
    db.storageTombstone.count({ where: { reason: 'dead_stock', notBefore: { lt: now } } }),
    db.storageTombstone.count({ where: { reason: 'dead_stock' } }),
  ])
  return { ...r, remaining, queued }
}
