import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { pg8 } from '@/test/pg8'
import { orderBy8From7 } from './order7'
import { where8From7 } from './from7'

// orderBy8From7 against Prisma 7 on the same rows (src/test/pg8.ts): random orders over columns with NULLs, ties, text
// with case and accents, dates and floats (booleans are refused: Prisma 8 cannot order by them) — every order ends with a
// unique column, so both clients must return the same ids in the same sequence. Seeded; WHERE8_SEED overrides it.
function rng(seed: number) {
  let a = seed >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = a
    t = Math.imul(t ^ (t >>> 15), t | 1)
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61)
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

describe('orderBy8From7 — same order as Prisma 7', () => {
  const BASE = Number(process.env.WHERE8_SEED ?? 20261221)
  const seed = rng(BASE)
  const pick = <T,>(xs: readonly T[]): T => xs[Math.floor(seed() * xs.length)]!

  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    const cat = await db7.category.create({ data: { name: 'C', nameVi: 'C', slug: 'c', icon: 'i', color: 'c' } })
    const seller = await db7.seller.create({ data: { name: 'S' } })
    for (let i = 0; i < 60; i++) {
      await db7.listing.create({
        data: {
          title: pick(['Alpha', 'alpha', 'Bếp', 'bep', 'Zebra', '_x', '%y', '']), description: 'd', price: pick([0, 100, 100, 250.5, 9_000_000]),
          location: 'l', city: pick(['Hà Nội', 'Ha Noi', 'HCMC', 'hcmc']), district: pick([null, 'Quận 1', 'quận 1', 'Q2', '']),
          images: '[]', categoryId: cat.id, sellerId: seller.id, verified: seed() < 0.5, status: pick(['active', 'sold', 'hidden']),
          lat: pick([null, 10.75, 10.75, 21.02]), priceDropAt: pick([null, new Date(Date.UTC(2026, 11, 1)), new Date(Date.UTC(2026, 11, 1, 0, 0, 0, 1))]),
          rankScore: pick([0, 1, 1, 2.5]), postedAt: new Date(Date.UTC(2026, 10, 1 + Math.floor(seed() * 3))),
        },
      })
    }
  }, 60_000)
  afterAll(async () => (await pg8()).close())

  const COLS = ['title', 'price', 'city', 'district', 'status', 'lat', 'priceDropAt', 'rankScore', 'postedAt'] as const
  const NULLABLE = new Set<string>(['district', 'lat', 'priceDropAt'])
  const item = (): Record<string, unknown> => {
    const col = pick(COLS)
    const sort = pick(['asc', 'desc'] as const)
    const r = seed()
    // `{ sort, nulls }` only where Prisma 7 takes it (a nullable column), and half the time there.
    return { [col]: !NULLABLE.has(col) || r < 0.5 ? sort : r < 0.75 ? { sort } : { sort, nulls: pick(['first', 'last'] as const) } }
  }

  it('400 random orders (2–4 columns, ending with a unique one) give the same sequence on both clients', async () => {
    const { db7, db8 } = await pg8()
    for (let k = 0; k < 400; k++) {
      const order = [...Array.from({ length: 1 + Math.floor(seed() * 3) }, item), { id: pick(['asc', 'desc'] as const) }]
      const filter = seed() < 0.5 ? {} : { status: 'active' }
      const take = pick([5, 20, 100])
      const want = (await db7.listing.findMany({ where: filter, orderBy: order as never, take, select: { id: true } })).map((r) => r.id)
      const got = (await db8.orm.public.Listing.where(where8From7('Listing', { ...filter, id: { not: '' } })).orderBy(orderBy8From7('Listing', order)).limit(take).select('id').all()).map((r) => r.id)
      expect(got, `seed ${BASE} #${k} ${JSON.stringify(order)}`).toEqual(want)
    }
  }, 120_000) // 800 queries in a row

  it('a single object (not an array) and a unique column alone', async () => {
    const { db7, db8 } = await pg8()
    for (const order of [{ id: 'desc' }, { id: 'asc' }] as const) {
      const want = (await db7.listing.findMany({ orderBy: order as never, select: { id: true } })).map((r) => r.id)
      const got = (await db8.orm.public.Listing.where(where8From7('Listing', { id: { not: '' } })).orderBy(orderBy8From7('Listing', order)).select('id').all()).map((r) => r.id)
      expect(got).toEqual(want)
    }
  })

  it('refuses what it does not cover, instead of ordering some other way', () => {
    const bad: unknown[] = [
      [], {}, { title: 'asc', price: 'desc' }, { seller: { name: 'asc' } }, { _count: { id: 'desc' } }, { nope: 'asc' },
      { title: 'up' }, { title: { sort: 'asc', nulls: 'middle' } }, { title: { sort: 'asc', extra: 1 } }, null, 'title', [{ id: 'asc' }, null],
      { title: undefined }, { title: { sort: 'asc' } }, // required column: Prisma 7 refuses the object form too
      { verified: 'desc' }, // a boolean: Prisma 8 has no order for it
      { constructor: 'asc' }, undefined, // not an own field; no order at all (leave .orderBy() out)
    ]
    for (const order of bad) expect(() => orderBy8From7('Listing', order), JSON.stringify(order) ?? String(order)).toThrow(/orderBy8From7/)
    expect(() => orderBy8From7('Nope' as never, { id: 'asc' })).toThrow(/no model/)
    expect(() => orderBy8From7('School', { curricula: 'asc' })).toThrow(/list column/)
    expect(() => orderBy8From7('AdCreative', { reasons: 'asc' })).toThrow(/JSON column/)
    expect(() => orderBy8From7('ClassroomBackground', { image: 'asc' })).toThrow(/cannot order by it/)
  })
})
