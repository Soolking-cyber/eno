import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// allListingsPage's two reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the query.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The sitemap's set, in the shape the real submittedListingWhere returns (the edition scope's desk and teacher exclusions,
// verified + active, no affiliate row): its own tests cover what it adds; here it proves the reads apply it.
const SUBMITTED = {
  AND: [
    { AND: [{ verified: true, status: 'active' }, { sellerId: { notIn: ['desk'] } }, { categoryId: { not: 'teachers' } }] },
    { affiliateUrl: null },
  ],
}
vi.mock('@/lib/sitemap', () => ({ submittedListingWhere: async () => SUBMITTED }))

const { ALL_LISTINGS_MAX_PAGES, ALL_LISTINGS_PER_PAGE, allListingsHref, allListingsPage, allListingsPageCount, parseAllListingsPage } = await import('./all-listings')

describe('/all-listings paging', () => {
  it('takes page 2..MAX only — page 1 is the plain URL, so /all-listings/1 is not a page', () => {
    expect(parseAllListingsPage('2')).toBe(2)
    expect(parseAllListingsPage('59')).toBe(59)
    expect(parseAllListingsPage(String(ALL_LISTINGS_MAX_PAGES))).toBe(ALL_LISTINGS_MAX_PAGES)
    for (const bad of ['1', '0', '01', '-2', '2.5', 'abc', '', String(ALL_LISTINGS_MAX_PAGES + 1), '99999']) {
      expect(parseAllListingsPage(bad)).toBeNull()
    }
  })

  it('always has a first page, and never more than MAX', () => {
    expect(allListingsPageCount(0)).toBe(1)
    expect(allListingsPageCount(200)).toBe(1)
    expect(allListingsPageCount(201)).toBe(2)
    expect(allListingsPageCount(11_794)).toBe(59)
    expect(allListingsPageCount(10_000_000)).toBe(ALL_LISTINGS_MAX_PAGES)
  })

  it('links page 1 as the plain URL', () => {
    expect(allListingsHref(1)).toBe('/all-listings')
    expect(allListingsHref(7)).toBe('/all-listings/7')
  })
})

// 205 listings the sitemap submits (one page and 5 more), inserted out of id order, and one decoy per predicate.
const LIVE = Array.from({ length: ALL_LISTINGS_PER_PAGE + 5 }, (_, i) => `L${String((i * 37) % (ALL_LISTINGS_PER_PAGE + 5)).padStart(3, '0')}`)
const DECOYS = ['D-unverified', 'D-sold', 'D-desk', 'D-teachers', 'D-affiliate']

describe('allListingsPage — the sitemap\'s set, by id, 200 a page', () => {
  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    await db7.profile.createMany({ data: [{ id: '00000000-0000-4000-8000-000000000001' }] })
    await db7.category.createMany({
      data: [
        { id: 'phones', name: 'Phones', nameVi: 'Điện thoại', slug: 'phones', icon: 'i', color: 'c' },
        { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
      ],
    })
    await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }] })
    const listing = (id: string, over: Record<string, unknown> = {}) => ({
      id, sellerId: 'shop', categoryId: 'phones', status: 'active', verified: true, title: `T ${id}`, titleVi: id.endsWith('7') ? `V ${id}` : null,
      description: 'd', price: id.length * 1000, currency: '₫', location: 'l', city: `c ${id}`, images: '[]', ...over,
    })
    await db7.listing.createMany({
      data: [
        ...LIVE.map((id) => listing(id)),
        // Each decoy sorts INSIDE page 1 (an "L0…" id would too): dropping any one predicate puts it on the page.
        listing('D-unverified', { verified: false }), listing('D-sold', { status: 'sold' }), listing('D-desk', { sellerId: 'desk' }),
        listing('D-teachers', { categoryId: 'teachers' }), listing('D-affiliate', { affiliateUrl: 'https://partner.test/x' }),
      ],
    })
  }, 60_000) // the first pg8() of the file starts the database
  afterAll(async () => (await pg8()).close())

  const sorted = [...LIVE].sort()

  it('page 1: the first 200 ids in order, the total and the page count; no decoy', async () => {
    const { rows, total, pages } = await allListingsPage(1)
    expect(total).toBe(ALL_LISTINGS_PER_PAGE + 5)
    expect(pages).toBe(2)
    expect(rows.map((r) => r.id)).toEqual(sorted.slice(0, ALL_LISTINGS_PER_PAGE))
    for (const d of DECOYS) expect(rows.map((r) => r.id)).not.toContain(d)
    expect(rows[0]).toEqual({ id: sorted[0], title: `T ${sorted[0]}`, titleVi: sorted[0].endsWith('7') ? `V ${sorted[0]}` : null, price: 4000, currency: '₫', city: `c ${sorted[0]}` })
  })

  it('page 2: the 5 after them; a page past the end is empty, with the same total', async () => {
    expect((await allListingsPage(2)).rows.map((r) => r.id)).toEqual(sorted.slice(ALL_LISTINGS_PER_PAGE))
    const past = await allListingsPage(3)
    expect(past.rows).toEqual([])
    expect(past.total).toBe(ALL_LISTINGS_PER_PAGE + 5)
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    for (const page of [1, 2, 3]) {
      const [total, rows] = await Promise.all([
        db7.listing.count({ where: SUBMITTED }),
        db7.listing.findMany({
          where: SUBMITTED,
          select: { id: true, title: true, titleVi: true, price: true, currency: true, city: true },
          orderBy: { id: 'asc' },
          skip: (page - 1) * ALL_LISTINGS_PER_PAGE,
          take: ALL_LISTINGS_PER_PAGE,
        }),
      ])
      expect(await allListingsPage(page), `page ${page}`).toEqual({ rows, total, pages: allListingsPageCount(total) })
    }
  })
})
