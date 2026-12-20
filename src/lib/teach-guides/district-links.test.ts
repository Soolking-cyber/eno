import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import pg from 'pg'
import { pg8 } from '@/test/pg8'
import { MIN_INDEXABLE_LISTINGS } from '@/lib/index-floor'
import { RENTAL_PLACES } from '@/lib/rental-places'

/**
 * district-links.ts: the guide page asks the data which district rentals pages it links are under the indexing floor —
 * a 404 when empty ([district]/page.tsx) — and renders those links as text. The counts run on a real Postgres
 * (src/test/pg8.ts, docs/prisma8-move.md: rental-district-floor.ts is on Prisma 8); the edition scope and the district
 * scope are stand-ins in the shapes the real ones return, and the edition scope records what it was asked.
 */
const h = vi.hoisted(() => ({ scoped: [] as unknown[][] }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (where: Record<string, unknown>, opts: unknown) => {
    h.scoped.push([where, opts])
    return { AND: [where, { sellerId: { notIn: ['desk'] } }] }
  },
}))
vi.mock('@/lib/district-slug', () => ({ districtScopeForSlug: async (slug: string) => (slug === 'nowhere' ? null : { district: slug }) }))

const { districtLinksAsText } = await import('./district-links')
const guide = (...keyPoints: string[]) => ({ keyPoints, sections: [] })

/** The listing counts each call sends (the pool's clients are pg.Client instances). */
let counts: string[] = []
const original = pg.Client.prototype.query
beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.category.create({ data: { id: 'cat-rentals', name: 'Rentals', nameVi: 'Thuê', slug: 'rentals', icon: 'i', color: 'c' } })
  await db7.seller.createMany({ data: [{ id: 'shop', name: 'Shop' }, { id: 'desk', name: 'Desk' }] })
  // Live rentals per district page, around the floor: d2 empty, d3 one short, d7 exactly at it.
  const live: Record<string, number> = { d1: MIN_INDEXABLE_LISTINGS + 3, 'thu-duc': MIN_INDEXABLE_LISTINGS + 1, d2: 0, d3: MIN_INDEXABLE_LISTINGS - 1, d7: MIN_INDEXABLE_LISTINGS }
  let n = 0
  await db7.listing.createMany({
    data: [
      ...Object.entries(live).flatMap(([district, k]) => Array.from({ length: k }, () => ({ district }))),
      { district: 'd3', sellerId: 'desk' }, { district: 'd3', verified: false }, // never counted: the desk's, and a held row
    ].map((r) => ({
      id: `L${++n}`, sellerId: 'shop', categoryId: 'cat-rentals', status: 'active', verified: true, title: 't', description: 'd', price: 1,
      location: 'l', city: 'c', images: '[]', ...r,
    })),
  })
  pg.Client.prototype.query = function (this: pg.Client, ...args: unknown[]) {
    const q = args[0] as string | { text?: string }
    const text = typeof q === 'string' ? q : q?.text ?? ''
    if (/COUNT\(\*\)/.test(text) && text.includes('FROM "public"."Listing"')) counts.push(text)
    return (original as (...a: unknown[]) => unknown).apply(this, args)
  } as typeof original
}, 60_000) // the first pg8() of the file starts the database
afterAll(async () => {
  pg.Client.prototype.query = original
  await (await pg8()).close()
})

beforeEach(() => {
  counts = []
  h.scoped = []
  vi.spyOn(console, 'warn').mockImplementation(() => {})
})

describe('districtLinksAsText', () => {
  it('a guide that links no district reads nothing', async () => {
    const empty = await districtLinksAsText(guide('See [the schools](/schools), [every rental](/c/rentals) and [a source](https://example.com/c/rentals/d2).'))
    expect([...empty]).toEqual([])
    expect([h.scoped.length, counts.length]).toEqual([0, 0])
  })

  it('returns the district pages under the floor only, counting each once with the district page’s own predicate', async () => {
    const empty = await districtLinksAsText(
      guide('[District 1](/c/rentals/d1) or [Thao Dien](/c/rentals/d2).', '[District 1 again](/c/rentals/d1#rent) and [Thu Duc](/c/rentals/thu-duc).'),
    )
    expect([...empty]).toEqual(['/c/rentals/d2'])
    // [district]/page.tsx `load()`: rentals, verified and active, places only, edition-scoped with teachers allowed…
    expect(h.scoped).toEqual([[{ AND: [{ categoryId: 'cat-rentals', verified: true, status: 'active' }, RENTAL_PLACES] }, { teachers: true }]])
    // …AND the district's own scope, one count per distinct path (d1, d2, thu-duc).
    expect(counts).toHaveLength(3)
  })

  it('the floor is the line: one place under it is text, at it a link', async () => {
    expect([...(await districtLinksAsText(guide('[District 3](/c/rentals/d3) and [District 7](/c/rentals/d7).')))]).toEqual(['/c/rentals/d3'])
  })

  it('a district with no scope is a 404 too, and is not counted', async () => {
    expect([...(await districtLinksAsText(guide('[Nowhere](/c/rentals/nowhere)')))]).toEqual(['/c/rentals/nowhere'])
    expect(counts).toEqual([])
  })

  it('a failed read fails closed: every district link renders as text this time, the guide’s other links untouched', async () => {
    const { pool } = await pg8()
    await pool.query('ALTER TABLE "Category" RENAME TO "Category_gone"') // the read fails
    let empty: Set<string>
    try {
      empty = await districtLinksAsText(guide('[District 1](/c/rentals/d1), [Thao Dien](/c/rentals/d2) and [the schools](/schools).'))
    } finally { await pool.query('ALTER TABLE "Category_gone" RENAME TO "Category"') }
    expect([...empty]).toEqual(['/c/rentals/d1', '/c/rentals/d2'])
    expect(console.warn).toHaveBeenCalledOnce()
  })
})
