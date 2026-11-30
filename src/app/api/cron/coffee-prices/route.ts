import { route } from '@/lib/api/handler'
import { db } from '@/lib/db'
import { updateListingCore } from '@/lib/core/listings'
import { logError } from '@/lib/log'
import { scopedListingWhere } from '@/lib/edition-scope'
import { ictDay, ENO_TRADING_SELLER_ID } from '@/lib/coffee-prices'
import { ALERT_SKIPS, COFFEE_ROWS, NOTION_SITE, parseSheet, planSync, sheetQuery } from '@/lib/coffee-sync'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'
export const maxDuration = 60

/**
 * DAILY: eno Trading's green-coffee prices from the supplier's Notion sheet, +10% (src/lib/coffee-sync.ts has the rules and
 * the owner's decisions). Timer: infra/vn-node/cron/install-cron-timers.sh `coffee-prices`.
 *
 * ⚠️ EVERY PRICE GOES THROUGH updateListingCore, the app's own edit path: it writes the PriceChange row the price list's
 * chart is drawn from (/robusta-coffee-price-vietnam), refreshes the listing page, and runs the price-drop pipeline. A raw
 * UPDATE would move the price and leave no history.
 * ⛔ A SHEET THAT DID NOT LOAD, OR DOES NOT LOOK LIKE ITSELF, CHANGES NOTHING (parseSheet → null): 502 with the reason.
 * ⛔ ONLY THE PINNED LOTS, ONLY eno Trading's: the ids come from COFFEE_ROWS and are re-checked against the seller here, so a
 * listing id that ever changed hands could not be repriced by this job.
 * ⚠️ A SKIP A PERSON SHOULD SEE FAILS THE RUN (500 + logError): a sheet or mapping problem (ALERT_SKIPS) or a refused update
 * leaves the timer unit FAILED in `systemctl --failed` instead of a quiet 200 while the lots go stale (gate review).
 * `?dry=1` answers the plan without writing anything.
 */
export const GET = route({ auth: 'cron' }, async ({ req }) => {
  const dry = new URL(req.url).searchParams.get('dry') === '1'
  let json: unknown
  try {
    const res = await fetch(`${NOTION_SITE}/api/v3/queryCollection?src=initial_load`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'user-agent': 'eno.vn price sync (+https://eno.vn)' },
      body: JSON.stringify(sheetQuery()),
      signal: AbortSignal.timeout(20_000),
    })
    // Existing contract codes (src/lib/api/errors.ts): the sheet's HTTP status rides beside the code.
    if (!res.ok) return Response.json({ ok: false, error: 'fetch_failed', status: res.status }, { status: 502 })
    json = await res.json()
  } catch (err) {
    logError(err, { job: 'coffee-prices', step: 'sheet fetch' })
    return Response.json({ ok: false, error: 'fetch_failed' }, { status: 502 })
  }
  const rows = parseSheet(json)
  if (!rows) return Response.json({ ok: false, error: 'source_failure' }, { status: 502 })

  const lots = await db.listing.findMany({
    // The marketplace scope wraps the predicate (edition-lint rule A: never spread beside a sellerId).
    where: await scopedListingWhere({ id: { in: Object.keys(COFFEE_ROWS) }, sellerId: ENO_TRADING_SELLER_ID, priceUnit: 'VND/kg' }),
    select: { id: true, price: true, status: true },
  })
  // Only an ACTIVE lot is repriced; a hidden, sold or removed one is skipped quietly (gate review: a price drop on it would
  // bell savers about a lot they cannot open). An admin hiding a lot is a decision, not an alert.
  const live = lots.filter((l) => l.status === 'active')
  const notLive = new Set(lots.filter((l) => l.status !== 'active').map((l) => l.id))
  const plan = planSync(rows, new Map(live.map((l) => [l.id, l.price])), ictDay(new Date()), notLive)
  if (dry) return Response.json({ ok: true, dry: true, plan })

  const results: { listingId: string; ok: boolean; from?: number; to?: number; error?: string }[] = []
  for (const item of plan) {
    if (item.action !== 'update') continue
    // ⚠️ ONE LOT'S FAILURE IS ITS OWN: a throw (a DB timeout, a purge) is recorded and the run goes on, so the answer always
    // says which lots moved (gate review).
    try {
      const r = await updateListingCore(item.listingId, { price: item.to })
      results.push(r.ok ? { listingId: item.listingId, ok: true, from: item.from, to: item.to } : { listingId: item.listingId, ok: false, error: r.error })
      if (!r.ok) logError(new Error(`coffee-prices: update refused (${r.error})`), { job: 'coffee-prices', listingId: item.listingId, detail: r.detail })
    } catch (err) {
      results.push({ listingId: item.listingId, ok: false, error: 'internal_error' })
      logError(err, { job: 'coffee-prices', listingId: item.listingId })
    }
  }
  const skipped = plan.filter((p) => p.action === 'skip' && p.reason !== 'unchanged')
  const alerts = skipped.filter((p) => p.action === 'skip' && ALERT_SKIPS.has(p.reason))
  if (alerts.length) logError(new Error(`coffee-prices: ${alerts.length} lot(s) need a look`), { job: 'coffee-prices', alerts })
  const ok = results.every((r) => r.ok) && alerts.length === 0
  return Response.json({ ok, updated: results, skipped }, { status: ok ? 200 : 500 })
})
