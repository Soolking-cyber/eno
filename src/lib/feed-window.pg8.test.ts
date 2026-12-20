import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

/**
 * ⛔ THE FEED ENGINE ON A REAL POSTGRES (docs/prisma8-move.md, "The feed engine", plan v2 + review 2): the Prisma 8 engine
 * (feed-window.ts) against the Prisma 7 engine it replaced (src/test/feed-window7.ts, frozen) on the SAME rows, through the
 * REAL edition scope (its seller and category lookups on Prisma 7, as in the app). Every shape must give the same ids in
 * the same order and the same serialized cards — which is what catches a column missing from the engine's deciding read
 * (the mocked suite, feed-window.test.ts, returns whole rows and cannot). Every shape also seeds the hidden visa desk and
 * teacher profiles ranked ABOVE everything, and asserts neither appears where it must not.
 */
const h = vi.hoisted(() => {
  delete process.env.HIDDEN_DESK_OWNER_EMAILS // the default union: the two desks below
  return {}
})
void h
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/db', async () => ({ db: (await (await import('@/test/pg8')).pg8()).db7 }))
// The licensed marketplace (eno.vn) — the edition whose scope hides the desks.
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true, EDITION: 'marketplace' }))
vi.mock('@/lib/visa-shop', () => ({ VISA_SHOP_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/trips/dm-thread', () => ({ TRIP_DESK_OWNER_EMAILS: ['trips@desk.test'] }))
vi.mock('react', async (orig) => ({ ...(await orig<typeof import('react')>()), cache: <F,>(f: F) => f }))

import * as e8 from './feed-window'
import * as e7 from '@/test/feed-window7'
import { scopedListingWhere } from './edition-scope'
import { inAppOnly } from './in-app-listing'
import { HOME_FEED_SEATS, SHARED_SEAT_SELLERS } from './feed-diversity'
import { JOB_SELLER_IDS } from './job-listing'
import { LISTING_CARD_SELECT, serializeListingCard } from './serialize'
import { buildFeedFilters } from '@/app/api/listings/feed-query'
import type { Prisma } from '@/generated/prisma/client'
import { districtPageRows } from './district-page-base'
import { districtScopeForSlug } from './district-slug'
import { HOME_RENTAL_SUBCATS } from './rental-homes'
import { RENTAL_PLACES } from './rental-places'
import { RENTAL_CITIES } from './rental-cities'
import { provinceWhere } from './province-match'
import { sharedSeatsFor } from './feed-diversity'

const RANK = [{ rankScore: 'desc' as const }, { id: 'desc' as const }]
const P = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`
const hash = (n: number) => n.toString(16).padStart(16, '0')
const img = (cover: number) => JSON.stringify([`https://x.test/p-h${hash(cover)}.webp`, `https://x.test/q-h${hash(cover + 9999)}.webp`])
const DESK_IDS = ['visa-desk', 'trip-desk']
const TEACHERS = ['tutor-a', 'tutor-b']
const RENTALS = { id: 'cat-rentals', slug: 'rentals' }
const DISTRICT_HOMES = ['d7home', 'bthome', 'hkhome', 'tdhome']

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.profile.createMany({ data: [{ id: P(1), email: 'visa@desk.test' }, { id: P(2), email: 'trips@desk.test' }, { id: P(3), email: 'shop@mail.test', accountType: 'business' }] })
  const cats = ['rentals', 'teachers', 'electronics', 'furniture-appliances', 'tickets-travel', 'jobs', 'vehicles', 'services']
  await db7.category.createMany({ data: cats.map((slug) => ({ id: `cat-${slug}`, name: slug, nameVi: slug, slug, icon: 'i', color: 'c' })) })
  type L = { id: string; sellerId: string; cat: string; rank: number; price?: number; type?: string; condition?: string | null; sub?: string | null; title?: string; cover?: number; status?: string; affiliateUrl?: string | null; city?: string; brand?: string; model?: string; video?: string; building?: string; location?: string; district?: string | null
    featured?: boolean; market?: string; attributes?: string; facetTokens?: string; postedAt?: Date; areaM2?: number; year?: number }
  const rows: L[] = []
  const sellers = new Map<string, string | null>()
  const add = (sellerId: string, owner: string | null, n: number, f: (i: number) => Omit<L, 'id' | 'sellerId'>) => {
    sellers.set(sellerId, owner)
    for (let i = 0; i < n; i++) rows.push({ id: `${sellerId}-${String(i).padStart(2, '0')}`, sellerId, ...f(i) })
  }
  // The desks and the teachers out-rank everything: a leak would lead the feed.
  add('visa-desk', P(1), 6, (i) => ({ cat: 'services', rank: 9 - i / 100 }))
  add('trip-desk', P(2), 6, (i) => ({ cat: 'services', rank: 9 - i / 100 }))
  for (const t of TEACHERS) add(t, null, 5, (i) => ({ cat: 'teachers', rank: 8 - i / 100, district: i < 3 ? 'Quận 7' : null }))
  // Fifteen ordinary sellers, cuid- and UUID-shaped, two of them TIED on their best rank (the group tie-break).
  for (let s = 0; s < 15; s++) {
    const id = s % 3 === 0 ? `5f0c${String(s).padStart(4, '0')}-1111-4222-8333-${String(s).padStart(12, '0')}` : `cm${String(s).padStart(3, '0')}seller${s}xyz`
    const best = s === 4 || s === 5 ? 0.9 : 1 - s / 50
    // Rows each API filter below must find: a video, a ward and a province named in `location`, rental homes.
    add(id, s === 1 ? P(3) : null, 8, (i) => ({
      cat: s % 2 ? 'rentals' : 'services', rank: best - i / 1000, price: (s * 7 + i) * 1000, cover: s * 100 + i,
      video: i === 0 ? 'https://v.test/x.mp4' : undefined, location: s === 2 ? 'thao-dien' : s === 3 ? 'ho-chi-minh' : undefined,
      sub: s % 2 && i < 4 ? 'apartment-rental' : undefined,
    }))
  }
  // A cover WALL: one partner's units, one photo and one title — and its other rows below them.
  add('wall', null, 40, (i) => (i < 30
    ? { cat: 'rentals', rank: 0.95 - i / 10_000, title: 'Duplex 20 m²', cover: 4242, building: i < 5 ? 'sunrise-city' : undefined }
    : { cat: 'rentals', rank: 0.94 - i / 10_000, title: `Home ${i}`, cover: 5000 + i }))
  // Shared seats: eSIM (a free plan), three job boards, two vehicle storefronts.
  for (const [c, n] of [['esim-fpt', 3], ['esim-mobi', 3], ['esim-local', 2]] as const) {
    add(c, null, n, (i) => ({ cat: 'tickets-travel', sub: 'esim', rank: 0.97 - i / 100, price: c === 'esim-mobi' && i === 1 ? 0 : 100_000 + i }))
  }
  for (const b of JOB_SELLER_IDS.slice(0, 3)) add(b, null, 4, (i) => ({ cat: 'jobs', rank: 0.96 - i / 100, price: i === 0 ? 0 : 9_000_000, type: 'job', title: i === 1 ? 'English teacher wanted' : undefined }))
  for (const v of SHARED_SEAT_SELLERS['vehicle-rentals']!.slice(0, 2)) add(v, null, 4, (i) => ({ cat: 'vehicles', sub: 'motorbike-rental', rank: 0.93 - i / 100, year: i === 0 ? 2019 : i === 1 ? 2012 : undefined }))
  // Second-hand goods, ranked BELOW every seller the window keeps: the goods seats must fetch them in.
  for (let g = 0; g < 5; g++) add(`goods-${g}`, null, 6, (i) => ({ cat: g % 2 ? 'furniture-appliances' : 'electronics', type: 'sell', condition: 'used', rank: 0.3 - g / 100 - i / 1000 }))
  // HOT goods: four second-hand shops ranked INSIDE the window, in Hà Nội only (every other row is in HCMC) — with them the
  // window already offers goods from four shops and the engine reads nothing more (production's usual case).
  for (let g = 0; g < 4; g++) add(`hot-${g}`, null, 8, (i) => ({ cat: 'furniture-appliances', type: 'sell', condition: 'used', rank: 0.985 - g / 1000 - i / 10_000, city: 'Hà Nội' }))
  // Phones by brand and model (`brand`, `model`, and `line` = a model of "1" or "1 …").
  add('phones', null, 4, (i) => ({ cat: 'electronics', type: 'sell', condition: 'new', rank: 0.6 - i / 1000, brand: 'apple', model: ['iphone-14', 'iphone-14', '1', '1 ben-thanh'][i],
    featured: i === 0, market: i === 1 ? 'low' : i === 2 ? 'high' : undefined }))
  // Rentals the district pages read (districtScopeForSlug): District 7 homes and a room with no subcategory, a motorbike
  // rental there (not a place: RENTAL_PLACES drops it), a "District 70" the digit guard must not count as District 7,
  // Bình Thạnh, and a district no curated slug names (Hoàn Kiếm, matched by the names the database holds).
  add('d7home', null, 7, (i) => ({
    cat: 'rentals', rank: 0.7 - i / 1000, sub: i < 4 ? 'apartment-rental' : i === 5 ? 'motorbike-rental' : null,
    district: i === 6 ? 'District 70' : 'Quận 7',
    attributes: i === 0 ? '{"bedrooms":"2"}' : i === 3 ? '{"bedrooms":"3"}' : undefined, facetTokens: i === 1 ? '|furnished:yes|' : undefined,
    areaM2: i === 2 ? 50 : i === 3 ? 120 : undefined,
  }))
  add('bthome', null, 3, (i) => ({ cat: 'rentals', rank: 0.69 - i / 1000, sub: 'house-rental', district: 'Bình Thạnh', postedAt: new Date('2020-01-01T00:00:00Z') }))
  add('hkhome', null, 3, (i) => ({ cat: 'rentals', rank: 0.68 - i / 1000, sub: 'room-rental', district: 'Hoàn Kiếm', city: 'Hà Nội' }))
  add('tdhome', null, 2, (i) => ({ cat: 'rentals', rank: 0.67 - i / 1000, sub: 'apartment-rental', district: 'Thảo Điền' }))
  // A new-stock shop in a goods category — for sale, not second-hand: never a goods seat.
  add('newstock', null, 4, (i) => ({ cat: 'electronics', type: 'sell', condition: 'new', rank: 0.35 - i / 1000 }))
  // Partner-link rows (out of the in-app home feed) and rows that are not live.
  add('linked', null, 4, (i) => ({ cat: 'services', rank: 0.99 - i / 100, affiliateUrl: i % 2 ? '' : 'https://partner.test/x' }))
  rows.push({ id: 'sold-00', sellerId: 'linked', cat: 'services', rank: 5, status: 'sold' })
  await db7.seller.createMany({ data: [...sellers].map(([id, ownerId]) => ({ id, name: id, ownerId, trustScore: id.length })) })
  await db7.listing.createMany({
    data: rows.map((r) => ({
      id: r.id, sellerId: r.sellerId, categoryId: `cat-${r.cat}`, rankScore: r.rank, price: r.price ?? 500_000, listingType: r.type ?? 'rent',
      condition: r.condition ?? null, subcategorySlug: r.sub ?? null, status: r.status ?? 'active', verified: true, title: r.title ?? `T ${r.id}`,
      searchText: (r.title ?? `T ${r.id}`).toLowerCase(), // what a text search reads (feed-query.ts)
      description: 'd', location: r.location ?? 'l', city: r.city ?? 'Hồ Chí Minh', brandSlug: r.brand ?? null, model: r.model ?? null,
      video: r.video ?? null, buildingKey: r.building ?? null, district: r.district !== undefined ? r.district : r.id.length % 2 ? 'Quận 1' : null, images: img(r.cover ?? r.id.length * 31),
      affiliateUrl: r.affiliateUrl ?? null, lat: r.rank > 0.9 ? 10.77 : null, featured: r.featured ?? false, marketPosition: r.market ?? null,
      attributes: r.attributes ?? null, facetTokens: r.facetTokens ?? null, areaM2: r.areaM2 ?? null, year: r.year ?? null,
      ...(r.postedAt ? { postedAt: r.postedAt } : {}),
    })),
  })
}, 60_000)
afterAll(async () => (await pg8()).close())
beforeEach(() => {
  e7.__resetFeedWindowCache()
  e8.__resetFeedWindowCache()
})

const ids = (rows: ReadonlyArray<{ id: string }>) => rows.map((r) => r.id)
const sellerOf = (id: string) => id.replace(/-\d\d$/, '')
const cards = (rows: readonly unknown[]) => rows.map((r) => serializeListingCard(r as never))

/** Both engines, same input: same ids, same order, same cards — and no desk row, ever. */
async function same<T extends { id: string }>(p7: () => Promise<readonly T[]>, p8: () => Promise<readonly T[]>, empty = false) {
  const [a, b] = [await p7(), await p8()]
  expect(ids(b)).toEqual(ids(a))
  expect(cards(b)).toEqual(cards(a))
  if (!empty) expect(b.length).toBeGreaterThan(0)
  for (const id of ids(b)) expect(DESK_IDS).not.toContain(sellerOf(id))
  return b
}
const noTeachers = (rows: ReadonlyArray<{ id: string }>) => { for (const id of ids(rows)) expect(TEACHERS).not.toContain(sellerOf(id)) }

describe('the Prisma 8 feed engine = the Prisma 7 one, on the same rows', () => {
  it('the home head: shared seats, goods seats, in-app only — the goods FETCHED in from below the window', async () => {
    const where = inAppOnly(await scopedListingWhere({ verified: true, status: 'active', city: 'Hồ Chí Minh' }))
    const head = await same(() => e7.diverseFeedHead(where, RANK, LISTING_CARD_SELECT, HOME_FEED_SEATS), () => e8.diverseFeedHead(where, RANK, HOME_FEED_SEATS))
    noTeachers(head)
    // The goods seats did run: goods rows were fetched in from below the window.
    expect(ids(head).some((id) => id.startsWith('goods-'))).toBe(true)
    expect(ids(head)).not.toContain('linked-00')
  })

  it('the home head when the window already offers goods from four shops: nothing more is read or appended', async () => {
    const where = inAppOnly(await scopedListingWhere({ verified: true, status: 'active' }))
    const head = await same(() => e7.diverseFeedHead(where, RANK, LISTING_CARD_SELECT, HOME_FEED_SEATS), () => e8.diverseFeedHead(where, RANK, HOME_FEED_SEATS))
    expect(ids(head).filter((id) => id.startsWith('goods-'))).toEqual([])
    expect(head).toHaveLength(60)
  })

  it('shared seats only, and the plain window', async () => {
    const where = await scopedListingWhere({ verified: true, status: 'active' })
    noTeachers(await same(() => e7.diverseFeedHead(where, RANK, LISTING_CARD_SELECT, { sharedSeats: true }), () => e8.diverseFeedHead(where, RANK, { sharedSeats: true })))
    noTeachers(await same(() => e7.diverseFeedWindow(where, RANK, LISTING_CARD_SELECT), () => e8.diverseFeedWindow(where, RANK)))
  })

  it('a cover wall: two sellers, the top-up past the repeated title', async () => {
    // Without the district pages' rentals, which would crowd the wall out of the window this case is about.
    const where = await scopedListingWhere({ verified: true, status: 'active', category: { slug: 'rentals' }, sellerId: { notIn: DISTRICT_HOMES } })
    const win = await same(() => e7.diverseFeedWindow(where, RANK, LISTING_CARD_SELECT, { sharedSeats: true }), () => e8.diverseFeedWindow(where, RANK, { sharedSeats: true }))
    expect(ids(win).some((id) => /^wall-3\d$/.test(id))).toBe(true) // the wall's other titles came in
  })

  it('/c/teachers: the teacher decision is kept; the desks are still out', async () => {
    const where = await scopedListingWhere({ verified: true, status: 'active', category: { slug: 'teachers' } }, { teachers: true })
    const win = await same(
      () => e7.diverseFeedWindow(where, RANK, LISTING_CARD_SELECT, { sharedSeats: true, teachers: true, fresh: true }),
      () => e8.diverseFeedWindow(where, RANK, { sharedSeats: true, teachers: true, fresh: true }),
    )
    expect(new Set(ids(win).map(sellerOf))).toEqual(new Set(TEACHERS))
  })

  it('an under-filled window (one category, few sellers) and a sort it cannot diversify', async () => {
    const jobs = await scopedListingWhere({ verified: true, status: 'active', category: { slug: 'jobs' } })
    await same(() => e7.diverseFeedHead(jobs, RANK, LISTING_CARD_SELECT, { sharedSeats: true }), () => e8.diverseFeedHead(jobs, RANK, { sharedSeats: true }))
    const all = await scopedListingWhere({ verified: true, status: 'active' })
    const byPrice = [{ price: 'asc' as const }, { id: 'desc' as const }]
    await same(() => e7.diverseFeedWindow(all, byPrice, LISTING_CARD_SELECT), () => e8.diverseFeedWindow(all, byPrice))
  })

  it('pages 1–4 past the head: the same rows, each once', async () => {
    const where = inAppOnly(await scopedListingWhere({ verified: true, status: 'active' }))
    const h7 = await e7.diverseFeedHead(where, RANK, LISTING_CARD_SELECT, HOME_FEED_SEATS)
    const h8 = await e8.diverseFeedHead(where, RANK, HOME_FEED_SEATS)
    const seen: string[] = []
    for (let n = 1; n <= 4; n++) {
      const page = { offset: (n - 1) * 24, limit: 24 }
      const p = await same(() => e7.feedPageAfterHead(h7, where, RANK, LISTING_CARD_SELECT, page), () => e8.feedPageAfterHead(h8, where, RANK, page))
      noTeachers(p)
      seen.push(...ids(p))
    }
    expect(new Set(seen).size).toBe(seen.length)
  })
})

/**
 * ⛔ EVERY FILTER THE API BUILDS (gate 2026-12-21): /api/listings hands the engine whatever `buildFeedFilters` made of the
 * query string, on every default-sort request — so each shape must compile and read the same rows on both engines. A
 * shape where8From7 does not cover would be a 500 where Prisma 7 answered. Includes a search that matches nothing: the
 * head is empty and the tail reads `id notIn []`.
 */
describe('the API\'s feed filters, through both engines', () => {
  const QUERIES = [
    '', 'q=Duplex', 'q=zzzz-matches-nothing', 'priceMin=100000&priceMax=900000', 'category=rentals', 'category=rentals&district=d7',
    'category=rentals&district=binh-thanh', 'district=hoan-kiem', 'category=teachers&district=d7',
    'province=ho-chi-minh', 'type=sell&condition=used', 'condition=new', 'seller=wall', 'excludeSeller=wall', 'hasVideo=1', 'featured=true',
    'deal=good', 'brand=apple', 'brand=apple&model=iphone-14', 'subcategory=esim', 'verified=true', 'category=teachers', 'ward=thao-dien',
    'building=sunrise-city', 'line=1', 'match=any&q=home', 'category=jobs&q=teacher', 'category=electronics&priceMax=600000',
    'category=rentals&homes=1', 'category=rentals&kind=places', 'category=rentals&attr_bedrooms=2', 'category=rentals&attr_furnished=yes',
    'category=rentals&attr_posted=7d', 'category=rentals&range_areaM2=30-80', 'category=vehicles&range_year=2018-',
  ]
  /** Filters the seed gives rows to: each must FIND some, or a translation that matches nothing would pass as parity. */
  const FINDS = new Set(['', 'q=Duplex', 'priceMin=100000&priceMax=900000', 'category=rentals', 'province=ho-chi-minh', 'type=sell&condition=used',
    'category=rentals&district=d7', 'category=rentals&district=binh-thanh', 'district=hoan-kiem', 'category=teachers&district=d7', 'featured=true',
    'deal=good', 'verified=true', 'category=jobs&q=teacher', 'category=electronics&priceMax=600000',
    'condition=new', 'seller=wall', 'excludeSeller=wall', 'hasVideo=1', 'brand=apple', 'brand=apple&model=iphone-14', 'subcategory=esim',
    'category=teachers', 'ward=thao-dien', 'building=sunrise-city', 'line=1', 'match=any&q=home', 'category=rentals&homes=1', 'category=rentals&kind=places',
    'category=rentals&attr_bedrooms=2', 'category=rentals&attr_furnished=yes', 'category=rentals&attr_posted=7d', 'category=rentals&range_areaM2=30-80',
    'category=vehicles&range_year=2018-'])
  /** What each filter must keep (exactly these ids) — the cases where a dropped parameter would still pass parity. */
  const EXACT: Record<string, string[]> = {
    'featured=true': ['phones-00'], 'deal=good': ['phones-01'], 'category=rentals&attr_bedrooms=2': ['d7home-00'],
    'category=rentals&attr_furnished=yes': ['d7home-01'], 'category=rentals&range_areaM2=30-80': ['d7home-02'],
  }
  it.each(QUERIES)('?%s', async (qs) => {
    const { where } = await buildFeedFilters(new URLSearchParams(qs))
    const opts = { sharedSeats: true, teachers: true } as const
    const h7 = await e7.diverseFeedHead(where, RANK, LISTING_CARD_SELECT, opts)
    const h8 = await same(async () => h7, () => e8.diverseFeedHead(where, RANK, opts), true)
    for (const page of [{ offset: 0, limit: 24 }, { offset: 48, limit: 24 }]) {
      await same(() => e7.feedPageAfterHead(h7, where, RANK, LISTING_CARD_SELECT, page, { teachers: true }), () => e8.feedPageAfterHead(h8, where, RANK, page, { teachers: true }), true)
    }
    // The filters do filter (a vacuous pass would read every row): what four of them must and must not hold.
    const heads = ids(h8)
    if (FINDS.has(qs)) expect(heads.length, qs).toBeGreaterThan(0)
    if (qs === 'q=zzzz-matches-nothing') expect(h8).toEqual([])
    if (qs === 'brand=apple&model=iphone-14') expect(heads).toEqual(['phones-00', 'phones-01']) // best rank first
    if (qs === 'line=1') expect(new Set(heads)).toEqual(new Set(['phones-02', 'phones-03']))
    if (qs === 'category=rentals&district=d7') expect(heads.includes('d7home-00') && !heads.includes('d7home-06')).toBe(true)
    if (EXACT[qs]) expect(heads).toEqual(EXACT[qs])
    if (qs === 'category=rentals&kind=places') expect(heads.includes('d7home-04') && !heads.includes('d7home-05')).toBe(true)
    if (qs === 'category=rentals&attr_posted=7d') expect(heads.length > 0 && !heads.some((id) => id.startsWith('bthome-'))).toBe(true)
    if (qs === 'category=vehicles&range_year=2018-') expect(heads.length === 2 && heads.every((id) => id.endsWith('-00'))).toBe(true) // each storefront's 2019 row
    if (qs === 'hasVideo=1') expect(heads.every((id) => id.endsWith('-00'))).toBe(true)
    if (qs === 'condition=new') expect(heads.every((id) => /^(phones|newstock)-/.test(id))).toBe(true)
    if (qs === 'district=hoan-kiem') expect(new Set(heads.map(sellerOf))).toEqual(new Set(['hkhome']))
    if (qs === 'category=jobs&q=teacher') expect(heads.every((id) => id.endsWith('-01'))).toBe(true)
    if (qs === 'q=Duplex') expect(heads.length > 0 && heads.every((id) => id.startsWith('wall-'))).toBe(true)
    if (qs === 'seller=wall') expect(heads.length > 0 && heads.every((id) => id.startsWith('wall-'))).toBe(true)
    if (qs === 'excludeSeller=wall') expect(heads.length > 0 && !heads.some((id) => id.startsWith('wall-'))).toBe(true)
    if (qs === 'category=teachers') expect(new Set(heads.map(sellerOf))).toEqual(new Set(TEACHERS))
  })

  /**
   * ⛔ THE CATEGORY PAGES BUILD THEIR OWN FILTERS (gate 2026-12-21): /c/<category> (rentals places-only, homes-only) and
   * /c/<category>/<district> (districtPageRows ∧ districtScopeForSlug or a city's provinceWhere, then homes-only when
   * listsHomesOnly) — `subcategorySlug: null`, `notIn`, `endsWith`, `NOT { OR }`, a database-read `in`. Built here by
   * the pages' own functions, so a shape where8From7 refused would fail this, not the page.
   */
  const PAGES: Record<string, () => Promise<Prisma.ListingWhereInput>> = {
    '/c/rentals (places)': async () => ({ AND: [districtPageRows(RENTALS)] }),
    '/c/rentals?homes=1': async () => ({ AND: [districtPageRows(RENTALS), RENTAL_PLACES, { subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] } }] }),
    '/c/rentals/d7': async () => ({ AND: [districtPageRows(RENTALS), (await districtScopeForSlug('d7'))!] }),
    '/c/rentals/d7, homes only': async () => ({ AND: [{ AND: [districtPageRows(RENTALS), (await districtScopeForSlug('d7'))!] }, { subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] } }] }),
    '/c/rentals/thu-duc': async () => ({ AND: [districtPageRows(RENTALS), (await districtScopeForSlug('thu-duc'))!] }),
    '/c/rentals/hoan-kiem (not curated)': async () => ({ AND: [districtPageRows(RENTALS), (await districtScopeForSlug('hoan-kiem'))!] }),
    '/c/rentals/ho-chi-minh-city': async () => ({ AND: [districtPageRows(RENTALS), provinceWhere(RENTAL_CITIES[0]!.province)] }),
    '/c/teachers/d7': async () => ({ AND: [districtPageRows({ id: 'cat-teachers', slug: 'teachers' }), (await districtScopeForSlug('d7'))!] }),
  }
  it.each(Object.keys(PAGES))('%s', async (name) => {
    const where = await scopedListingWhere(await PAGES[name]!(), { teachers: true })
    const teachers = name.startsWith('/c/teachers')
    const opts = { sharedSeats: sharedSeatsFor(null, teachers ? 'teachers' : 'rentals'), teachers: true, fresh: teachers }
    const w7 = await e7.diverseFeedWindow(where, RANK, LISTING_CARD_SELECT, opts)
    const w8 = await same(async () => w7, () => e8.diverseFeedWindow(where, RANK, opts))
    for (const page of [{ offset: 24, limit: 24 }, { offset: 0, limit: 24 }]) {
      await same(() => e7.feedPageAfterHead(w7, where, RANK, LISTING_CARD_SELECT, page, { teachers: true }), () => e8.feedPageAfterHead(w8, where, RANK, page, { teachers: true }), true)
    }
    const got = ids(w8)
    if (name.includes('/d7')) expect(got).not.toContain('d7home-06') // "District 70"
    if (name.startsWith('/c/rentals')) expect(got).not.toContain('d7home-05') // a motorbike rental is not a place
    if (name.includes('homes')) expect(got).not.toContain('d7home-04') // a room with no subcategory is not a home
    if (name === '/c/rentals/d7') expect(got).toContain('d7home-04')
    if (name.includes('hoan-kiem')) expect(new Set(got.map(sellerOf))).toEqual(new Set(['hkhome']))
    if (name.includes('thu-duc')) expect(new Set(got.map(sellerOf))).toEqual(new Set(['tdhome']))
    if (teachers) expect(new Set(got)).toEqual(new Set(['tutor-a-00', 'tutor-a-01', 'tutor-a-02', 'tutor-b-00', 'tutor-b-01', 'tutor-b-02']))
  })

  it('the storefront\'s "more from others" window (`sellerId: { not }`)', async () => {
    const where = await scopedListingWhere({ verified: true, status: 'active', sellerId: { not: 'wall' } })
    const win = await same(() => e7.diverseFeedWindow(where, RANK, LISTING_CARD_SELECT, { sharedSeats: true }), () => e8.diverseFeedWindow(where, RANK, { sharedSeats: true }))
    expect(ids(win).some((id) => id.startsWith('wall-'))).toBe(false)
  })
})

describe('phase 2 — windowCards', () => {
  it('returns exactly the card select\'s shape, keys and nested keys', async () => {
    const where = await scopedListingWhere({ verified: true, status: 'active' })
    const [row] = await e8.windowCards(['cm001seller1xyz-00'], where)
    const shape = (sel: Record<string, unknown>): unknown => Object.fromEntries(Object.entries(sel).map(([k, v]) => [k, v === true ? true : shape((v as { select: Record<string, unknown> }).select)]))
    const keysOf = (o: Record<string, unknown>): unknown => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, v && typeof v === 'object' && !(v instanceof Date) ? keysOf(v as Record<string, unknown>) : true]))
    expect(keysOf(row as unknown as Record<string, unknown>)).toEqual(shape(LISTING_CARD_SELECT))
    expect((row as { seller: { owner: { accountType: string } } }).seller.owner.accountType).toBe('business')
  })

  it('drops an id the scope no longer admits (a row that left it between the phases), keeps the order of the rest', async () => {
    const where = await scopedListingWhere({ verified: true, status: 'active' })
    const asked = ['cm002seller2xyz-01', 'visa-desk-00', 'sold-00', 'tutor-a-00', 'cm001seller1xyz-03', 'nope']
    expect(ids(await e8.windowCards(asked, where))).toEqual(['cm002seller2xyz-01', 'cm001seller1xyz-03'])
    expect(await e8.windowCards([], where)).toEqual([])
  })
})
