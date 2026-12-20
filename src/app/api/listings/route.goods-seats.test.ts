import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * ⛔ C7 — THE HOME FEED'S GOODS SEATS, END TO END: the home page's server render (the real
 * `(home)/page.tsx`) and `GET /api/listings` (the real route) over ONE in-memory catalogue, with the real
 * feed-window.ts and feed-diversity.ts between them. What it proves:
 *   · the server-rendered twelve carry at least two goods in the first four and four in the first twelve;
 *   · the explorer's page 1 from the API is those same twelve, in the same order (no hydration reshuffle);
 *   · page 2 onwards never repeats a server-rendered card and, walked to the end, serves every listing
 *     exactly once — also when the goods had to be fetched into the window (the head runs past sixty);
 *   · a request with any filter is the plain seller deal, unchanged.
 * Nothing reaches a database: `db.listing` is a small evaluator over the rows below, implementing exactly
 * the predicate shapes the window and the route build (AND / OR / equality / in / notIn, with SQL's
 * NULL-in-NOT-IN behaviour, and the category relation).
 */

type Row = {
  id: string
  sellerId: string
  rankScore: number
  listingType: string
  condition: string | null
  category: { slug: string }
  subcategorySlug: string | null
  verified: boolean
  status: string
  price: number
  /** A partner link (in-app-listing.ts): set = its button leads to the partner's or source site. Absent reads as null. */
  affiliateUrl?: string | null
}

const h = vi.hoisted(() => ({ rows: [] as unknown[], trending: [] as { id: string }[], slimTrending: null as string[] | null }))

/** Does `row` satisfy a Prisma-shaped `where`? Throws on a shape it does not implement, so a test cannot pass by ignoring a clause. */
function matches(row: Record<string, unknown>, where: unknown): boolean {
  if (!where || typeof where !== 'object') return true
  return Object.entries(where as Record<string, unknown>).every(([key, cond]) => {
    if (key === 'AND') return (cond as unknown[]).every((w) => matches(row, w))
    if (key === 'OR') return (cond as unknown[]).some((w) => matches(row, w))
    const value = row[key]
    if (cond === null) return value === null || value === undefined
    if (typeof cond !== 'object') return value === cond
    if (value && typeof value === 'object') return matches(value as Record<string, unknown>, cond) // a relation
    const f = cond as { in?: unknown[]; notIn?: unknown[] }
    // SQL: NULL IN (…) and NULL NOT IN (…) are both NULL — false.
    if (f.in) return value != null && f.in.includes(value)
    if (f.notIn) return value != null && !f.notIn.includes(value)
    throw new Error(`the test evaluator does not implement ${key}: ${JSON.stringify(cond)}`)
  })
}

function sorted(rows: Row[], orderBy: Record<string, 'asc' | 'desc'>[] = []): Row[] {
  const keys = orderBy.flatMap((o) => Object.entries(o)) as [keyof Row, 'asc' | 'desc'][]
  return [...rows].sort((a, b) => {
    for (const [k, dir] of keys) {
      if (a[k] === b[k]) continue
      const c = (a[k] as number | string) < (b[k] as number | string) ? -1 : 1
      return dir === 'desc' ? -c : c
    }
    return 0
  })
}

// ⛔ A REAL POSTGRES (src/test/pg8.ts) SINCE THE PRISMA 8 MOVE (docs/prisma8-move.md, feed engine review 2): the engine reads
// through Prisma 8, the route's other reads through Prisma 7 — both on the rows `load` writes. (It was an in-memory evaluator
// of Prisma 7 call shapes; the engine no longer makes those calls.)
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/db', async () => ({ db: (await (await import('@/test/pg8')).pg8()).db7 }))

/** The unfiltered feed's predicate, as buildFeedFilters builds it (verified + active). */
const BASE = { AND: [{ verified: true }, { status: 'active' }] }
vi.mock('./feed-query', () => {
  const filters = async (p: URLSearchParams) => ({
    histogram: false, where: BASE, andFilters: BASE.AND, pgTextFilter: null, subcategoryFilter: null, saleScopeFromWords: false,
    offset: Number(p.get('offset') ?? 0), limit: Number(p.get('limit') ?? 24), sort: p.get('sort') || 'newest',
    q: undefined, inferredDistrict: null, category: undefined, featuredOnly: false, looseMatch: false, priorityCategory: undefined,
    priceMin: NaN, priceMax: NaN,
  })
  return {
    idsFastPath: async () => null,
    buildFeedFilters: filters,
    resolveFeedFilters: filters,
    buildFeedOrderBy: () => [{ rankScore: 'desc' }, { id: 'desc' }],
    getSubcategoryCounts: async () => [],
    // Counts what it is asked to count — the home feed's `total` is the in-app count (feed-payload.ts `feedWhere`).
    countListingsCached: async (w: unknown) => (h.rows as Row[]).filter((r) => matches(r as unknown as Record<string, unknown>, w)).length,
  }
})
// The licensing scope, as the real one composes it — every read must carry it.
vi.mock('@/lib/edition-scope', () => ({
  DeskResolutionError: class extends Error {},
  scopedListingWhere: async (w: unknown) => ({ AND: [w, { sellerId: { notIn: ['desk'] } }] }),
}))
vi.mock('@/lib/serialize', () => ({
  serializeListingCard: (r: unknown) => r,
  // `affiliateUrl` too: the partner-link claims below read it off the served rows (the in-memory store returned whole rows).
  LISTING_CARD_SELECT: { id: true, sellerId: true, subcategorySlug: true, listingType: true, condition: true, price: true, affiliateUrl: true, category: { select: { slug: true } } },
}))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: unknown[]) => l }))
vi.mock('@/lib/client-ip', () => ({}))
vi.mock('@/lib/phone', () => ({}))
vi.mock('@/lib/publish-guard', () => ({ PublishBlockedError: class extends Error {} }))
vi.mock('@/lib/handle', () => ({}))
vi.mock('@/lib/admin', () => ({}))
vi.mock('@/lib/enforcement', () => ({}))
vi.mock('@/lib/ratelimit', () => ({}))
vi.mock('@/lib/core/listings', () => ({}))
vi.mock('@/lib/facet-counts', () => ({
  computeFacetCounts: async () => ({}),
  subcategoryDimension: () => ({}),
  subcategoryDropPlan: () => null,
  releasedParams: () => new URLSearchParams(),
}))
vi.mock('./semantic-rank', () => ({ semanticRank: async () => ({ semanticListings: null, semanticTotal: 0 }) }))
vi.mock('./keyword-rank', () => ({ keywordRank: async () => ({ keywordListings: null }) }))
vi.mock('@/lib/spell-correct', () => ({ correctQuery: async () => null }))
vi.mock('./resolve-seller', () => ({}))
vi.mock('@/lib/publish-funnel', () => ({}))
// The home page's other inputs — none of them touch the feed.
vi.mock('@/lib/categories', () => ({ getCategoriesByDemand: async () => [] }))
vi.mock('@/lib/core/business-rail', () => ({ topBusinessListings: async () => [] }))
vi.mock('@/lib/core/trending-rail', () => ({ HOME_TRENDING_TAKE: 12, trendingRailListings: async (o: { excludeIds: Promise<string[]> }) => { await o.excludeIds; return h.trending } }))
vi.mock('@/components/marketplace/listings-explorer', () => ({ ListingsExplorer: () => null }))
// The real slimHomeRails, watched: the Trending it is handed must be the sliced twelve (the claims below it read that array).
vi.mock('@/lib/home-lanes', async (orig) => {
  const real = await orig<typeof import('@/lib/home-lanes')>()
  return { ...real, slimHomeRails: ((args: Parameters<typeof real.slimHomeRails>[0]) => { h.slimTrending = args.trending.map((c) => c.id); return real.slimHomeRails(args) }) as typeof real.slimHomeRails }
})
vi.mock('@/app/[lang]/(home)/home-metadata', () => ({ homeMetadata: () => ({}), homeWebPageJsonLd: () => ({ '@type': 'WebPage' }), homeWebPageId: () => 'https://eno.vn/#webpage' }))

import { NextRequest } from 'next/server'
import { GET } from './route'
import Home from '@/app/[lang]/(home)/page'
import { __resetFeedWindowCache } from '@/lib/feed-window'
import { SHARED_SEAT_SELLERS, isSecondHandGoods } from '@/lib/feed-diversity'
import { JOB_SELLER_IDS } from '@/lib/job-listing'
import { pg8 } from '@/test/pg8'

/**
 * Writes the catalogue to the harness database — and one HIDDEN-DESK row ranked above everything (the scope's `notIn:
 * ['desk']` above), which no page may ever serve: every "exactly once" walk below counts `h.rows`, which leaves it out.
 */
async function load(rows: Row[]) {
  h.rows = rows
  const { db7, reset } = await pg8()
  await reset()
  const DESK: Row = { id: 'desk-00', sellerId: 'desk', rankScore: 9, listingType: 'rent', condition: null, category: { slug: 'rentals' }, subcategorySlug: null, verified: true, status: 'active', price: 1 }
  const all = [...rows, DESK]
  const cat = new Map<string, string>()
  for (const slug of new Set(all.map((r) => r.category.slug))) cat.set(slug, (await db7.category.create({ data: { name: slug, nameVi: slug, slug, icon: 'i', color: 'c' } })).id)
  await db7.seller.createMany({ data: [...new Set(all.map((r) => r.sellerId))].map((id) => ({ id, name: id })) })
  await db7.listing.createMany({
    data: all.map((r) => ({
      id: r.id, sellerId: r.sellerId, rankScore: r.rankScore, listingType: r.listingType, condition: r.condition, categoryId: cat.get(r.category.slug)!,
      subcategorySlug: r.subcategorySlug, verified: r.verified, status: r.status, price: r.price, affiliateUrl: r.affiliateUrl ?? null,
      title: r.id, description: 'd', location: 'l', city: 'c', images: '[]',
    })),
  })
}

/** The vehicle import's storefronts, as the seats read them (feed-diversity.test.ts holds them equal to the importer's). */
const VEHICLE_SELLER_IDS = SHARED_SEAT_SELLERS['vehicle-rentals']

/** `n` rows of one seller, its best at `best`, each next one a hair lower (so rank order is total). */
function stock(sellerId: string, n: number, best: number, kind: { listingType: string; slug: string; sub?: string | null; price?: number; condition?: string | null }): Row[] {
  return Array.from({ length: n }, (_, i) => ({
    id: `${sellerId}-${String(i).padStart(2, '0')}`, sellerId, rankScore: best - i / 10_000,
    listingType: kind.listingType, condition: kind.condition ?? null, category: { slug: kind.slug }, subcategorySlug: kind.sub ?? null,
    verified: true, status: 'active', price: kind.price ?? 1_000_000,
  }))
}
const RENT = { listingType: 'rent', slug: 'rentals' }
const SELL = (slug = 'electronics', condition: string | null = 'used') => ({ listingType: 'sell', slug, condition })

/**
 * PRODUCTION'S SHAPE ON 2026-10-05 (read-only): the importers and the shared catalogues out-rank every goods
 * shop, so the seller deal puts the first goods card ninth or later. VinWonders' tickets are `sell` rows in
 * tickets-travel — for sale and NOT goods, which is what keeps them out of the seats.
 */
function productionShape(): Row[] {
  return [
    ...stock('bds', 30, 0.551, RENT),
    ...JOB_SELLER_IDS.slice(0, 4).flatMap((s) => stock(s, 3, 0.55, { listingType: 'job', slug: 'jobs', price: 0 })),
    ...VEHICLE_SELLER_IDS.slice(0, 3).flatMap((s) => stock(s, 8, 0.53, { ...RENT, sub: 'motorbike-rental' })),
    ...['mobifone', 'viettel'].flatMap((s) => stock(s, 5, 0.508, { listingType: 'service', slug: 'services', sub: 'esim' })),
    ...stock('nhatot', 20, 0.5019, RENT),
    ...stock('muaban', 20, 0.5005, RENT),
    ...stock('rever', 10, 0.4892, RENT),
    ...stock('honeycomb', 10, 0.4756, RENT),
    ...stock('vinwonders', 5, 0.47, { listingType: 'sell', slug: 'tickets-travel' }),
    // A new-stock shop out-ranking every second-hand one: for sale, in a goods category, and still NOT a goods
    // seat — the published sentence says second-hand (isSecondHandGoods reads `condition: 'used'`).
    ...stock('newstock', 6, 0.4635, SELL('electronics', 'new')),
    ...stock('banghe', 15, 0.4629, SELL('furniture-appliances')),
    ...stock('tgs', 12, 0.4628, SELL()),
    ...stock('zshop', 10, 0.4627, SELL()),
    ...stock('tuan', 8, 0.4621, SELL()),
    ...stock('minh', 8, 0.4619, SELL()),
    ...stock('h24', 8, 0.4616, SELL()),
    ...stock('vnlaptop', 8, 0.4612, SELL()),
  ]
}

const EXPLORER = (offset: number) => `sort=newest&verified=true&limit=12&offset=${offset}&lang=en`
async function apiBody(qs: string): Promise<{ listings: Row[]; total: number }> {
  const res = await GET(new NextRequest(`https://eno.vn/api/listings?${qs}`))
  return (await res.json()) as { listings: Row[]; total: number }
}
async function apiPage(qs: string): Promise<Row[]> {
  return (await apiBody(qs)).listings
}
/** What the home page server-renders: the real page component's seed (and total) for the explorer. */
async function ssrSeed(): Promise<{ initialListings: Row[]; initialTotal: number }> {
  // The page returns the explorer inside a fragment beside its WebPage JSON-LD: read the explorer's props wherever it sits.
  type Seed = { initialListings: Row[]; initialTotal: number }
  const root = (await Home({ params: Promise.resolve({ lang: 'en' }) })) as { props: Partial<Seed> & { children?: unknown } }
  const els = [root, ...[root.props.children].flat()] as { props?: Partial<Seed> }[]
  const explorer = els.find((e) => e && typeof e === 'object' && Array.isArray(e.props?.initialListings))
  if (!explorer) throw new Error('the home page rendered no explorer seed')
  return explorer.props as Seed
}
async function ssrPage(): Promise<Row[]> {
  return (await ssrSeed()).initialListings
}
/** The explorer scrolling the API from page 2 until it runs dry. */
async function scrollFromPage2(): Promise<Row[]> {
  const out: Row[] = []
  for (let offset = 12; offset < 2000; offset += 12) {
    const page = await apiPage(EXPLORER(offset))
    if (!page.length) break
    out.push(...page)
  }
  return out
}
const ids = (rows: Row[]) => rows.map((r) => r.id)
const goodsIn = (rows: Row[], n: number) => rows.slice(0, n).filter(isSecondHandGoods).length

afterAll(async () => (await pg8()).close())
beforeEach(async () => {
  __resetFeedWindowCache()
  h.trending = []
  h.slimTrending = null
  await pg8()
}, 60_000) // the first pg8() of the file starts the database

describe('the home feed’s goods seats — server render and API agree, and pages stay exact', () => {
  it('⛔ the server-rendered twelve: two goods in the first four, four in the first twelve (the plain deal: 0 and 2)', async () => {
    await load(productionShape())
    // The same catalogue under a filter is the plain seller deal — the shape the seats correct.
    const plain = await apiPage('sort=newest&verified=true&limit=12&offset=0&district=d1')
    expect(goodsIn(plain, 4)).toBe(0)
    // 2, not 3: the new-stock shop takes a seller turn, and its rows are not second-hand goods.
    expect(goodsIn(plain, 12)).toBe(2)
    const ssr = await ssrPage()
    expect(ssr).toHaveLength(12)
    expect(goodsIn(ssr, 4)).toBe(2)
    expect(goodsIn(ssr, 12)).toBe(4)
    // Latest deadline: the feed's own first two cards stay, and the goods are four different shops.
    expect(ids(ssr).slice(0, 2)).toEqual(ids(plain).slice(0, 2))
    expect(new Set(ssr.filter(isSecondHandGoods).map((r) => r.sellerId)).size).toBe(4)
    // The tickets are for sale but not goods: no seat for them.
    expect(ssr.filter(isSecondHandGoods).some((r) => r.sellerId === 'vinwonders')).toBe(false)
    // ⛔ The new-stock shop out-ranks every second-hand shop and still takes neither goods seat: the
    // seats are cards 3-4, and both hold second-hand goods.
    expect(ssr.slice(2, 4).every(isSecondHandGoods)).toBe(true)
    expect(ssr.slice(2, 4).map((r) => r.sellerId)).not.toContain('newstock')
  })

  it('⛔ the API’s page 1 is the server-rendered twelve, card for card — no reshuffle on hydration', async () => {
    await load(productionShape())
    const ssr = await ssrPage()
    expect(ids(await apiPage(EXPLORER(0)))).toEqual(ids(ssr))
  })

  it('⛔ page 2 repeats no server-rendered card, and the scroll serves every listing exactly once', async () => {
    await load(productionShape())
    const ssr = await ssrPage()
    const page2 = await apiPage(EXPLORER(12))
    expect(page2).toHaveLength(12)
    expect(page2.filter((r) => ids(ssr).includes(r.id))).toEqual([])
    const all = [...ssr, ...(await scrollFromPage2())]
    expect(new Set(ids(all)).size).toBe(all.length)
    expect(all).toHaveLength(h.rows.length)
  })

  it('⛔ goods out of the window: fetched in, seated, and pages still exact past a head longer than sixty', async () => {
    // Fourteen rental importers now out-rank every goods shop, so the twelve-seller window holds no goods.
    await load([
      ...Array.from({ length: 14 }, (_, i) => stock(`importer${String(i).padStart(2, '0')}`, 6, 0.6 - i / 1000, RENT)).flat(),
      ...stock('banghe', 9, 0.46, SELL('furniture-appliances')),
      ...stock('tgs', 9, 0.459, SELL()),
      ...stock('zshop', 9, 0.458, SELL()),
      ...stock('tuan', 9, 0.457, SELL()),
      ...stock('minh', 9, 0.456, SELL()),
    ])
    const plain = await apiPage('sort=newest&verified=true&limit=12&offset=0&type=all&q=&district=d1')
    expect(goodsIn(plain, 12)).toBe(0)
    const ssr = await ssrPage()
    expect(ssr.flatMap((r, i) => (isSecondHandGoods(r) ? [i] : []))).toEqual([2, 3, 10, 11])
    expect(new Set(ssr.filter(isSecondHandGoods).map((r) => r.sellerId))).toEqual(new Set(['banghe', 'tgs', 'zshop', 'tuan']))
    expect(ids(await apiPage(EXPLORER(0)))).toEqual(ids(ssr))
    const all = [...ssr, ...(await scrollFromPage2())]
    expect(new Set(ids(all)).size).toBe(all.length)
    expect(all).toHaveLength(h.rows.length)
  })

  it('⛔ not enough goods: the one goods listing takes card 3, everything else fills normally, pages exact', async () => {
    await load([...productionShape().filter((r) => !isSecondHandGoods(r)), ...stock('solo', 1, 0.2, SELL('baby-kids'))])
    const ssr = await ssrPage()
    expect(ssr.flatMap((r, i) => (isSecondHandGoods(r) ? [i] : []))).toEqual([2])
    expect(ids(await apiPage(EXPLORER(0)))).toEqual(ids(ssr))
    const all = [...ssr, ...(await scrollFromPage2())]
    expect(new Set(ids(all)).size).toBe(all.length)
    expect(all).toHaveLength(h.rows.length)
  })

  it('no goods at all: the home feed is exactly the plain seller deal', async () => {
    await load(productionShape().filter((r) => !isSecondHandGoods(r)))
    const plain = await apiPage('sort=newest&verified=true&limit=12&offset=0&district=d1')
    expect(ids(await ssrPage())).toEqual(ids(plain))
  })
})

/**
 * ⛔ THE HOME FEED CARRIES ONLY LISTINGS DEALT ON eno (owner, 2026-10-28 — in-app-listing.ts). The same end-to-end walk
 * with production's partner-link catalogues marked: the importers, the job boards, vehicle hire, the eSIM carriers and
 * the tickets carry `affiliateUrl`. The server render and the explorer's API pages must leave every one of them out AND
 * still agree card for card, `total` must count what the scroll serves (or the explorer stops early or never stops), and
 * any filtered request must keep them — they stay in their category and in search.
 */
describe('the home feed shows only in-app listings — server render and API agree, and pages stay exact', () => {
  const LINKED = new Set([
    'bds', 'nhatot', 'muaban', 'rever', 'honeycomb', 'vinwonders', 'mobifone', 'viettel',
    ...JOB_SELLER_IDS.slice(0, 4), ...VEHICLE_SELLER_IDS.slice(0, 3),
  ])
  const linkedShape = (): Row[] => productionShape().map((r) => ({ ...r, affiliateUrl: LINKED.has(r.sellerId) ? `https://partner.example/${r.id}` : null }))
  const inApp = (rows: Row[]) => rows.filter((r) => !r.affiliateUrl)

  it('⛔ no partner-link card in the server-rendered twelve or the API’s page 1 — the same twelve, goods seats intact', async () => {
    await load(linkedShape())
    const ssr = await ssrPage()
    expect(ssr).toHaveLength(12)
    expect(ssr.filter((r) => r.affiliateUrl)).toEqual([])
    expect(ids(await apiPage(EXPLORER(0)))).toEqual(ids(ssr))
    // "At least": with the partner catalogues gone, the goods shops lead the deal on their own.
    expect(goodsIn(ssr, 4)).toBeGreaterThanOrEqual(2)
    expect(goodsIn(ssr, 12)).toBeGreaterThanOrEqual(4)
  })

  it('⛔ the scroll serves every in-app listing exactly once and none with a link; both totals count exactly those', async () => {
    await load(linkedShape())
    const seed = await ssrSeed()
    const expected = inApp(h.rows as Row[]).length
    expect(expected).toBeLessThan(h.rows.length)
    expect(seed.initialTotal).toBe(expected)
    expect((await apiBody(EXPLORER(12))).total).toBe(expected)
    const all = [...seed.initialListings, ...(await scrollFromPage2())]
    expect(new Set(ids(all)).size).toBe(all.length)
    expect(all.filter((r) => r.affiliateUrl)).toEqual([])
    expect(all).toHaveLength(expected)
  })

  it.each([
    ['an area', 'district=d1'],
    ['a category', 'category=rentals'],
    ['words', 'q=scooter'],
    ['another order', 'sort=price-low'],
    // A storefront's own feed (the explorer's seller-scoped request): a partner's shop shows its listings there.
    ['a storefront', 'seller=vinwonders'],
  ])('a request with %s keeps the partner-link listings (they stay in categories and search)', async (_name, qs) => {
    await load(linkedShape())
    const body = await apiBody(`verified=true&limit=100&offset=0&${qs}`)
    expect(body.listings.some((r) => r.affiliateUrl)).toBe(true)
    expect(body.total).toBe(h.rows.length)
  })

  it('an empty link counts as none, as the serializer’s `isPartnerBooking` reads it', async () => {
    await load(linkedShape().map((r) => (r.sellerId === 'bds' ? { ...r, affiliateUrl: '' } : r)))
    expect((await ssrSeed()).initialTotal).toBe(inApp(h.rows as Row[]).length)
    expect((await apiBody(EXPLORER(0))).total).toBe(inApp(h.rows as Row[]).length)
  })
})

describe('the home page draws only the first HOME_TRENDING_TAKE (12) Trending cards (owner 2026-11-19, "slightly fewer")', () => {
  it('⛔ sliced where the rail is read, so slimHomeRails and initialTrending see the same twelve, in order', async () => {
    await load(productionShape())
    h.trending = Array.from({ length: 16 }, (_, i) => ({ id: `trend-${i}` }))
    const root = (await Home({ params: Promise.resolve({ lang: 'en' }) })) as { props: { children?: unknown } }
    const els = [root, ...[root.props.children].flat()] as { props?: { initialTrending?: { id: string }[] } }[]
    const explorer = els.find((e) => e && typeof e === 'object' && Array.isArray(e.props?.initialTrending))
    const twelve = Array.from({ length: 12 }, (_, i) => `trend-${i}`)
    expect(explorer?.props?.initialTrending?.map((c) => c.id)).toEqual(twelve)
    expect(h.slimTrending).toEqual(twelve)
  })
})
