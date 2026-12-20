import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// ⛔ THE REAL EDITION SCOPE THROUGH where8From7 (gate 2026-12-20). Every ported listing read compiles
// `scopedListingWhere(…)`'s output; the other tests hand-copy its shape. Here the real function runs against the test
// database (its seller and category lookups on Prisma 7, as in the app), for both editions, with and without the
// marketplace allow-list, and Prisma 7 and Prisma 8 must return the same rows for what it builds. If the scope ever
// emits a shape the compiler refuses or reads differently, this fails, not a request.
// `db7` is held here, not re-imported in the mock: vi.resetModules() (one edition per import) also resets the harness
// module, and a fresh one is a fresh, empty database.
const h = vi.hoisted(() => ({ services: false, db7: undefined as unknown }))
vi.mock('@/lib/edition', async (orig) => ({
  ...(await orig<typeof import('@/lib/edition')>()),
  get IS_SERVICES() { return h.services },
  get IS_MARKETPLACE() { return !h.services },
  get EDITION() { return h.services ? 'services' : 'marketplace' },
}))
vi.mock('@/lib/visa-shop', () => ({ VISA_SHOP_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/trips/dm-thread', () => ({ TRIP_DESK_OWNER_EMAILS: ['trips@desk.test'] }))
vi.mock('@/lib/db', () => ({ db: h.db7 }))
vi.mock('react', async (orig) => ({ ...(await orig<typeof import('react')>()), cache: <F,>(f: F) => f }))

const P = (n: number) => `00000000-0000-4000-8000-00000000000${n}`

async function scopeModule(env: { services: boolean; allowed?: string; hidden?: string }) {
  h.services = env.services
  if (env.allowed === undefined) delete process.env.MARKETPLACE_ALLOWED_OWNER_EMAILS
  else process.env.MARKETPLACE_ALLOWED_OWNER_EMAILS = env.allowed
  if (env.hidden === undefined) delete process.env.HIDDEN_DESK_OWNER_EMAILS
  else process.env.HIDDEN_DESK_OWNER_EMAILS = env.hidden
  vi.resetModules()
  const scope = await import('@/lib/edition-scope')
  scope.resetTeachersCategoryIdForTests?.()
  return { scope, from7: await import('@/lib/where8/from7') }
}

describe('scopedListingWhere → where8From7: the same rows as Prisma 7', () => {
  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    h.db7 = db7
    await db7.profile.createMany({
      data: [
        { id: P(1), email: 'visa@desk.test' }, { id: P(2), email: 'trips@desk.test' },
        { id: P(3), email: 'partner@shop.test' }, { id: P(4), email: 'someone@mail.test' },
      ],
    })
    await db7.seller.createMany({
      data: [
        { id: 'visa', name: 'Visa desk', ownerId: P(1) }, { id: 'trips', name: 'Trip desk', ownerId: P(2) },
        { id: 'partner', name: 'Partner', ownerId: P(3) }, { id: 'person', name: 'Person', ownerId: P(4) },
        { id: 'nobody', name: 'Unclaimed' },
      ],
    })
    await db7.category.createMany({
      data: [
        { id: 'rentals', name: 'Rentals', nameVi: 'R', slug: 'rentals', icon: 'i', color: 'c' },
        { id: 'teachers', name: 'Teachers', nameVi: 'T', slug: 'teachers', icon: 'i', color: 'c' },
      ],
    })
    let n = 0
    for (const sellerId of ['visa', 'trips', 'partner', 'person', 'nobody']) {
      for (const categoryId of ['rentals', 'teachers']) {
        for (const status of ['active', 'sold']) {
          n++
          await db7.listing.create({
            data: {
              id: `L${String(n).padStart(2, '0')}`, sellerId, categoryId, status, verified: n % 3 !== 0, title: `T${n}`,
              description: 'd', price: n * 1000, location: 'l', city: 'c', images: '[]',
            },
          })
        }
      }
    }
  }, 60_000)
  afterAll(async () => {
    delete process.env.MARKETPLACE_ALLOWED_OWNER_EMAILS
    delete process.env.HIDDEN_DESK_OWNER_EMAILS
    await (await pg8()).close()
  })

  const bases: Record<string, unknown>[] = [
    {}, { status: 'active', verified: true }, { categoryId: 'rentals' },
    { OR: [{ verified: false }, { status: { not: 'active' } }] }, { seller: { name: { startsWith: 'P' } } },
  ]

  // What each setting must leave (gate 2026-12-20: the parity alone would pass if a setting were ignored by both ORMs).
  it.each([
    ['marketplace', { services: false }, ['nobody', 'partner', 'person']],
    ['marketplace with an allow-list', { services: false, allowed: 'partner@shop.test,someone@mail.test' }, ['partner', 'person']],
    ['marketplace hiding only the visa desk (HIDDEN_DESK_OWNER_EMAILS)', { services: false, hidden: 'visa@desk.test' }, ['nobody', 'partner', 'person', 'trips']],
    ['services', { services: true }, ['nobody', 'partner', 'person', 'trips', 'visa']],
  ] as const)('%s', async (_, env, sellers) => {
    const { db7, db8 } = await pg8()
    const { scope, from7 } = await scopeModule(env)
    for (const teachers of [false, true]) {
      for (const base of bases) {
        const where = await scope.scopedListingWhere(base, { teachers })
        const want = (await db7.listing.findMany({ where: where as never, select: { id: true }, orderBy: { id: 'asc' } })).map((r) => r.id)
        const got = (await db8.orm.public.Listing.where(from7.where8From7('Listing', where as never)).orderBy((l) => l.id.asc()).select('id').all()).map((r) => r.id)
        expect(got, `${JSON.stringify(base)} teachers=${teachers} → ${JSON.stringify(where)}`).toEqual(want)
      }
    }
    // Not vacuous: each setting leaves exactly its sellers, and only `{ teachers: true }` keeps the teachers category.
    const read = async (teachers: boolean) => {
      const where = await scope.scopedListingWhere({}, { teachers })
      return db8.orm.public.Listing.where(from7.where8From7('Listing', where as never)).select('sellerId', 'categoryId').all()
    }
    const plain = await read(false)
    expect([...new Set(plain.map((r) => r.sellerId))].sort()).toEqual([...sellers])
    expect(new Set(plain.map((r) => r.categoryId))).toEqual(new Set(['rentals']))
    expect(new Set((await read(true)).map((r) => r.categoryId))).toEqual(new Set(['rentals', 'teachers']))
  })
})
