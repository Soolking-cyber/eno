import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { pg8 } from '@/test/pg8'
import { LISTING_CARD_SELECT } from '@/lib/serialize'
import { select8From7 } from './select7'

// select8From7 against Prisma 7's own `select` on the same rows (src/test/pg8.ts): the same objects, nested includes and
// their nulls included — the check its untyped casts rely on. And what it refuses, it refuses by name.
describe('select8From7 — the rows Prisma 7 selects', () => {
  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    await db7.profile.create({ data: { id: '00000000-0000-4000-8000-000000000001', accountType: 'business' } })
    await db7.category.create({ data: { id: 'cat', name: 'C', nameVi: 'C', slug: 'c', icon: 'i', color: 'c' } })
    await db7.seller.createMany({ data: [{ id: 'owned', name: 'O', ownerId: '00000000-0000-4000-8000-000000000001', trustScore: 7 }, { id: 'unclaimed', name: 'U' }] })
    for (const [i, sellerId] of ['owned', 'unclaimed', 'owned'].entries()) {
      await db7.listing.create({
        data: {
          id: `L${i}`, sellerId, categoryId: 'cat', title: `T${i}`, description: 'd', price: i * 1.5, location: 'l', city: 'c', images: '[]',
          priceDropAt: i === 1 ? new Date(Date.UTC(2026, 11, 1)) : null, lat: i === 2 ? null : 10.5, areaM2: i === 0 ? 70 : null,
        },
      })
    }
  }, 60_000)
  afterAll(async () => (await pg8()).close())

  const SELECTS: Record<string, Record<string, unknown>> = {
    card: LISTING_CARD_SELECT,
    'scalars only': { id: true, title: true, price: true, priceDropAt: true, lat: true },
    'a to-one with a nullable to-one inside (an unclaimed seller has no owner)': { id: true, seller: { select: { id: true, owner: { select: { accountType: true } } } } },
  }
  it.each(Object.keys(SELECTS))('%s', async (name) => {
    const { db7, db8 } = await pg8()
    const select = SELECTS[name]!
    const want = await db7.listing.findMany({ select: select as never, orderBy: { id: 'asc' } })
    const got = await select8From7('Listing', db8.orm.public.Listing.orderBy((l) => l.id.asc()), select).all()
    expect(got).toEqual(want)
  })

  it('refuses what it does not cover, by name', () => {
    const q = {} as never
    const bad: Array<[Record<string, unknown>, RegExp]> = [
      [{ id: true, reviews: { select: { id: true } } }, /1:N relation/],
      [{ id: true, _count: { select: { reviews: true } } }, /_count is not covered/],
      [{ id: false }, /takes `true` only/],
      [{ id: true, category: true }, /exactly \{ select/],
      [{ id: true, category: { select: { id: true }, where: {} } }, /exactly \{ select/],
      [{ nope: true }, /neither a column nor a relation/],
      [{ category: { select: { id: true } } }, /at least one column/],
      [{ constructor: true }, /neither a column nor a relation/],
    ]
    for (const [select, msg] of bad) expect(() => select8From7('Listing', q, select), JSON.stringify(select)).toThrow(msg)
    expect(() => select8From7('Nope' as never, q, { id: true })).toThrow(/no model/)
  })
})
