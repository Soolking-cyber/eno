import { route } from '@/lib/api/handler'
import { purgeDeadStock } from '@/lib/core/dead-stock'
import { sweepTombstones } from '@/lib/core/storage-tombstones-sweep.svc'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
export const maxDuration = 300 // row batches stop starting at 120 s, the media sweep at 120 s more; eno-cron.sh allows 900 s

// Dead partner stock (src/lib/core/dead-stock.ts, owner 2026-12-02): imported rows seen dead 7 days (expired/stale) or 14
// (hidden) are DELETED, their photos queued as `dead_stock` tombstones — and swept HERE, in this job's own lane, so the
// daily sweep's erasures never wait behind them. Installed as a POLICY timer (every 15 minutes) by
// infra/vn-node/cron/install-cron-timers.sh — enabled by hand after `?dryRun=1` (counts only, writes nothing).
// `?seed=1` — ONCE, for the 2026-12-02 backlog the owner reviewed: rows already dead are seen as of their updatedAt;
// ignored once DeadStockSeen holds a row. The dry run's `ifSeeded` is what that first run would take.
//
// Response: `{ ok, archiveExpired, deleted, mediaQueued, seen, revived, remaining, dryRun, media, checkedAt }`. A backlog is not a failure:
// the next run carries on. Auth failures are `route()`'s 401.
export const GET = route({ auth: 'cron' }, async ({ req }) => {
  const q = new URL(req.url).searchParams
  const dryRun = q.get('dryRun') === '1'
  // A failing purge still sweeps the photos already queued (the daily sweep leaves them to this lane), then fails the run.
  let failure: unknown = null
  const result = await purgeDeadStock(new Date(), { dryRun, seedFromUpdatedAt: q.get('seed') === '1' }).catch((e) => { failure = e; return null })
  const media = dryRun ? null : await sweepTombstones(new Date(), 200, { reasons: { in: ['dead_stock'] }, maxBatches: 50, budgetMs: 120_000 })
  if (failure) throw failure
  return { ok: true, ...result, media, checkedAt: new Date().toISOString() }
})
