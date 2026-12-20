import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

/**
 * The public offer's word on creative ads (GET /api/v1/ads/offer, MCP get_ad_offer): `creative_ads.status` is 'testing'
 * while the private test runs (src/lib/ads/creative-gate.ts, ADS_CREATIVE_OPEN unset), with one sentence saying sales open
 * after it, and 'open' with no sentence once the switch says '1'.
 *
 * The audience figures (adAudience) are read from a real Postgres (src/test/pg8.ts, docs/prisma8-move.md) through the REAL
 * feed filter (`buildFeedFilters`, marketplace edition — the one built and deployed): its edition scope and teacher
 * exclusion read the same database, as in the app (sitemap-scope.test.ts shows the pattern).
 */
const h = vi.hoisted(() => ({ db7: undefined as unknown }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true, EDITION: 'marketplace' }))
vi.mock('@/lib/visa-shop', () => ({ VISA_SHOP_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/trips/dm-thread', () => ({ TRIP_DESK_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('react', async (orig) => ({ ...(await orig<typeof import('react')>()), cache: <F,>(f: F) => f }))
vi.mock('@/lib/db', () => ({ db: h.db7 }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/log', async (orig) => ({ ...(await orig<typeof import('@/lib/log')>()), logError: vi.fn() }))

// Imported once `h.db7` is set: the feed filter's own reads go through `@/lib/db`, bound at import.
let adOffer: typeof import('./offer').adOffer
let adAudience: typeof import('./offer').adAudience
let buildFeedFilters: typeof import('@/app/api/listings/feed-query').buildFeedFilters
let logError: ReturnType<typeof vi.fn>

const DESK = '00000000-0000-4000-8000-000000000001'
// Far past the test run's own clock: adOffer() reads the audience at Date.now(), and the cache only answers a LATER `now`.
const NOW = Date.UTC(2030, 0, 1, 12)
const HOUR = 3_600_000
let n = 0
const rows = (count: number, categoryId: string, over: Record<string, unknown> = {}) =>
  Array.from({ length: count }, () => ({
    id: `L${++n}`, sellerId: 'shop', categoryId, title: 't', description: 'd', price: 1, location: 'l', city: 'c', images: '[]',
    verified: true, status: 'active', ...over,
  }))
const ad = (id: string, status: string, startsAt: Date | null, endsAt: Date | null) => ({
  id, sellerId: 'shop', bookedByKeyId: 'k', via: 'x402', status, startsAt, endsAt, amount: '1', asset: 'usdc', network: 'base', payTo: 'p',
  paymentId: `pay-${id}`, authFrom: 'a', authNonce: 'n', authValidBefore: '0', signature: 's', payloadJson: {},
})

/** The edition scope from the code alone: no hide-list or allow-list from the shell's environment. */
function noScopeEnv() {
  vi.stubEnv('HIDDEN_DESK_OWNER_EMAILS', undefined)
  vi.stubEnv('MARKETPLACE_ALLOWED_OWNER_EMAILS', undefined)
}

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  h.db7 = db7
  noScopeEnv()
  ;({ adOffer, adAudience } = await import('./offer'))
  ;({ buildFeedFilters } = await import('@/app/api/listings/feed-query'))
  logError = vi.mocked((await import('@/lib/log')).logError) as unknown as ReturnType<typeof vi.fn>
  await db7.profile.create({ data: { id: DESK, email: 'visa@desk.test' } })
  await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Visa desk', ownerId: DESK }] })
  await db7.category.createMany({
    data: ['electronics', 'vehicles', 'fashion', 'teachers'].map((slug) => ({ id: `cat-${slug}`, name: slug, nameVi: slug, slug, icon: 'i', color: 'c' })),
  })
  await db7.listing.createMany({
    data: [
      ...rows(3, 'cat-electronics'),
      ...rows(1, 'cat-vehicles'),
      ...rows(4, 'cat-electronics', { sellerId: 'desk' }), // the desk's: out of the edition
      ...rows(2, 'cat-teachers'), // teacher rows: not on the public feed
      ...rows(2, 'cat-fashion', { status: 'sold' }),
      ...rows(2, 'cat-fashion', { verified: false }),
      ...rows(1, 'cat-vehicles', { status: 'hidden' }),
    ],
  })
  const now = new Date(NOW)
  await db7.listingAd.createMany({
    data: [
      ad('running', 'active', new Date(NOW - HOUR), new Date(NOW + HOUR)),
      ad('running-2', 'active', now, new Date(NOW + 1)), // starts exactly now: running
      ad('ended', 'active', new Date(NOW - 2 * HOUR), now), // ends exactly now: not running
      ad('later', 'active', new Date(NOW + HOUR), new Date(NOW + 2 * HOUR)),
      ad('pending', 'pending', new Date(NOW - HOUR), new Date(NOW + HOUR)),
      ad('no-end', 'active', new Date(NOW - HOUR), null),
      ad('no-start', 'active', null, new Date(NOW + HOUR)),
    ],
  })
}, 60_000)
afterAll(async () => {
  vi.unstubAllEnvs()
  await (await pg8()).close()
})
afterEach(() => { vi.unstubAllEnvs(); noScopeEnv() })

describe('adOffer — creative_ads.status', () => {
  it('unset (the private test): "testing", and one sentence that says sales open after the test', async () => {
    vi.stubEnv('ADS_CREATIVE_OPEN', '')
    const { creative_ads } = await adOffer(null)
    expect(creative_ads.status).toBe('testing')
    expect(creative_ads.note).toMatch(/private test.*sales open.*after/)
    expect(creative_ads.note!.split(/[.!?](\s|$)/).filter((x) => x && x.trim()).length).toBe(1)
    // Not on sale at all here (no payment config): the sentence must not say listing ads are.
    expect(creative_ads.note).not.toMatch(/listing/)
  })

  it('ADS_CREATIVE_OPEN=1: "open", no sentence', async () => {
    vi.stubEnv('ADS_CREATIVE_OPEN', '1')
    const { creative_ads } = await adOffer(null)
    expect(creative_ads).toMatchObject({ status: 'open', note: null })
  })
})

/** The ORIGINAL Prisma 7 reads (before the port) at `now`, over the same real feed filter. */
async function original7(now: number) {
  const { db7: db } = await pg8()
  const { where } = await buildFeedFilters(new URLSearchParams())
  const [groups, cats, running] = await Promise.all([
    db.listing.groupBy({ by: ['categoryId'], where, _count: { _all: true } }),
    db.category.findMany({ select: { id: true, slug: true } }),
    db.listingAd.count({ where: { status: 'active', startsAt: { lte: new Date(now) }, endsAt: { gt: new Date(now) } } }),
  ])
  const slug = new Map(cats.map((c) => [c.id, c.slug]))
  const by = groups.map((g) => ({ category: slug.get(g.categoryId) ?? g.categoryId, listings: g._count._all })).sort((a, b) => b.listings - a.listings)
  return { public_listings: by.reduce((k, c) => k + c.listings, 0), by_category: by, running_ads: running }
}

// ⚠️ The figures are cached for an hour per process, and the cache answers any `now` before its own hour is up — so the
// calls below run in time order, each at least an hour after the one before (the tests run in file order).
describe('adAudience — live listings per category on the public feed, and the ads running now', () => {
  it('counts what the public feed shows (edition scope, no teachers, live only), by category slug, largest first; the ads running at `now` — as Prisma 7 read them', async () => {
    const steps: [number, number][] = [
      [NOW - 3 * HOUR, 0], // before every ad
      [NOW - 1.5 * HOUR, 1], // 'ended' is running
      [NOW, 2], // 'running', and 'running-2' (starts exactly now); 'ended' ends exactly now: not
      [NOW + HOUR, 1], // 'running' ended exactly now; 'later' started
      [NOW + 3 * HOUR, 0],
    ]
    for (const [t, running] of steps) {
      const got = await adAudience(t)
      expect(got, new Date(t).toISOString()).toEqual({ public_listings: 4, by_category: [{ category: 'electronics', listings: 3 }, { category: 'vehicles', listings: 1 }], running_ads: running })
      expect(got).toEqual(await original7(t))
    }
  })

  it('is cached for an hour: a later call inside it answers the same figures without reading', async () => {
    const { db7 } = await pg8()
    const t = NOW + 10 * HOUR
    const first = await adAudience(t)
    await db7.listing.createMany({ data: rows(5, 'cat-fashion') })
    expect(await adAudience(t + HOUR - 1)).toEqual(first)
    const after = await adAudience(t + HOUR)
    expect(after.by_category[0]).toEqual({ category: 'fashion', listings: 5 })
    expect(after).toEqual(await original7(t + HOUR))
    await db7.listing.deleteMany({ where: { categoryId: 'cat-fashion', status: 'active', verified: true } })
  })

  it('fail-soft: with no ListingAd table (before scripts/listing-ad-ddl.mjs) the running count is 0 and logged; the listings still count', async () => {
    const { pool } = await pg8()
    logError.mockClear()
    await pool.query('ALTER TABLE "ListingAd" RENAME TO "ListingAd_away"')
    try {
      const got = await adAudience(NOW + 20 * HOUR)
      expect(got).toEqual({ public_listings: 4, by_category: [{ category: 'electronics', listings: 3 }, { category: 'vehicles', listings: 1 }], running_ads: 0 })
      expect(logError).toHaveBeenCalledWith(expect.anything(), { op: 'ads.audience' })
    } finally {
      await pool.query('ALTER TABLE "ListingAd_away" RENAME TO "ListingAd"')
    }
  })
})
