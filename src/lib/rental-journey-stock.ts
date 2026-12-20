import { unstable_cache } from 'next/cache'
import type { Prisma } from '@/generated/prisma/client'
import { db8 } from '@/lib/db8'
import { scopedListingWhere } from '@/lib/edition-scope'
import { provinceWhere } from '@/lib/province-match'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { buildListingWhere } from '@/lib/saved-search-where'
import type { RentCheckKind } from '@/lib/rent-check'
import {
  NEARBY_DISTRICTS, adjacentKinds, confirmedBudget, freshCutoffs, journeySearch,
  type JourneyState, type StockProbe,
} from '@/lib/rental-journey'
import { where8From7 } from '@/lib/where8/from7'

/**
 * WHAT IS ON OFFER NOW for a rental journey state — read from the live listings, never from the index snapshot.
 * ⛔ THE SAME WHERE AS THE EXPLORER AND THE ALERTS (buildListingWhere over the state's saved-search shape), plus Ho Chi Minh City,
 * the edition's scope and the freshness rule (rental-journey.ts freshCutoffs). So the count a reader sees here is the count the
 * "active homes" link and a saved alert will show. It differs from the index on purpose: the index is a daily snapshot of asking
 * rents with cross-posts removed; this is what is listed this minute, cross-posts included.
 * Bounded: at most 1 + 1 + 1 + 4..5 + 2 counts, each a COUNT(*).
 */
async function freshWhere(state: JourneyState, now: number): Promise<Prisma.ListingWhereInput> {
  const base = await buildListingWhere(journeySearch(state))
  const { defaultCutoff, longWindow } = freshCutoffs(now)
  const longIds = longWindow.flatMap((w) => w.sellers)
  const fresh: Prisma.ListingWhereInput = {
    OR: [
      { affiliateUrl: null },
      { AND: [{ sellerId: { notIn: longIds } }, { postedAt: { gte: defaultCutoff } }] },
      ...longWindow.map((w) => ({ AND: [{ sellerId: { in: w.sellers } }, { postedAt: { gte: w.cutoff } }] })),
    ],
  }
  return scopedListingWhere({ AND: [base, provinceWhere('Ho Chi Minh'), fresh] })
}

/** COUNT(*) of the listings matching a Prisma 7 filter object (the explorer's, built from data), compiled by where8From7. */
const countWhere = async (where: Prisma.ListingWhereInput): Promise<number> =>
  // edition-lint-allow: every caller passes `await freshWhere(...)` (or an AND around it), which IS `scopedListingWhere(...)` (the edition scope cannot be lost).
  (await db8.orm.public.Listing.where(where8From7('Listing', where)).aggregate((a) => ({ n: a.count() }))).n

const countOf = async (state: JourneyState, now: number): Promise<number> => countWhere(await freshWhere(state, now))

/** ⛔ `attributes` is nullable and SQL's `NOT (NULL LIKE x)` is NULL, so a bare NOT/contains silently drops a listing with no attributes at all. */
const noAttribute = (key: string): Prisma.ListingWhereInput => ({ OR: [{ attributes: null }, { NOT: { attributes: { contains: key } } }] })

const KNOWN = new Set(DISTRICTS.map((d) => d.slug).filter((x) => x !== 'all'))

export async function probeStock(state: JourneyState, nearby: string[] | null, now: number = Date.now()): Promise<StockProbe> {
  // ⛔ A district the explorer does not know would read as "no district" (buildListingWhere) and count the whole city: never.
  if (state.district && !KNOWN.has(state.district)) return { exact: 0, cheapest: null, unknownBedrooms: 0, nearby: [], adjacent: [] }
  const kind: RentCheckKind = state.kind ?? 'apartment'
  const noBudget: JourneyState = { ...state, budget: null }
  const [exact, cheapest, unknownBedrooms, near, adj] = await Promise.all([
    countOf(state, now),
    state.budget === null || !state.district
      ? Promise.resolve(null)
      // edition-lint-allow: `await freshWhere(...)` IS `scopedListingWhere(...)`.
      : db8.orm.public.Listing.where(where8From7('Listing', await freshWhere(noBudget, now))).aggregate((a) => ({ min: a.min('price') })).then((r) => r.min ?? null),
    // Apartments in the district that name no bedroom count: never counted as a match for a bedroom class.
    state.district && ['studio', 'br1', 'br2', 'br3plus'].includes(kind)
      ? countWhere(await freshWhere({ ...state, kind: 'apartment' }, now).then((w) => ({ AND: [w, noAttribute('"bedrooms"'), noAttribute('"aptType"')] })))
      : Promise.resolve(0),
    Promise.all((nearby ?? NEARBY_DISTRICTS[state.district ?? ''] ?? []).map(async (slug) => ({ slug, n: await countOf({ ...state, district: slug }, now) }))),
    Promise.all(adjacentKinds(kind).map(async (k) => ({ kind: k, n: await countOf({ ...state, kind: k }, now) }))),
  ])
  return {
    exact, cheapest, unknownBedrooms,
    nearby: near.filter((x) => x.n > 0).sort((a, b) => b.n - a.n),
    adjacent: adj.filter((x) => x.n > 0),
  }
}

/**
 * ⛔ THE CACHE KEY: one entry per NORMALIZED state, so two spellings of the same pick share one read. The state is already parsed
 * (district slug or null, kind or null, budget a whole number or null); `nearby` is sorted (its order never changes the counts).
 * `now` is not in the key: the entry lives STOCK_CACHE_SECONDS, which is far inside the freshness window's day granularity.
 */
export const STOCK_CACHE_SECONDS = 60
export function stockCacheKey(state: JourneyState, nearby: string[] | null): string {
  return JSON.stringify([state.district ?? '', state.kind ?? '', state.budget === null ? '' : confirmedBudget(state.budget) ?? 'x', nearby === null ? null : [...new Set(nearby)].sort()])
}

/** probeStock, remembered ~60 s per normalized state. A failed read throws inside the callback, so it is never cached. */
export function probeStockCached(state: JourneyState, nearby: string[] | null): Promise<StockProbe> {
  // ⛔ An out-of-range or non-step budget never reaches the database: the caller reads the rejection as "cannot check" (verdict 'unknown').
  if (state.budget !== null && confirmedBudget(state.budget) !== state.budget) return Promise.reject(new Error('budget out of range'))
  const run = () => probeStock(state, nearby)
  run.toString = () => 'rental-journey-stock-probe' // key = keyParts only (see load-rent-index.ts: the bundle must not change the key)
  return unstable_cache(run, ['rental-journey-stock', stockCacheKey(state, nearby)], { revalidate: STOCK_CACHE_SECONDS })()
}
