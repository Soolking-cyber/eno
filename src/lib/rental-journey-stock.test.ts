import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The stock probe's counts run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md) through the REAL explorer where
// (saved-search-where.ts buildListingWhere, district-match, attr-match) and the real province match: only the edition scope
// is a stand-in, in the shape the real scopedListingWhere returns (the desk excluded, the teachers category excluded).
const h = vi.hoisted(() => ({ calls: [] as { parts: string[]; opts: { revalidate?: number } }[] }))
vi.mock('next/cache', () => ({
  unstable_cache: (fn: () => Promise<unknown>, parts: string[], opts: { revalidate?: number }) => { h.calls.push({ parts, opts }); return fn },
}))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// Prisma 7 is not read by any of this (buildListingWhere reads it only for a typed query, which a journey never has).
vi.mock('@/lib/db', () => ({ db: {} }))
const scoped = (w: object) => ({ AND: [w, { sellerId: { notIn: ['desk'] } }, { categoryId: { not: 'teachers' } }] })
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object) => scoped(w) }))

const { stockCacheKey, probeStock, probeStockCached, STOCK_CACHE_SECONDS } = await import('./rental-journey-stock')
const { NEARBY_DISTRICTS, adjacentKinds, confirmedBudget, freshCutoffs, journeySearch } = await import('./rental-journey')
type JourneyState = import('./rental-journey').JourneyState
const { buildListingWhere } = await import('./saved-search-where')
const { provinceWhere } = await import('./province-match')

const { pool } = await pg8()
let reads = 0
pool.on('acquire', () => { reads++ })

beforeEach(() => { h.calls.length = 0; reads = 0 })

describe('rental journey stock cache', () => {
  it('one key per normalized state: same pick, same key; nearby order and duplicates do not matter', () => {
    const a = stockCacheKey({ district: 'd1', kind: 'br1', budget: 9_500_000 }, ['d3', 'binh-thanh', 'd3'])
    expect(a).toBe(stockCacheKey({ district: 'd1', kind: 'br1', budget: 9_500_000 }, ['binh-thanh', 'd3']))
    expect(a).not.toBe(stockCacheKey({ district: 'd1', kind: 'br1', budget: 9_600_000 }, ['binh-thanh', 'd3']))
    expect(a).not.toBe(stockCacheKey({ district: 'd1', kind: 'br2', budget: 9_500_000 }, ['binh-thanh', 'd3']))
    expect(stockCacheKey({ district: 'd1', kind: null, budget: null }, null)).not.toBe(stockCacheKey({ district: 'd1', kind: null, budget: null }, []))
    expect(stockCacheKey({ district: null, kind: null, budget: null }, null)).toBe(stockCacheKey({ district: null, kind: null, budget: null }, null))
  })
  it('free-form budgets are bounded: the budget is a 100,000 step (confirmedBudget), and an out-of-range or off-step one is never probed', async () => {
    expect(confirmedBudget(12_049_999)).toBe(12_000_000)
    expect(confirmedBudget(12_050_000)).toBe(12_100_000)
    expect(confirmedBudget(900_000)).toBeNull()
    expect(confirmedBudget(500_000_001)).toBeNull()
    await expect(probeStockCached({ district: 'd1', kind: 'br1', budget: 900_000 }, null)).rejects.toThrow()
    await expect(probeStockCached({ district: 'd1', kind: 'br1', budget: 12_034_567 }, null)).rejects.toThrow() // not a step the UI produces
    expect(h.calls).toHaveLength(0)
    await probeStockCached({ district: 'atlantis', kind: 'br1', budget: 12_000_000 }, null)
    expect(h.calls).toHaveLength(1)
    expect(reads).toBe(0) // an unknown district is never counted (it would read as the whole city)
  })
  it('caches for about a minute under that key, and runs the probe through the callback', async () => {
    await probeStockCached({ district: 'atlantis', kind: 'br1', budget: null }, null) // unknown district: no query, still a probe
    expect(h.calls).toHaveLength(1)
    expect(h.calls[0].opts.revalidate).toBe(STOCK_CACHE_SECONDS)
    expect(STOCK_CACHE_SECONDS).toBe(60)
    expect(h.calls[0].parts[1]).toBe(stockCacheKey({ district: 'atlantis', kind: 'br1', budget: null }, null))
  })
  it('the rent-check page skips the probe for crawlers with the repo bot detection (source check)', () => {
    const src = readFileSync(join(__dirname, '../app/[lang]/hcmc-rent-check/page.tsx'), 'utf8')
    expect(src).toContain("import { isBotRequest } from '@/lib/bot-ua'")
    expect(src).toMatch(/!isBotRequest\(\{ headers: await headers\(\) \}\) \? await probeStockCached/)
  })
})

// ── The counts, on the database ──────────────────────────────────────────────────────────────────────────────────────
const NOW = Date.parse('2026-12-20T05:00:00.000Z')
const DAY = 86_400_000
const HONEYCOMB = 'honeycomb-import-seller-0001' // a 30-day source (apartment-freshness.ts WINDOW_DAYS_BY_SELLER)

describe('probeStock — what is on offer now', () => {
  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    await db7.category.createMany({ data: ['rentals', 'teachers'].map((id) => ({ id, name: id, nameVi: id, slug: id, icon: 'i', color: 'c' })) })
    await db7.seller.createMany({ data: ['own', 'imp', HONEYCOMB, 'desk'].map((id) => ({ id, name: id })) })
    let n = 0
    const row = (district: string, price: number, attributes: string | null, over: Record<string, unknown> = {}) => ({
      id: `R${String(++n).padStart(2, '0')}`, sellerId: 'own', categoryId: 'rentals', subcategorySlug: 'apartment-rental', status: 'active',
      verified: true, title: 't', description: 'd', price, location: `${district}, Hồ Chí Minh`, city: 'Ho Chi Minh', images: '[]',
      district, attributes, postedAt: new Date(NOW - DAY), ...over,
    })
    const br1 = '{"bedrooms":"1"}'
    await db7.listing.createMany({
      data: [
        // d1, one bedroom, within 10M and fresh: the exact matches (the importer's, inside its window, too).
        row('Quận 1', 9_000_000, br1), row('Quận 1', 10_000_000, br1), row('Quận 1', 7_500_000, br1),
        row('Quận 1', 8_000_000, br1, { sellerId: 'imp', affiliateUrl: 'https://imp.test/1', postedAt: new Date(NOW - 3 * DAY) }),
        row('Quận 1', 8_000_000, br1, { sellerId: HONEYCOMB, affiliateUrl: 'https://hc.test/1', postedAt: new Date(NOW - 20 * DAY) }),
        // …and one decoy per predicate, each priced UNDER the cheapest match, so it would also move `cheapest`.
        row('Quận 1', 5_000_000, br1, { sellerId: 'imp', affiliateUrl: 'https://imp.test/2', postedAt: new Date(NOW - 10 * DAY) }), // stale import
        row('Quận 1', 5_000_000, br1, { sellerId: HONEYCOMB, affiliateUrl: 'https://hc.test/2', postedAt: new Date(NOW - 40 * DAY) }), // stale, 30-day source
        row('Quận 1', 5_000_000, br1, { verified: false }), row('Quận 1', 5_000_000, br1, { status: 'sold' }),
        row('Quận 1', 5_000_000, br1, { sellerId: 'desk' }), row('Quận 1', 5_000_000, br1, { categoryId: 'teachers' }),
        row('Quận 1', 5_000_000, br1, { subcategorySlug: 'room-rental' }),
        row('Quận 1', 5_000_000, br1, { city: 'Hà Nội', location: 'Hoàn Kiếm' }), // another province
        row('Quận 10', 5_000_000, br1, { location: 'Quận 10' }), // a longer district name
        row('Quận 1', 10_100_000, br1), // over budget: not exact, but the cheapest-without-budget sees it (it is not the cheapest)
        // d1 apartments that name no bedroom count (the note), and ones that do (other kinds).
        row('Quận 1', 6_000_000, null), row('Quận 1', 6_500_000, '{"furnished":"yes"}'), row('Quận 1', 6_000_000, '{"aptType":"studio"}'),
        row('Quận 1', 6_000_000, '{"bedrooms":"2"}'), row('Quận 1', 12_000_000, null), // over budget: not in the note
        // The neighbours (NEARBY_DISTRICTS.d1: d3, d4, phu-nhuan, binh-thanh): 2, 0, 3, 1 one-bedroom matches.
        row('Quận 3', 9_000_000, br1), row('Quận 3', 9_000_000, br1), row('Quận 3', 11_000_000, br1),
        row('Phú Nhuận', 9_000_000, br1), row('Phú Nhuận', 9_000_000, br1), row('Phú Nhuận', 9_000_000, br1),
        row('Bình Thạnh', 9_000_000, br1), row('Bình Thạnh', 9_000_000, '{"bedrooms":"2"}'),
      ],
    })
  }, 60_000) // the first pg8() of the file starts the database
  afterAll(async () => (await pg8()).close())

  const S: JourneyState = { district: 'd1', kind: 'br1', budget: 10_000_000 }

  it('the exact count, the cheapest without the budget, the bedroom-less note, the neighbours and the next kinds', async () => {
    expect(NEARBY_DISTRICTS.d1).toEqual(['d3', 'd4', 'phu-nhuan', 'binh-thanh'])
    expect(adjacentKinds('br1')).toEqual(['studio', 'br2'])
    expect(await probeStock(S, null, NOW)).toEqual({
      exact: 5,
      cheapest: 7_500_000,
      unknownBedrooms: 2, // the NULL attributes row counts: `NOT (NULL LIKE …)` alone would drop it
      nearby: [{ slug: 'phu-nhuan', n: 3 }, { slug: 'd3', n: 2 }, { slug: 'binh-thanh', n: 1 }],
      adjacent: [{ kind: 'studio', n: 1 }, { kind: 'br2', n: 1 }],
    })
  })

  it('no budget: no cheapest hint, and every price counts', async () => {
    const p = await probeStock({ ...S, budget: null }, ['d3'], NOW)
    expect(p.cheapest).toBeNull()
    expect(p.exact).toBe(6)
    expect(p.nearby).toEqual([{ slug: 'd3', n: 3 }])
  })

  it('nothing on offer: zeros, no cheapest, and no neighbour or kind with none', async () => {
    expect(await probeStock({ district: 'd4', kind: 'br1', budget: 10_000_000 }, ['d8'], NOW)).toEqual({ exact: 0, cheapest: null, unknownBedrooms: 0, nearby: [], adjacent: [] })
  })

  /** The original Prisma 7 reads, line for line (removed with Prisma 7). */
  async function probeStock7(state: JourneyState, nearby: string[] | null, now: number) {
    const { db7 } = await pg8()
    const freshWhere = async (st: JourneyState) => {
      const base = await buildListingWhere(journeySearch(st))
      const { defaultCutoff, longWindow } = freshCutoffs(now)
      const longIds = longWindow.flatMap((w) => w.sellers)
      const fresh = {
        OR: [
          { affiliateUrl: null },
          { AND: [{ sellerId: { notIn: longIds } }, { postedAt: { gte: defaultCutoff } }] },
          ...longWindow.map((w) => ({ AND: [{ sellerId: { in: w.sellers } }, { postedAt: { gte: w.cutoff } }] })),
        ],
      }
      return scoped({ AND: [base, provinceWhere('Ho Chi Minh'), fresh] })
    }
    const noAttribute = (key: string) => ({ OR: [{ attributes: null }, { NOT: { attributes: { contains: key } } }] })
    const countOf = async (st: JourneyState) => db7.listing.count({ where: await freshWhere(st) })
    const kind = state.kind ?? 'apartment'
    const [exact, cheapest, unknownBedrooms, near, adj] = await Promise.all([
      countOf(state),
      state.budget === null || !state.district ? null : db7.listing.aggregate({ where: await freshWhere({ ...state, budget: null }), _min: { price: true } }).then((r) => r._min.price ?? null),
      state.district && ['studio', 'br1', 'br2', 'br3plus'].includes(kind)
        ? db7.listing.count({ where: { AND: [await freshWhere({ ...state, kind: 'apartment' }), noAttribute('"bedrooms"'), noAttribute('"aptType"')] } })
        : 0,
      Promise.all((nearby ?? NEARBY_DISTRICTS[state.district ?? ''] ?? []).map(async (slug) => ({ slug, n: await countOf({ ...state, district: slug }) }))),
      Promise.all(adjacentKinds(kind).map(async (k) => ({ kind: k, n: await countOf({ ...state, kind: k }) }))),
    ])
    return { exact, cheapest, unknownBedrooms, nearby: near.filter((x) => x.n > 0).sort((a, b) => b.n - a.n), adjacent: adj.filter((x) => x.n > 0) }
  }

  it('returns what the Prisma 7 queries returned (removed with Prisma 7)', async () => {
    const states: [JourneyState, string[] | null][] = [
      [S, null], [{ ...S, budget: null }, null], [{ ...S, kind: 'studio' }, null], [{ ...S, kind: 'br2', budget: 9_000_000 }, ['binh-thanh', 'd3']],
      [{ ...S, kind: 'apartment' }, null], [{ ...S, kind: null }, null], [{ district: null, kind: 'br1', budget: 10_000_000 }, null],
      [{ district: 'phu-nhuan', kind: 'br1', budget: 10_000_000 }, null], [{ district: 'd1', kind: 'house', budget: 10_000_000 }, null],
    ]
    for (const [state, nearby] of states) expect(await probeStock(state, nearby, NOW), JSON.stringify(state)).toEqual(await probeStock7(state, nearby, NOW))
    // Not vacuous: the reference answer for the main state is the one pinned above.
    expect((await probeStock7(S, null, NOW)).exact).toBe(5)
  })
})
