import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'
import { MIN_INDEXABLE_LISTINGS } from '@/lib/index-floor'

/**
 * rental-district-floor.ts: a page that links `/c/rentals/<slug>` asks the data which of those pages are under the
 * indexing floor — a 404 when empty ([district]/page.tsx) — and renders them as text. The counts run on a real Postgres
 * (src/test/pg8.ts, docs/prisma8-move.md); the edition scope and the district scope are stand-ins in the shapes the real
 * ones return, and the edition scope records what it was asked (the guide-side cases: district-links.test.ts).
 */
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
const h = vi.hoisted(() => ({ scopeOpts: [] as unknown[] }))
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: Record<string, unknown>, opts?: { teachers?: boolean }) => {
    h.scopeOpts.push(opts)
    return { AND: [w, { sellerId: { notIn: ['desk'] } }, ...(opts?.teachers ? [] : [{ categoryId: { not: 'teachers' } }])] }
  },
}))
vi.mock('@/lib/district-slug', () => ({ districtScopeForSlug: async (slug: string) => (slug === 'nowhere' ? null : { district: slug }) }))

const { rentalDistrictsBelowFloor } = await import('./rental-district-floor')
const { scopedListingWhere } = await import('@/lib/edition-scope')
const { districtPageRows } = await import('@/lib/district-page-base')

// The housing landing's five areas around the floor: d2 empty, d3 one short, d7 exactly at it.
const LIVE: Record<string, number> = { d1: MIN_INDEXABLE_LISTINGS + 2, d2: 0, d3: MIN_INDEXABLE_LISTINGS - 1, d7: MIN_INDEXABLE_LISTINGS, 'binh-thanh': MIN_INDEXABLE_LISTINGS + 1 }

const { pool } = await pg8()
let reads = 0
pool.on('acquire', () => { reads++ })

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.category.createMany({
    data: [
      { id: 'cat-rentals', name: 'Rentals', nameVi: 'Thuê', slug: 'rentals', icon: 'i', color: 'c' },
      { id: 'cat-phones', name: 'Phones', nameVi: 'Điện thoại', slug: 'phones', icon: 'i', color: 'c' },
    ],
  })
  await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }] })
  let n = 0
  const row = (district: string, over: Record<string, unknown> = {}) => ({
    id: `L${++n}`, sellerId: 'shop', categoryId: 'cat-rentals', status: 'active', verified: true, title: 't', description: 'd', price: 1,
    location: 'l', city: 'c', images: '[]', district, subcategorySlug: n % 2 ? null : 'apartment-rental', ...over,
  })
  await db7.listing.createMany({
    data: [
      ...Object.entries(LIVE).flatMap(([d, k]) => Array.from({ length: k }, () => row(d))),
      // d3 sits one under the floor: each decoy fails ONE predicate of the page's count, so dropping it lifts d3 to the floor.
      row('d3', { verified: false }), row('d3', { status: 'sold' }), row('d3', { categoryId: 'cat-phones' }),
      row('d3', { subcategorySlug: 'motorbike-rental' }), row('d3', { sellerId: 'desk' }), row('d3 ', {}), row('D3', {}),
    ],
  })
}, 60_000) // the first pg8() of the file starts the database
beforeEach(() => {
  h.scopeOpts = []
  reads = 0
  vi.spyOn(console, 'warn').mockImplementation(() => {})
})
afterAll(async () => (await pg8()).close())

describe('rentalDistrictsBelowFloor', () => {
  it('returns the slugs under the floor, counting each with the district page’s own predicate', async () => {
    const below = await rentalDistrictsBelowFloor(['d2', 'd7', 'd1', 'd3', 'binh-thanh'], 'housing-vietnam-expats')
    expect([...below].sort()).toEqual(['d2', 'd3'])
    // The district page's read: the teachers category opted in, as [district]/page.tsx `load()` asks.
    expect(h.scopeOpts).toEqual([{ teachers: true }])
  })

  it('a slug with no scope is under the floor and is not counted; nothing asked reads nothing', async () => {
    expect([...(await rentalDistrictsBelowFloor(['nowhere'], 'x'))]).toEqual(['nowhere'])
    expect(reads).toBe(1) // the category, and no count
    reads = 0
    expect([...(await rentalDistrictsBelowFloor([], 'x'))]).toEqual([])
    expect(reads).toBe(0)
  })

  it('a failed read fails closed and says who asked', async () => {
    const { pool } = await pg8()
    await pool.query('ALTER TABLE "Category" RENAME TO "Category_gone"')
    try {
      expect([...(await rentalDistrictsBelowFloor(['d1', 'd7'], 'housing-vietnam-expats'))]).toEqual(['d1', 'd7'])
    } finally { await pool.query('ALTER TABLE "Category_gone" RENAME TO "Category"') }
    expect(console.warn).toHaveBeenCalledOnce()
    expect(vi.mocked(console.warn).mock.calls[0][0]).toContain('[housing-vietnam-expats]')
  })

  it('no rentals category → every slug asked comes back', async () => {
    const { pool } = await pg8()
    await pool.query(`UPDATE "Category" SET slug = 'rentals-x' WHERE id = 'cat-rentals'`)
    try {
      expect([...(await rentalDistrictsBelowFloor(['d1'], 'x'))]).toEqual(['d1'])
    } finally { await pool.query(`UPDATE "Category" SET slug = 'rentals' WHERE id = 'cat-rentals'`) }
  })

  it('returns what the Prisma 7 queries returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    const slugs = ['d2', 'd7', 'd1', 'd3', 'binh-thanh', 'nowhere']
    const cat = await db7.category.findUnique({ where: { slug: 'rentals' }, select: { id: true, slug: true } })
    expect(cat).toEqual({ id: 'cat-rentals', slug: 'rentals' })
    const base = await scopedListingWhere(districtPageRows(cat!), { teachers: true })
    const counts = await Promise.all(slugs.map((slug) => (slug === 'nowhere' ? 0 : db7.listing.count({ where: { AND: [base, { district: slug }] } }))))
    expect(counts).toEqual([0, MIN_INDEXABLE_LISTINGS, MIN_INDEXABLE_LISTINGS + 2, MIN_INDEXABLE_LISTINGS - 1, MIN_INDEXABLE_LISTINGS + 1, 0])
    const want = slugs.filter((_, i) => counts[i] < MIN_INDEXABLE_LISTINGS)
    expect([...(await rentalDistrictsBelowFloor(slugs, 'x'))]).toEqual(want)
  })
})
