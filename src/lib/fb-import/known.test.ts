import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// Runs the SQL on a real Postgres (src/test/pg8.ts), not a mock of the query builder (docs/prisma8-move.md).
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
const { listingsFromFacebook } = await import('./known')

const OWNER = '00000000-0000-4000-8000-000000000001'
const OTHER = '00000000-0000-4000-8000-000000000002'

describe('listingsFromFacebook', () => {
  beforeEach(async () => {
    const { db7, reset } = await pg8()
    await reset()
    await db7.profile.createMany({ data: [{ id: OWNER }, { id: OTHER }] })
    const cat = await db7.category.create({ data: { name: 'C', nameVi: 'C', slug: 'c', icon: 'i', color: 'c' } })
    const mine = await db7.seller.create({ data: { name: 'Mine', ownerId: OWNER } })
    const theirs = await db7.seller.create({ data: { name: 'Theirs', ownerId: OTHER } })
    const row = (id: string, sellerId: string, externalId: string | null, status: string, day: number) => ({
      id, sellerId, externalId, status, title: `T ${id}`, titleVi: id === 'L1' ? 'Xe' : null, description: 'd', price: 1, location: 'l',
      city: 'c', images: '[]', categoryId: cat.id, createdAt: new Date(Date.UTC(2026, 11, day)),
    })
    await db7.listing.createMany({
      data: [
        row('L1', mine.id, 'fb:123', 'hidden', 3), // older
        row('L2', mine.id, 'fb:456', 'active', 5), // newer
        row('L3', mine.id, 'shopdunk:9', 'active', 6), // not a Facebook import
        row('L4', mine.id, null, 'active', 7), // posted by hand
        row('L5', theirs.id, 'fb:789', 'active', 8), // someone else's import
      ],
    })
  }, 60_000) // the first pg8() of the file starts the database
  afterAll(async () => (await pg8()).close())

  it("⛔ the seller's own storefront, every status, only Facebook imports, newest first: the rows publish.ts links to", async () => {
    expect(await listingsFromFacebook(OWNER)).toEqual([
      { fbItemId: '456', id: 'L2', title: 'T L2', titleVi: null, status: 'active' },
      { fbItemId: '123', id: 'L1', title: 'T L1', titleVi: 'Xe', status: 'hidden' },
    ])
  })

  it('a profile with no storefront has none', async () => {
    expect(await listingsFromFacebook('00000000-0000-4000-8000-000000000009')).toEqual([])
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    for (const owner of [OWNER, OTHER]) {
      const p7 = await db7.listing.findMany({
        where: { seller: { ownerId: owner }, externalId: { startsWith: 'fb:' } },
        orderBy: { createdAt: 'desc' },
        select: { id: true },
      })
      expect((await listingsFromFacebook(owner)).map((r) => r.id)).toEqual(p7.map((r) => r.id))
    }
  })
})
