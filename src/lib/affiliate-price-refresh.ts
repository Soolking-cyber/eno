/**
 * Daily price refresh for imported affiliate listings (owner, 2026-08-25: "fetch prices daily").
 *
 * ⛔ WHY THIS IS NOT `import-accesstrade.ts --apply` ON A TIMER. The importer's refresh set
 * includes category, subcategory, brand and model — fields that were REDONE BY HAND across all
 * 9,726 CellphoneS products (classify-cellphones.ts, since deleted 2026-10-03 — see git history;
 * extract-specs.ts) because the feed's own taxonomy put wallets and kickstands in "phones". Running
 * the importer nightly would silently undo that classification every night — and since the
 * second-hand focus (2026-10-03) the importer refuses these campaigns outright
 * (src/lib/retired-imports.ts). This job writes TWO columns and nothing else.
 *
 * ⛔ IT ALSO MUST NOT WRITE `previousPrice` / `priceDropAt`. Those drive the "price dropped" badge
 * AND the saved-search alert sweep (saved-search-alerts.ts:118) — a merchant feed that moves a few
 * thousand prices overnight would fire a price-drop alert mail per matching saved search, every
 * day, about a discount we did not set and cannot honour. The drop badge is for a SELLER lowering
 * their own ask; a merchant's shelf price is not that. Prices move silently here, by design.
 *
 * ⚠️ `affiliateUrl` IS refreshed alongside price. It is derived from the same feed row, and a
 * stale one is a dead link the owner has already had to report once — the aff_link repair below
 * is the same one the importer applies.
 */

import type { Prisma } from '@/generated/prisma/client'
import { licenceClearedSql } from '@/lib/licence-stamp'
type Sql = Prisma.Sql

/** One row of AccessTrade's `datafeeds` response — only the fields this job reads. */
export type FeedRow = {
  sku?: string | number
  product_id?: string | number
  name?: string
  price?: string | number
  discount?: string | number
  status_discount?: string | number
  aff_link?: string
  /** The merchant's product page — read by scripts/restore-accesstrade-used.ts (isUsedTitle looks at the slug). */
  url?: string
}

/**
 * The storefront name a campaign's products hang off. Mirrors `--name` in import-accesstrade.ts.
 *
 * ⛔ AN IMPORT THAT PASSES `--name` AND IS NOT LISTED HERE NEVER GETS ITS PRICES REFRESHED.
 * The nightly cron finds the storefront by `merchantNameFor(campaign)`
 * (api/cron/affiliate-prices/route.ts:77); a campaign whose products were imported under a
 * prettier display name resolves to the raw slug, matches no seller, and the run records
 * `no_storefront` and moves on. The listings keep whatever price they had on import, forever.
 *
 * MEASURED 2026-09-09, and it is not hypothetical: `ACCESSTRADE_CAMPAIGNS` is UNSET on both
 * containers, so the cron only ever walks `cellphones_cps`. BỀN COMPUTER (258 rows, campaign
 * `ben`) and Điện Thoại Vui (152 rows, `dienthoaivui`) have not had a price refreshed since the
 * day they were imported. Adding a campaign here is half the fix; the other half is putting its
 * slug in ACCESSTRADE_CAMPAIGNS on the box, and neither half works alone.
 *
 * ✅ THE OTHER HALF WAS DONE 2026-09-09 (`cellphones_cps,ben,dienthoaivui,tiki_creator` in both
 * container env files). ⛔ SINCE THE SECOND-HAND FOCUS (owner, 2026-10-03) ONLY TWO CAMPAIGNS ARE
 * LIVE: `cellphones_cps` (its used "cũ" shelf, ~1,264 rows, was kept) and `dienthoaivui` (a used-phone
 * shop, 152 rows). `tiki_creator` and `ben` were REMOVED from this map — every one of their rows is
 * hidden — so a stale env entry naming them resolves to the bare slug, finds no storefront and reports
 * `no_storefront` instead of walking a 45,000-row feed for nothing. The box env is set to
 * `cellphones_cps,dienthoaivui` alongside the deploy (see the second-hand plan, §6).
 * ⚠️ A KEPT CAMPAIGN STILL REACHES ITS HIDDEN ROWS IN `existing` — and leaves them alone: prices land
 * on active|sold only (applyPriceChanges), restores take sold rows only (applyStockReconcile).
 *
 * ⛔ A `Map`, NOT AN OBJECT LITERAL — and that is a correctness fix, not a style preference.
 * With a plain object, `MERCHANT_NAMES[campaign] ?? campaign` reads through Object.prototype, so
 * a campaign slug of `constructor` or `toString` returns a FUNCTION: `??` only catches
 * null/undefined, and an inherited method is neither. Measured — `merchantNameFor('constructor')`
 * returned `typeof 'function'` while the signature promises `string`, and the value then flows
 * straight into a `Seller.name` lookup. The slugs come from the operator-set ACCESSTRADE_CAMPAIGNS
 * env, so this is not attacker-reachable, but a typed function that can return a function is
 * wrong regardless of who can trigger it. A Map has no prototype chain to fall through.
 * (Found by all three review seats, 2026-09-09.)
 */
/* ⛔ EMPTY FROM THE ACCESSTRADE REMOVAL (owner, 2026-10-13: "remove all accesstrade products from the website") UNTIL
 * 2026-11-14, when the owner brought the two used shelves back ("import all 2nd hand one with comission" —
 * src/lib/retired-imports.ts, scripts/restore-accesstrade-used.ts). Back to the names they had before 10-13 (the
 * storefronts were never renamed). The other half is the box: ACCESSTRADE_CAMPAIGNS=cellphones_cps,dienthoaivui in
 * the container env and the timer enabled by hand (install-cron-timers.sh keeps it POLICY). */
const MERCHANT_NAMES = new Map<string, string>([
  ['cellphones_cps', 'CellphoneS'],
  ['dienthoaivui', 'Điện Thoại Vui'],
  // The crawl campaigns (retired-imports.ts `source: 'crawl'`) — their storefronts are looked up by FIXED id
  // (CAMPAIGN_SELLER_IDS); the name is for logs and the restock screen.
  ['hoanghamobile', 'Hoàng Hà Mobile'],
  ['shopdunk_web', 'ShopDunk'],
])

export function merchantNameFor(campaign: string): string {
  return MERCHANT_NAMES.get(campaign) ?? campaign
}

/**
 * The campaigns the nightly job walks, from `ACCESSTRADE_CAMPAIGNS`.
 *
 * ⛔ UNSET OR EMPTY MEANS NONE. The route used to read `ACCESSTRADE_CAMPAIGNS || 'cellphones_cps'`, so
 * emptying the env to stop the job silently re-armed CellphoneS — "remove the campaigns" and "walk the
 * one campaign we started with" were the same configuration. Now the only way to walk a campaign is to
 * name it. Trimmed, empties dropped, de-duplicated (a doubled slug would walk the feed twice).
 */
export function campaignsFromEnv(raw: string | null | undefined): string[] {
  return [...new Set((raw ?? '').split(',').map((s) => s.trim()).filter(Boolean))]
}

/**
 * ⛔ `/deep_link/<pub>?url=` 500s at AccessTrade; `/deep_link/<pub>/<campaignId>?url=` works.
 * The feed hands out the broken shape, so every link is repaired on the way in. Anything that is
 * neither already well-formed nor repairable is REFUSED rather than shipped unexamined.
 */
export function repairAffLink(affLink: string | undefined, campaignId: string): string | null {
  if (!affLink) return null
  if (/\/deep_link\/\d+\/\d+/.test(affLink)) return affLink
  const fixed = affLink.replace(/\/deep_link\/(\d+)\?/, `/deep_link/$1/${campaignId}?`)
  return fixed === affLink ? null : fixed
}

/**
 * The price a feed row is actually selling at.
 * ⛔ A ZERO OR NEGATIVE PRICE RENDERS AS "Free / Miễn phí" (price.tsx) — return null so the caller
 * keeps the last good price instead of publishing a free iPhone.
 */
export function feedPrice(p: FeedRow): number | null {
  const discounted = Number(p.status_discount) === 1 && Number(p.discount) > 0 ? Number(p.discount) : Number(p.price)
  return Number.isFinite(discounted) && discounted > 0 ? discounted : null
}

export type ExistingListing = { id: string; externalId: string | null; price: number; affiliateUrl: string | null }
export type PriceChange = { id: string; externalId: string; from: number; to: number; affiliateUrl: string | null }

/**
 * Pure diff: which listings the feed actually moves. Separated from IO so the decisions worth
 * getting right — "never write a zero", "skip no-ops" — are unit-testable without a network.
 *
 * ⚠️ SKIPPING NO-OPS IS LOAD-BEARING, not an optimisation. `Listing.updatedAt` is `@updatedAt`, so
 * writing all 9,726 rows nightly would restamp the entire affiliate catalogue every day. No feed
 * sort reads updatedAt today (feed-query.ts orders on rankScore/postedAt/price), but trust.ts
 * approximates a sale date from it, and a table where every row changed last night is a table
 * nobody can debug from.
 */
export function diffPrices(
  existing: ExistingListing[],
  feed: Map<string, { price: number; affiliateUrl: string | null }>,
  /**
   * Every `externalId` the walk SAW, including rows whose price was unusable and dropped.
   *
   * ⛔ WITHOUT IT, "THE MERCHANT DELISTED THIS" AND "THIS ROW'S PRICE DID NOT PARSE" ARE THE SAME
   * SHAPE — both are simply absent from `feed` — and the retire pass below would mark a product
   * sold because the merchant published it at `price: 0` for one night. Callers that cannot supply
   * the set get the old behaviour: nothing is ever considered delisted.
   */
  seenIds?: ReadonlySet<string>,
) {
  const changes: PriceChange[] = []
  const missingIds: string[] = []
  const presentIds: string[] = []
  let unchanged = 0
  let missingFromFeed = 0
  for (const l of existing) {
    if (!l.externalId) continue
    const row = feed.get(l.externalId)
    /**
     * ⚠️ ABSENT ≠ DELISTED, AND THAT IS STILL TRUE — it is the caller, not this function, that
     * decides whether a walk was complete enough to act on. The list is handed back rather than
     * acted on here so the completeness floors stay next to the numbers that justify them.
     */
    if (!row) {
      missingFromFeed++
      if (seenIds && !seenIds.has(l.externalId)) missingIds.push(l.id)
      continue
    }
    presentIds.push(l.id)
    const priceMoved = row.price !== l.price
    const linkMoved = row.affiliateUrl != null && row.affiliateUrl !== l.affiliateUrl
    if (!priceMoved && !linkMoved) { unchanged++; continue }
    changes.push({ id: l.id, externalId: l.externalId, from: l.price, to: row.price, affiliateUrl: linkMoved ? row.affiliateUrl : null })
  }
  return { changes, unchanged, missingFromFeed, missingIds, presentIds }
}

/**
 * Move imported rows between `active` and `sold` to match what the merchant's datafeed still
 * carries. The mirror of what `/api/cron/partner-stock` does for the scraped shops.
 *
 * ⛔ IT WRITES `status` AND NOTHING ELSE. Not `soldChannel`, not `salePrice`, not `saleConfirmedAt`
 * — and NOT `soldAt`, which an earlier draft did write. A reviewer put it plainly: `soldAt`
 * describes a sale exactly as much as the columns beside it, and this repo's sold badges, sold
 * counts and PUBLIC seller trust read it. Writing it would have booked up to 17,435 Tiki
 * delistings as sales on a storefront's record. Its only justification was a feed window that was
 * reviewed and reversed in this same change, so it buys nothing and costs trust data.
 *
 * ⚠️ A ROW RETIRED HERE THEREFORE HAS `status='sold'` WITH A NULL `soldAt` AND A NULL
 * `soldChannel` — which is precisely the signature the restore below matches on.
 *
 * ⚠️ `updatedAt` MOVES HERE, unlike in `applyPriceChanges`' no-op skip, and it should: a row
 * changing availability is a real edit that the ISR flush must see.
 */
export async function applyStockReconcile(
  dbc: { $executeRaw: (q: Sql) => Promise<number> },
  sql: { sql: typeof Prisma.sql; join: typeof Prisma.join; raw: typeof Prisma.raw },
  ids: { retire: string[]; restore: string[] },
) {
  let retired = 0
  let restored = 0
  for (let i = 0; i < ids.retire.length; i += 500) {
    const chunk = ids.retire.slice(i, i + 500)
    retired += await dbc.$executeRaw(sql.sql`
      UPDATE "Listing" SET status = 'sold', "updatedAt" = now()
       WHERE id IN (${sql.join(chunk.map((id) => sql.sql`${id}`))}) AND status = 'active'
    `)
  }
  for (let i = 0; i < ids.restore.length; i += 500) {
    const chunk = ids.restore.slice(i, i + 500)
    /**
     * ⛔ `"soldChannel" IS NULL` IS THE GUARD THAT KEEPS THIS OFF REAL SALES. A storefront row is
     * retired by the clause above, which never sets `soldChannel`; a row sold THROUGH eno carries
     * `'eno'` or `'external'`. Without this predicate a datafeed that re-listed a SKU would
     * resurrect a listing a buyer had already bought.
     */
    // ⚖️ OUTSIDE THE SELLER IDENTITY GATE BY DESIGN — only the ownerless affiliate storefronts reach
    // this (no person to verify; see seller-publish-decision.ts). An owned seller here would need it.
    // ⛔ The restore list is the restock screen's (src/lib/restock-screen.ts) — banned rows are not in it.
    // ⛔ AND the licence check's guard, as every status change back to active (src/lib/licence-stamp.ts).
    // `status = 'sold'` also keeps a tombstone ('removed') from ever being revived by a stale id.
    restored += await dbc.$executeRaw(sql.sql`
      UPDATE "Listing" SET status = 'active', "updatedAt" = now()
       WHERE id IN (${sql.join(chunk.map((id) => sql.sql`${id}`))})
         AND status = 'sold' AND "soldChannel" IS NULL AND "soldAt" IS NULL
         AND ${sql.raw(licenceClearedSql())}
    `)
  }
  return { retired, restored }
}

const API = 'https://api.accesstrade.vn/v1'

/** The campaign's numeric id, needed to repair every aff_link. Read from the API, never hardcoded. */
/**
 * ⛔ ACCESSTRADE RATE-LIMITS, AND A 429 IS A "WAIT", NOT A FAILURE (measured 2026-11-14: back-to-back datafeed pages
 * answer `429 {"message":"Rate limit exceeded","retry_after":1.0}` from the second request on — a restore dry run died on
 * page 2). Every call here goes through this: a 429 waits what the API asks (at least 1 s, growing per attempt, capped)
 * and retries; anything else is returned to the caller unchanged. Shared by the nightly job and the operator scripts.
 */
export type AccessTradeBudget = { deadline?: number; now?: () => number }

/**
 * ⛔ `deadline` (epoch ms) BOUNDS THE WHOLE RUN, NOT ONE CALL (codex, diff review round 4): eight retries of 45 s fetches and
 * growing waits are bounded per call, but a 50-page walk of them is not, and the nightly curl walks away at 900 s. With a
 * deadline no fetch outlives it and no wait crosses it: out of time, the 429 in hand is the answer (the caller throws on it,
 * so the walk counts as incomplete and retires nothing). Operator scripts pass none.
 */
export async function accessTradeGet(url: string, key: string, opts: { tries?: number; sleep?: (ms: number) => Promise<void> } & AccessTradeBudget = {}): Promise<Response> {
  const tries = opts.tries ?? 8
  const sleep = opts.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)))
  const now = opts.now ?? Date.now
  for (let attempt = 0; ; attempt++) {
    // ⛔ WHOLE milliseconds: AbortSignal.timeout throws ERR_OUT_OF_RANGE on a fraction (codex, gate round 8 — measured on Node 24).
    const left = opts.deadline === undefined ? 45_000 : Math.floor(Math.min(45_000, opts.deadline - now()))
    if (left <= 0) throw new Error(`AccessTrade: out of time before ${new URL(url).pathname}`)
    const res = await fetch(url, { headers: { Authorization: `Token ${key}` }, signal: AbortSignal.timeout(left) })
    if (res.status !== 429 || attempt >= tries) return res
    const body = (await res.json().catch(() => null)) as { retry_after?: number } | null
    const asked = Number(body?.retry_after)
    const wait = Math.min(20_000, Math.max(1_000, Number.isFinite(asked) ? asked * 1_000 : 2_000) * (attempt + 1))
    if (opts.deadline !== undefined && now() + wait >= opts.deadline) return res
    await sleep(wait)
  }
}

export async function campaignIdFor(campaign: string, key: string, budget: AccessTradeBudget = {}): Promise<string | null> {
  // ⚠️ `limit=50`. At limit>=100 this endpoint returns HTTP 200 with an EMPTY data array and no
  // `total` field — which reads exactly like "this publisher has no approved campaigns".
  const res = await accessTradeGet(`${API}/campaigns?approval=successful&limit=50`, key, budget)
  if (!res.ok) throw new Error(`campaigns: HTTP ${res.status}`)
  const json = (await res.json()) as { data?: { id: string; merchant: string }[] }
  return (json.data || []).find((c) => c.merchant === campaign)?.id ?? null
}

/**
 * Walk the whole datafeed into a map keyed by the same `externalId` the importer wrote.
 * ⛔ THE PAGE SIZE MUST NEVER SHRINK — AccessTrade's offsets are limit-relative, so asking for a
 * smaller final page re-reads the middle of the feed and the tail is never fetched at all, while
 * the progress counter still reaches 100%. Ask for a full page every time.
 */
export async function fetchFeedPrices(campaign: string, key: string, campaignId: string, onProgress?: (seen: number, total: number) => void, budget: AccessTradeBudget = {}) {
  const PAGE = 200
  // `name`/`url` ride along for scripts/restore-accesstrade-used.ts (which rows the shop still calls used); the
  // nightly job reads only price and link.
  const out = new Map<string, { price: number; affiliateUrl: string | null; name: string; url: string }>()
  // The SKUs dropped for an unusable price, with what the shop calls them: a used-only shelf still judges those (route).
  const unpriced = new Map<string, { name: string; url: string }>()
  // Every id the walk saw, INCLUDING the ones dropped for an unusable price — see the `seenIds`
  // note on diffPrices for why the two must not be conflated.
  const seenIds = new Set<string>()
  let total = Infinity
  let seen = 0
  let dropped = 0
  /**
   * ⚠️ A CEILING AS WELL AS THE EMPTY-PAGE BREAK. If page 1 ever omits `total`, the loop condition
   * is `seen < Infinity` and only `rows.length === 0` stops it. MEASURED 2026-08-25: page 999 of a
   * 49-page feed returns HTTP 200 with `data: []`, so today the break fires and this ceiling is
   * dead code. It exists because the cost of being wrong is a handler that hammers a partner's API
   * forever while the cron curl walks away at 900s and stacks another one tomorrow.
   */
  const MAX_PAGES = 500
  /**
   * ⛔ WHY THE LOOP ENDED IS THE WHOLE SIGNAL, AND NEITHER `seen` NOR `seenIds.size` CARRIES IT.
   * Comparing `seen >= total` alone treats an early empty page as a finished walk (600 of 1,000
   * rows, and the other 400 look delisted). Comparing `seenIds.size >= total` — the first attempt
   * at that fix — DEADLOCKS instead: `seenIds` holds DISTINCT ids while `total` counts rows, so one
   * duplicated SKU or one row with no id makes the set smaller than the total every night, forever,
   * and the reconcile never runs again. Both reviewers landed on that within one round.
   *
   * So the loop records whether it reached the total on its own terms. Duplicates padding `seen`
   * remain a coverage gap in theory; the caller's "still matching half our ACTIVE rows" floor is
   * what bounds that, and a bounded gap beats a permanent deadlock.
   */
  let endedEarly = false
  for (let page = 1; seen < total && page <= MAX_PAGES; page++) {
    const url = `${API}/datafeeds?campaign=${encodeURIComponent(campaign)}&limit=${PAGE}&page=${page}`
    const res = await accessTradeGet(url, key, budget)
    if (!res.ok) throw new Error(`datafeeds page ${page}: HTTP ${res.status}`)
    const json = (await res.json()) as { data?: FeedRow[]; total?: number }
    if (page === 1 && typeof json.total === 'number') total = json.total
    const rows = json.data || []
    // An empty page BEFORE the total is reached is a feed that stopped early, not a feed that ended.
    if (!rows.length) { endedEarly = seen < total; break }
    for (const p of rows) {
      seen++
      const externalId = String(p.sku || p.product_id || '').slice(0, 190)
      const price = feedPrice(p)
      if (externalId) seenIds.add(externalId)
      if (!externalId || price == null) {
        dropped++
        // ⛔ A SKU the walk ALSO saw with a price is judged by that row: the two maps never share a SKU, whichever row
        // came first (codex, gate round 5 — a stale unpriced twin retired a priced used row).
        if (externalId && !out.has(externalId)) unpriced.set(externalId, { name: String(p.name ?? ''), url: String(p.url ?? '') })
        continue
      }
      unpriced.delete(externalId)
      // ⛔ The FIRST priced sighting of a SKU wins, as in the importer (codex, gate round 12): one SKU, one verdict.
      if (!out.has(externalId)) out.set(externalId, { price, affiliateUrl: repairAffLink(p.aff_link, campaignId), name: String(p.name ?? ''), url: String(p.url ?? '') })
    }
    onProgress?.(seen, total)
  }
  /**
   * ⛔ "DID NOT THROW" IS NOT "WALKED THE WHOLE FEED", AND CONFLATING THEM CAN RETIRE A CATALOGUE.
   * This loop has THREE exits and only one of them means completion: `seen >= total` (done), an
   * empty page (`break` — a paginated endpoint that stopped early looks exactly like the end), and
   * MAX_PAGES. A reviewer put the number on it: 600 rows returned then an unexpected empty page
   * leaves 400 live listings absent from the map, and a caller that trusts a non-throwing walk
   * retires all 400.
   *
   * `complete` is true only when page 1 REPORTED a total and the walk reached it. A feed that omits
   * `total` is not a feed we may reconcile against — prices still refresh, nothing is retired.
   */
  const complete = Number.isFinite(total) && seen >= total && !endedEarly
  return { prices: out, unpriced, seenIds, seen, complete, total: Number.isFinite(total) ? total : seen, dropped }
}

/**
 * Write the changes in chunked multi-row UPDATEs.
 * ⚠️ ONE STATEMENT PER CHUNK, not per row: 9,726 individual `db.listing.update` round trips took
 * minutes; a `FROM (VALUES …)` join does the same work in a few seconds. Chunked at 500 so a
 * single statement never approaches the parameter ceiling.
 */
export async function applyPriceChanges(
  dbc: { $executeRaw: (q: Sql) => Promise<number> },
  sql: { sql: typeof Prisma.sql; join: typeof Prisma.join },
  changes: PriceChange[],
) {
  let written = 0
  for (let i = 0; i < changes.length; i += 500) {
    const chunk = changes.slice(i, i + 500)
    const values = sql.join(chunk.map((c) => sql.sql`(${c.id}, ${c.to}::double precision, ${c.affiliateUrl}::text)`))
    // COALESCE keeps the existing link when this row's link did not move — the diff passes null
    // for "unchanged", and overwriting a good link with null would break the buy button.
    // ⛔ ONLY `active` AND `sold` ROWS (2026-10-01, review) — the two states this job itself moves rows
    // between. A `sold` row must stay current: applyStockReconcile restores it the night its SKU returns,
    // and it is restored at the price written here. Everything else is someone else's decision:
    //   · a TOMBSTONE ('removed', src/lib/listing-removed.ts) keeps what was posted, as it was posted — a
    //     moderator's removal keeps the externalId, so the feed still matches it, but its price and link
    //     are the record;
    //   · a HIDDEN row (the ad-ban sweep, the import screen, the restock screen, a moderator's Hide) was
    //     taken down on purpose. Refreshing it bumped "updatedAt" every night, and the journaled hide's
    //     --rollback (src/lib/journaled-hide.ts) reads a moved "updatedAt" as "touched by a later write"
    //     and refuses to restore it — one nightly price tick made every ad-ban hide irreversible. Nothing
    //     needs a hidden row's price: it is not shown, and the first run after it is restored (to active
    //     or sold) refreshes it like any other row.
    // An allowlist, not `NOT IN (...)`: a status added later is left alone until someone decides otherwise.
    written += await dbc.$executeRaw(sql.sql`
      UPDATE "Listing" AS l
         SET price = v.price,
             "affiliateUrl" = COALESCE(v.aff, l."affiliateUrl"),
             "updatedAt" = now()
        FROM (VALUES ${values}) AS v(id, price, aff)
       WHERE l.id = v.id AND l.status IN ('active', 'sold')
    `)
  }
  return written
}
