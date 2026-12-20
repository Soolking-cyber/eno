import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The brand → category reads run on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md) THROUGH THE REAL EDITION SCOPE
// (`scopedListingWhere`, marketplace edition — the one built and deployed): its desk and teacher exclusions are read from the
// same database, as in the app (sitemap-scope.test.ts shows the pattern). Decoys sit beside every brand's live rows: the
// desk's rows, teacher rows, sold and unverified rows, another brand's rows, and rentals.
const h = vi.hoisted(() => ({ db7: undefined as unknown }))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true, EDITION: 'marketplace' }))
vi.mock('@/lib/visa-shop', () => ({ VISA_SHOP_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/trips/dm-thread', () => ({ TRIP_DESK_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/db', () => ({ db: h.db7 }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('react', async (orig) => ({ ...(await orig<typeof import('react')>()), cache: <F,>(f: F) => f }))

// Imported once `h.db7` is set (the edition scope's own reads go through `@/lib/db`, bound at import).
let brandHref: typeof import('./brand-category').brandHref
let dominantCategories: typeof import('./brand-category').dominantCategories
let dominantCategory: typeof import('./brand-category').dominantCategory
let scopedListingWhere: typeof import('@/lib/edition-scope').scopedListingWhere

const DESK = '00000000-0000-4000-8000-000000000001'
const PERSON = '00000000-0000-4000-8000-000000000002'
const CATS = ['electronics', 'fashion', 'vehicles', 'rentals', 'teachers']

let n = 0
/** `count` live rows of `brand` in `categoryId`, with `over` on each (the decoys). */
const rows = (count: number, brandSlug: string | null, categoryId: string, over: Record<string, unknown> = {}) =>
  Array.from({ length: count }, () => ({
    id: `L${++n}`, sellerId: 'shop', categoryId, brandSlug, title: 't', description: 'd', price: 1, location: 'l', city: 'c', images: '[]',
    verified: true, status: 'active', listingType: 'sell', ...over,
  }))

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  h.db7 = db7
  // Stubbed BEFORE the imports: edition-scope reads both lists when it loads (gate 2026-12-20).
  vi.stubEnv('HIDDEN_DESK_OWNER_EMAILS', undefined)
  vi.stubEnv('MARKETPLACE_ALLOWED_OWNER_EMAILS', undefined)
  ;({ brandHref, dominantCategories, dominantCategory } = await import('./brand-category'))
  ;({ scopedListingWhere } = await import('@/lib/edition-scope'))
  await db7.profile.createMany({ data: [{ id: DESK, email: 'visa@desk.test' }, { id: PERSON, email: 'p@mail.test' }] })
  await db7.seller.createMany({ data: [{ id: 'desk', name: 'Visa desk', ownerId: DESK }, { id: 'shop', name: 'Shop', ownerId: PERSON }] })
  await db7.category.createMany({ data: CATS.map((id) => ({ id: `cat-${id}`, name: id, nameVi: id, slug: id, icon: 'i', color: 'c' })) })
  await db7.listing.createMany({
    data: [
      // samsung: 3 live in electronics, 2 in fashion. Every decoy below would make fashion (or teachers) win if it counted.
      ...rows(3, 'samsung', 'cat-electronics'),
      ...rows(2, 'samsung', 'cat-fashion'),
      ...rows(5, 'samsung', 'cat-fashion', { sellerId: 'desk' }), // the desk's: out of the edition
      ...rows(5, 'samsung', 'cat-teachers'), // teacher rows: out of the default scope
      ...rows(5, 'samsung', 'cat-fashion', { status: 'sold' }),
      ...rows(5, 'samsung', 'cat-fashion', { verified: false }),
      ...rows(9, 'apple', 'cat-fashion'), // another brand
      ...rows(9, null, 'cat-fashion'), // no brand
      // mixed: rentals hold the most, but a non-rental category wins while one exists.
      ...rows(4, 'mixed', 'cat-rentals', { listingType: 'rent' }),
      ...rows(1, 'mixed', 'cat-vehicles'),
      // honda: only rentals → the fallback counts them.
      ...rows(2, 'honda', 'cat-vehicles', { listingType: 'rent' }),
      ...rows(1, 'honda', 'cat-rentals', { listingType: 'rent' }),
      // tie: two categories with two live rows each.
      ...rows(2, 'tie', 'cat-electronics'),
      ...rows(2, 'tie', 'cat-fashion'),
      // ghost: only the desk's, sold and unverified rows — no live listing on this edition.
      ...rows(3, 'ghost', 'cat-fashion', { sellerId: 'desk' }),
      ...rows(3, 'ghost', 'cat-fashion', { status: 'hidden' }),
    ],
  })
}, 60_000)
afterAll(async () => {
  vi.unstubAllEnvs()
  await (await pg8()).close()
})

/** The ORIGINAL Prisma 7 reads (before the port), on the same rows and the same real scope. */
async function original7() {
  const { db7: db } = await pg8()
  return {
    async one(brandSlug: string) {
      const topCategoryId = async (excludeRent: boolean): Promise<string | null> => {
        const grouped = await db.listing.groupBy({
          by: ['categoryId'],
          where: await scopedListingWhere({ verified: true, status: 'active', brandSlug, ...(excludeRent ? { listingType: { not: 'rent' } } : {}) }),
          _count: { _all: true },
          orderBy: { _count: { categoryId: 'desc' } },
          take: 1,
        })
        return grouped[0]?.categoryId ?? null
      }
      const categoryId = (await topCategoryId(true)) ?? (await topCategoryId(false))
      if (!categoryId) return null
      return (await db.category.findUnique({ where: { id: categoryId }, select: { slug: true } }))?.slug ?? null
    },
    /** Each brand's (category → live count) without rentals and with them: what both versions pick from. */
    async counts(brandSlugs: string[], excludeRent: boolean) {
      const g = await db.listing.groupBy({
        by: ['brandSlug', 'categoryId'],
        where: await scopedListingWhere({ verified: true, status: 'active', brandSlug: { in: brandSlugs }, ...(excludeRent ? { listingType: { not: 'rent' } } : {}) }),
        _count: { _all: true },
      })
      return g.map((r) => `${r.brandSlug}/${r.categoryId}=${r._count._all}`).sort()
    },
  }
}

/** Seobility 2026-11-23: a bare ?brand= link is rewritten by the explorer after load — a link to a redirect. */
describe('dominantCategory', () => {
  it('the category with the most live non-rental listings on this edition; else the most live listings; else none', async () => {
    expect(await dominantCategory('samsung')).toBe('electronics')
    expect(await dominantCategory('mixed')).toBe('vehicles')
    expect(await dominantCategory('honda')).toBe('vehicles') // only rentals: the fallback (2 vehicles > 1 rentals)
    expect(await dominantCategory('ghost')).toBeNull()
    expect(await dominantCategory('nobody')).toBeNull()
  })
  it('a tie goes to the smaller categoryId, in both reads (Prisma 7 had no tie-break: it named either)', async () => {
    expect(await dominantCategory('tie')).toBe('electronics') // cat-electronics < cat-fashion
    expect((await dominantCategories(['tie'])).get('tie')).toBe('electronics')
    expect(['electronics', 'fashion']).toContain(await (await original7()).one('tie'))
  })
  it('Prisma 7 parity: the original grouped read (ORDER BY count, LIMIT 1) names the same category for every brand without a tie', async () => {
    const o = await original7()
    for (const b of ['samsung', 'mixed', 'honda', 'ghost', 'nobody', 'apple']) expect(await dominantCategory(b), b).toBe(await o.one(b))
  })
})

describe('dominantCategories', () => {
  it('picks the category with the most live non-rental listings, else the most live listings; leaves a brand with none out', async () => {
    const m = await dominantCategories(['samsung', 'honda', 'mixed', 'ghost', 'nobody'])
    expect(m.get('samsung')).toBe('electronics')
    expect(m.get('honda')).toBe('vehicles') // only rentals: the fallback, as dominantCategory
    expect(m.get('mixed')).toBe('vehicles')
    expect(m.has('ghost')).toBe(false)
    expect(m.has('nobody')).toBe(false)
    expect([...m.keys()]).toEqual(['samsung', 'honda', 'mixed']) // in the order asked
  })
  it('agrees with dominantCategory for every brand without a tie, and names a tied category for the tie', async () => {
    const brands = ['samsung', 'honda', 'mixed', 'apple', 'ghost', 'tie']
    const m = await dominantCategories(brands)
    for (const b of brands.filter((x) => x !== 'tie')) expect(m.get(b) ?? null, b).toBe(await dominantCategory(b))
    expect(['electronics', 'fashion']).toContain(m.get('tie'))
  })
  it('Prisma 7 parity: the grouped counts it picks from are the original read\'s, with and without rentals', async () => {
    const o = await original7()
    const brands = ['samsung', 'honda', 'mixed', 'apple', 'ghost', 'tie', 'nobody']
    const { db8 } = await pg8()
    const { where8From7 } = await import('@/lib/where8/from7')
    for (const excludeRent of [true, false]) {
      // The same filter the module sends, through the same compiler.
      const where = await scopedListingWhere({ verified: true, status: 'active', brandSlug: { in: brands }, ...(excludeRent ? { listingType: { not: 'rent' } } : {}) })
      const got = (await db8.orm.public.Listing.where(where8From7('Listing', where)).groupBy('brandSlug', 'categoryId').aggregate((a) => ({ n: a.count() })))
        .map((r) => `${r.brandSlug}/${r.categoryId}=${r.n}`).sort()
      expect(got, String(excludeRent)).toEqual(await o.counts(brands, excludeRent))
    }
    // …and the scope really bit: neither the desk's nor the teachers' rows are in them.
    expect((await o.counts(['samsung'], false))).toEqual(['samsung/cat-electronics=3', 'samsung/cat-fashion=2'])
  })
  it('reads nothing for no brands', async () => {
    expect((await dominantCategories([])).size).toBe(0)
  })
})

describe('brandHref', () => {
  it('is the explorer\'s end URL when the category is known, else the bare brand', () => {
    expect(brandHref('samsung', 'electronics')).toBe('/?category=electronics&brand=samsung')
    expect(brandHref('h&m', null)).toBe('/?brand=h%26m')
  })
})
