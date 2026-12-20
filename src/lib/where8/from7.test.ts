import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import { pg8 } from '@/test/pg8'
import { where8From7 } from './from7'

// ── where8From7: Prisma 7's own answer is the specification ────────────────────────────────────────────────────────────
// Random Prisma 7 filter trees over Listing (and its seller, category and daily stats) run through BOTH clients on the
// same seeded rows; every tree must return the same ids. Fixed seed: a failure prints the tree and replays exactly.

type W = Record<string, unknown>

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

// Values chosen to hit the edges: empty strings, LIKE wildcards in data AND in patterns, accents, case, NULL.
const TEXT = ['', 'Hà Nội', 'ha noi', 'HÀ NỘI', 'Quận 1', 'Q1', 'a%b', 'a_b', 'ab', '%', '_', 'Thủ Đức', 'https://x.test']
const CITIES = ['Hà Nội', 'Hồ Chí Minh', 'Đà Nẵng', 'a%b', 'a_b', 'Hà Nội 2']
const STATUS = ['active', 'sold', 'expired', 'stale']
const SUB = [null, 'visa-legal', 'legal-permits', 'apartments', 'a_b']

describe('where8From7 — same rows as Prisma 7', () => {
  // One stream per test (gate 2026-12-20): \`-t\` on a single test replays exactly the trees it saw in the full run.
  const BASE = Number(process.env.WHERE8_SEED ?? 20261220)
  let seed = rng(BASE)
  const pick = <T,>(xs: readonly T[]): T => xs[Math.floor(seed() * xs.length)]!
  const sellers: string[] = []
  let catId = ''
  const days = ['2026-12-01', '2026-12-10', '2026-12-20']

  beforeAll(async () => {
    const { db7, reset } = await pg8()
    await reset()
    const cat = await db7.category.create({ data: { name: 'C', nameVi: 'C', slug: 'cars', icon: 'i', color: 'c' } })
    const cat2 = await db7.category.create({ data: { name: 'D', nameVi: 'D', slug: 'a_b', icon: 'i', color: 'c' } })
    catId = cat.id
    for (const name of ['Alpha', 'beta', 'a%b', 'Hà Nội shop']) sellers.push((await db7.seller.create({ data: { name, verified: name !== 'beta', avatarUrl: name === 'Alpha' || name === 'a%b' ? null : pick(['', 'x.png', 'a_b']) } })).id)
    for (let i = 0; i < 48; i++) {
      const l = await db7.listing.create({
        data: {
          title: pick(TEXT) || 't', description: 'd', price: Math.floor(seed() * 5) * 100, images: '[]',
          city: pick(CITIES), location: pick(TEXT), district: seed() < 0.3 ? null : pick(TEXT),
          affiliateUrl: seed() < 0.4 ? null : pick(['', 'https://x.test', 'a%b']),
          subcategorySlug: pick(SUB), status: pick(STATUS), verified: seed() < 0.5,
          verificationMethod: seed() < 0.5 ? null : pick(['licence:v1:abc', 'licence:v2', 'phone']),
          createdAt: new Date(Date.UTC(2026, 11, 1 + Math.floor(seed() * 20), Math.floor(seed() * 24))),
          categoryId: seed() < 0.7 ? cat.id : cat2.id, sellerId: pick(sellers),
        },
      })
      // Optional to-one relations, one with the foreign key on Listing (takedownOrder), one on the other side (purchaseLink).
      if (seed() < 0.4) await db7.listing.update({ where: { id: l.id }, data: { takedownOrder: { create: { action: pick(['unpublish', 'restore']), reason: 'r', legalBasis: 'b' } } } })
      if (seed() < 0.4) await db7.partnerPurchaseLink.create({ data: { listingId: l.id, url: pick(['https://a.test', 'https://b.test/x_y']) } })
      // The first listing always has a 10 December stat: the +07:00 day cases need one, whatever the seed.
      const n = i === 0 ? 2 : Math.floor(seed() * 3)
      for (let d = 0; d < n; d++) await db7.listingDailyStat.create({ data: { listingId: l.id, day: new Date(`${days[d]}T00:00:00Z`), views: Math.floor(seed() * 10), leads: 0 } })
    }
  }, 60_000)
  afterAll(async () => (await pg8()).close())

  const text = (field: string): W => {
    const s = pick(TEXT)
    const insensitive = seed() < 0.3 ? { mode: 'insensitive' } : {}
    switch (Math.floor(seed() * 11)) {
      case 0: return { [field]: s }
      case 1: return { [field]: { contains: s, ...insensitive } }
      case 2: return { [field]: { startsWith: s, ...insensitive } }
      case 3: return { [field]: { endsWith: s, ...insensitive } }
      case 4: return { [field]: { in: seed() < 0.2 ? [] : [s, pick(TEXT)] } }
      case 5: return { [field]: { notIn: seed() < 0.2 ? [] : [s, pick(TEXT)] } }
      case 6: return { [field]: { not: s } }
      case 7: return seed() < 0.5 ? { [field]: { not: { contains: s } } } : { [field]: { not: { contains: s, [pick(['startsWith', 'endsWith'])]: pick(TEXT) } } }
      case 8: return { [field]: { equals: s } }
      case 9: return { [field]: {} }
      default: return { [field]: { contains: s, not: pick(TEXT) } }
    }
  }
  const nullable = (field: string): W => {
    const r = seed()
    if (r < 0.15) return { [field]: null }
    if (r < 0.25) return { [field]: { not: null } }
    if (r < 0.3) return { [field]: { equals: null } }
    return text(field)
  }
  const leaf = (): W => {
    switch (Math.floor(seed() * 12)) {
      case 0: return text('city')
      case 1: return text('location')
      case 2: return nullable('district')
      case 3: return nullable('affiliateUrl')
      case 4: return nullable('subcategorySlug')
      case 5: return { status: seed() < 0.5 ? pick(STATUS) : { in: [pick(STATUS), pick(STATUS)] } }
      case 6: return { verified: seed() < 0.5 }
      case 7: return seed() < 0.6 ? { price: { [pick(['lt', 'lte', 'gt', 'gte'])]: Math.floor(seed() * 5) * 100 } } : { price: { not: { [pick(['lt', 'lte'])]: Math.floor(seed() * 5) * 100, [pick(['gt', 'gte'])]: Math.floor(seed() * 5) * 100 } } }
      case 8: return { createdAt: { [pick(['lt', 'gte'])]: new Date(Date.UTC(2026, 11, 1 + Math.floor(seed() * 20))) } }
      case 9: return nullable('verificationMethod')
      case 10: return { sellerId: { in: [pick(sellers), pick(sellers)] } }
      default: return { verificationMethod: { startsWith: 'licence:v1:' } }
    }
  }
  // avatarUrl is NULL on two sellers: NULL columns behind a to-one relation, under isNot and NOT (gate 2026-12-20).
  const sellerFilter = (): W => {
    const r = seed()
    if (r < 0.35) return { name: { contains: pick(['a', 'A', '%', 'Nội']), ...(seed() < 0.5 ? { mode: 'insensitive' } : {}) } }
    if (r < 0.5) return { verified: seed() < 0.5 }
    return nullable('avatarUrl')
  }
  // @db.Date compared with Dates that are NOT UTC midnight — mid-day UTC and +07 local midnight (gate 2026-12-20).
  const dayValue = () => pick([new Date(`${pick(days)}T00:00:00Z`), new Date(`${pick(days)}T15:30:00Z`), new Date(`${pick(days)}T00:00:00+07:00`), `${pick(days)}T09:00:00.000Z`])
  const statFilter = (): W => {
    const r = seed()
    if (r < 0.4) return { views: { gt: Math.floor(seed() * 10) } }
    if (r < 0.6) return { day: dayValue() }
    return { day: { [pick(['lt', 'lte', 'gt', 'gte'])]: dayValue() } }
  }
  const optional = (): W => {
    const take = { action: pick(['unpublish', 'restore', 'x']) }
    const link = { url: { contains: pick(['a.test', '_', 'x']) } }
    switch (Math.floor(seed() * 12)) {
      case 0: return { takedownOrder: null }
      case 1: return { takedownOrder: { is: null } }
      case 2: return { takedownOrder: { isNot: null } }
      case 3: return { takedownOrder: take }
      case 4: return { takedownOrder: { is: take } }
      case 5: return { takedownOrder: { isNot: take } }
      case 6: return { purchaseLink: null }
      case 7: return { purchaseLink: { isNot: null } }
      case 8: return { purchaseLink: link }
      case 9: return { purchaseLink: { isNot: link } }
      case 10: return seed() < 0.5 ? { takedownOrder: { action: undefined } } : pick<W>([{ takedownOrder: { action: {} } }, { purchaseLink: { url: {} } }, { takedownOrder: { is: { action: {} } } }, { purchaseLink: { isNot: { url: {} } } }])
      default: return { purchaseLink: { is: { url: undefined } } }
    }
  }
  const odd = (): W => {
    const s = pick(TEXT)
    switch (Math.floor(seed() * 8)) {
      case 0: return { title: { not: { contains: s }, mode: 'insensitive' } }
      case 1: return { title: { not: { startsWith: s }, mode: 'insensitive' } }
      case 2: return { title: { not: { endsWith: s }, mode: 'insensitive', contains: pick(TEXT) } }
      case 3: return { seller: { name: undefined } }
      case 4: return { city: undefined, location: { contains: undefined } }
      case 5: return { createdAt: { gte: new Date(Date.UTC(2026, 11, 1 + Math.floor(seed() * 20))).toISOString() } }
      case 6: return { NOT: { sellerId: undefined } }
      default: return { seller: { is: { name: undefined } } }
    }
  }
  // Several hops, and back to the same table (Listing → seller → listings; daily stat → its listing).
  const hops = (): W => {
    switch (Math.floor(seed() * 6)) {
      case 0: return { seller: { listings: { some: leaf() } } }
      case 1: return { seller: { is: { listings: { none: leaf() } } } }
      case 2: return { seller: { isNot: { listings: { every: leaf() } } } }
      case 3: return { dailyStats: { some: { listing: { city: pick(CITIES) } } } }
      case 4: return { NOT: { seller: sellerFilter() } }
      default: return { seller: { isNot: sellerFilter() } }
    }
  }
  const rel = (): W => {
    if (seed() < 0.25) return hops()
    if (seed() < 0.3) return optional()
    if (seed() < 0.2) return odd()
    switch (Math.floor(seed() * 8)) {
      case 0: return { seller: sellerFilter() }
      case 1: return { seller: { is: sellerFilter() } }
      case 2: return { seller: { isNot: sellerFilter() } }
      case 3: return { category: { slug: pick(['cars', 'a_b', 'x']) } }
      case 4: return { dailyStats: { some: statFilter() } }
      case 5: return { dailyStats: { none: statFilter() } }
      case 6: return { dailyStats: { every: statFilter() } }
      default: return { dailyStats: { some: {} } }
    }
  }
  // Empty pieces: Prisma 7 gives them meanings by position (from7.ts, NOTHING) — the generator must produce them.
  const empty = (): W => pick<W>([{}, { AND: [] }, { OR: [] }, { NOT: [] }, { NOT: {} }, { city: {} }, { district: { mode: 'insensitive' } },
    { seller: {} }, { seller: { name: {} } }, { seller: { OR: [] } }, { seller: { is: {} } }, { seller: { isNot: {} } }, { seller: { is: { OR: [{}] } } },
    { dailyStats: {} }, { dailyStats: { some: {} } }, { dailyStats: { none: { OR: [] } } }, { dailyStats: { every: {} } }, { OR: [{}] }, { AND: {} }])
  const tree = (depth: number): W => {
    const r = seed()
    if (seed() < 0.12) return empty()
    if (depth <= 0 || r < 0.35) return seed() < 0.8 ? leaf() : rel()
    const kids = () => Array.from({ length: Math.floor(seed() * 4) }, () => tree(depth - 1))
    if (r < 0.55) return { AND: kids() }
    if (r < 0.75) return { OR: kids() }
    if (r < 0.85) return { NOT: seed() < 0.5 ? tree(depth - 1) : kids() }
    return { ...leaf(), ...rel(), ...(seed() < 0.5 ? { OR: kids() } : {}) }
  }

  // Shapes measured one by one while working out Prisma 7's empty-filter rules (2026-12-20), kept as fixed cases.
  const fixed = (A: string): W[] => [
    { OR: [] }, { AND: [] }, { NOT: [] }, { sellerId: A, OR: [] }, { OR: [{ OR: [] }] }, { OR: [{}] }, { OR: [{ sellerId: A, OR: [] }] },
    { AND: [{ OR: [] }] }, { NOT: { OR: [] } }, { NOT: [{ OR: [] }] }, { city: { in: [] } }, { NOT: { city: { in: [] } } },
    { OR: [{ OR: [] }, { sellerId: A }] }, { AND: [{ AND: [{ OR: [] }] }] }, { NOT: {} }, { AND: [{}] }, { sellerId: A, AND: [{ OR: [] }] },
    { OR: [{ AND: [] }] }, { OR: [{ NOT: [] }] }, { OR: [{ sellerId: A }, {}] }, { OR: [{ OR: [{ sellerId: A }] }, { OR: [] }] }, { city: {} },
    { OR: [{ city: {} }] }, { OR: [{ city: { in: [] } }] }, { AND: [{ city: { in: [] } }] }, { seller: {} }, { OR: [{ seller: {} }] },
    { NOT: { AND: [] } }, { NOT: [{}] }, { OR: [{ NOT: {} }] }, { NOT: { sellerId: A, OR: [] } }, { AND: { OR: [] } }, { OR: [{ AND: [{ OR: [] }] }] },
    { AND: [{ sellerId: A }, { OR: [] }] }, { OR: [{ sellerId: A }, { OR: [] }] }, { NOT: [{ OR: [] }, { sellerId: A }] }, { OR: [{ city: { notIn: [] } }] },
    { OR: [{ dailyStats: { some: {} } }] }, { seller: { is: {} } }, { OR: [{ seller: { is: {} } }] }, { AND: [{ AND: [] }], OR: [{ sellerId: A }] },
    { AND: [{ OR: [{}] }] }, { OR: [{ OR: [{}] }, { sellerId: A }] }, { NOT: { OR: [{}] } }, { OR: [{}], sellerId: A }, { seller: { is: { OR: [] } } },
    { seller: { is: { OR: [{}] } } }, { seller: { OR: [] } }, { AND: {} }, { NOT: { OR: [{ sellerId: A }, {}] } }, { OR: [{ AND: [{ OR: [{}] }] }, { sellerId: A }] },
    { AND: [{ OR: [{}] }], sellerId: A }, { seller: { isNot: { OR: [] } } }, { seller: { isNot: {} } }, { OR: [{ seller: { isNot: {} } }] }, { NOT: { seller: {} } },
    { AND: [{ OR: [] }, { OR: [] }] }, { OR: [{ OR: [] }] }, { NOT: { OR: [] }, sellerId: A }, { NOT: [{}, { sellerId: A }] },
    // A nested `not` holding SEVERAL operators (gate 2026-12-20): one NOT around all, or each negated and AND-ed?
    { price: { not: { gte: 100, lte: 300 } } }, { title: { not: { contains: 'a', startsWith: 'H' } } }, { district: { not: { in: ['Q1', 'ab'], contains: 'Q' } } },
    { price: { not: { gt: 100, lt: 300 } }, city: { not: { startsWith: 'H', endsWith: 'i' } } }, { NOT: { price: { not: { gte: 100, lte: 300 } } } },
    // An empty nested `not`, and one whose operators are all undefined; ISO strings with a +07:00 offset (gate 2026-12-20).
    { district: { not: {} } }, { OR: [{ district: { not: {} } }] }, { district: { not: { contains: undefined } } }, { NOT: { city: { not: {} } } },
    { createdAt: { gte: '2026-12-10T00:00:00+07:00' } }, { createdAt: { lt: '2026-12-10T06:59:59+07:00' } },
    { dailyStats: { some: { day: '2026-12-10T00:00:00+07:00' } } }, { dailyStats: { some: { day: { gt: '2026-12-10T05:00:00+07:00' } } } },
    // Exactly what scopedListingWhere (edition-scope.ts, ScopeFragment) wraps every listing read in: { AND: [where, ...parts] }
    // with parts `{ sellerId: { in?, notIn } }` (notIn may be empty) and `{ categoryId: { not: id } }` (gate 2026-12-20).
    { AND: [{ sellerId: A }, { sellerId: { notIn: [] } }, { categoryId: { not: catId } }] },
    { AND: [{ status: 'active' }, { sellerId: { notIn: [A] } }, { categoryId: { not: catId } }] },
    { AND: [{ OR: [{ verified: false }, { status: { not: 'active' } }] }, { sellerId: { in: [A], notIn: [] } }] },
    { AND: [{}, { sellerId: { in: [], notIn: [A] } }, { categoryId: { not: catId } }] }, { AND: [{ seller: { id: A } }, { categoryId: { not: catId } }] },
  ]

  it('600 random filter trees (and every measured edge shape) return the same ids on Prisma 7 and through where8From7 on Prisma 8', async () => {
    const { db7, db8 } = await pg8()
    let nonEmpty = 0
    seed = rng(BASE + 1)
    // The +07:00 day cases discriminate only if a stat sits on 10 December (+07 midnight is 9 December in UTC).
    expect(await db7.listingDailyStat.count({ where: { day: new Date('2026-12-10T00:00:00Z') } })).toBeGreaterThan(0)
    const trees = [...fixed(sellers[0]!), ...Array.from({ length: 600 }, () => tree(3))]
    for (let i = 0; i < trees.length; i++) {
      const w = trees[i]!
      const want = (await db7.listing.findMany({ where: w as never, select: { id: true } })).map((r) => r.id).sort()
      const got = (await db8.orm.public.Listing.where(where8From7('Listing', w) as never).select('id').all()).map((r: { id: string }) => r.id).sort()
      if (want.length && want.length < 48) nonEmpty++
      expect(got, `tree #${i}: ${JSON.stringify(w)}`).toEqual(want)
    }
    expect(nonEmpty).toBeGreaterThan(150) // the trees discriminate: most return some rows, not all or none
  }, 120_000)

  it('300 random trees on Seller — every / none / some over listings, NULL columns included — match Prisma 7', async () => {
    const { db7, db8 } = await pg8()
    seed = rng(BASE + 2)
    const listingFilter = (): W => pick<W>([nullable('district'), nullable('affiliateUrl'), text('city'), { verified: seed() < 0.5 }, {}, { OR: [] }])
    const sellerTree = (depth: number): W => {
      const r = seed()
      if (depth <= 0 || r < 0.4) return { listings: { [pick(['some', 'none', 'every'])]: listingFilter() } }
      const kids = () => Array.from({ length: Math.floor(seed() * 3) }, () => sellerTree(depth - 1))
      if (r < 0.6) return { AND: kids() }
      if (r < 0.8) return { OR: kids() }
      return { NOT: sellerTree(depth - 1), ...(seed() < 0.5 ? { name: { contains: pick(['a', 'A', '%']) } } : {}) }
    }
    for (let i = 0; i < 300; i++) {
      const w = sellerTree(2)
      const want = (await db7.seller.findMany({ where: w as never, select: { id: true } })).map((r) => r.id).sort()
      const got = (await db8.orm.public.Seller.where(where8From7('Seller', w) as never).select('id').all()).map((r: { id: string }) => r.id).sort()
      expect(got, `seller tree #${i}: ${JSON.stringify(w)}`).toEqual(want)
    }
  }, 120_000)

  it('is typed by its model: a Listing filter does not fit Seller', async () => {
    const { db8 } = await pg8()
    // @ts-expect-error — the compiler's predicate is Where8<'Listing'>, not Seller's
    const wrong = () => db8.orm.public.Seller.where(where8From7('Listing', { verified: true }))
    expect(typeof wrong).toBe('function')
  })

  it('refuses what it does not cover instead of guessing', () => {
    const m = new Proxy({}, { get: () => new Proxy({}, { get: () => () => ({}) }) })
    expect(() => where8From7('Listing', { title: { search: 'x' } })(m as never, {} as never)).toThrow(/"search" is not covered/)
    expect(() => where8From7('Listing', { nope: 1 })(m as never, {} as never)).toThrow(/neither a field nor a relation/)
    expect(() => where8From7('School', { districts: { has: 'x' } })(m as never, {} as never)).toThrow(/list field/)
    expect(() => where8From7('Nope' as never, {})).toThrow(/no model Nope/)
    // mode 'insensitive' beside anything but the LIKE operators (and a nested not of them) — gate 2026-12-20
    for (const f of [{ in: ['a'] }, { not: 'a' }, { lt: 'a' }, { equals: 'a' }, { not: { equals: 'a' } }]) {
      expect(() => where8From7('Listing', { title: { ...f, mode: 'insensitive' } })(m as never, {} as never), JSON.stringify(f)).toThrow(/is not covered/)
    }
    expect(() => where8From7('AdCreative', { scores: { equals: 1 } })(m as never, {} as never)).toThrow(/JSON field/)
    class DbNullLike {}
    expect(() => where8From7('Listing', { district: new DbNullLike() })(m as never, {} as never)).toThrow(/DbNullLike value is not covered/)
    // Non-object members of logical and relation operators: Prisma 7 refuses them; read as {} they would drop a condition.
    for (const w of [{ AND: [false] }, { OR: [true] }, { NOT: 0 }, { NOT: [new Date()] }, { seller: { is: false } }, { seller: { isNot: 1 } },
      { dailyStats: { some: true } }, { dailyStats: { none: false } }, { dailyStats: { every: 'x' } }, { AND: [null] }]) {
      expect(() => where8From7('Listing', w as never)(m as never, {} as never), JSON.stringify(w)).toThrow(/is not a filter/)
    }
    expect(() => where8From7('Listing', { title: { contains: 'a', mode: 'INSENSITIVE' } })(m as never, {} as never)).toThrow(/is not a mode/)
    expect(() => where8From7('Listing', { title: { not: { contains: 'visa', mode: 'insensitive' } } })(m as never, {} as never)).toThrow(/mode inside "not"/)
    expect(() => where8From7('Listing', null as never)(m as never, {} as never)).toThrow(/null is not a filter/)
    // Operands that do not fit the column, and date strings without an offset (local-time ambiguity) — Prisma 7 refuses them.
    for (const w of [{ verified: 'true' }, { price: '100' }, { price: { gt: '1' } }, { title: 1 }, { createdAt: '2026-12-01' },
      { createdAt: { gte: '2026-12-01T00:00:00' } }, { createdAt: { lt: '12/1/2026' } }, { createdAt: { gt: new Date('nope') } }, { status: { in: ['a', 2] } }]) {
      expect(() => where8From7('Listing', w as never)(m as never, {} as never), JSON.stringify(w)).toThrow(/does not fit the column/)
    }
    // …and inside every operator (gate 2026-12-20): a field reference or DbNull must never become a value.
    const ref = new DbNullLike()
    for (const f of [{ equals: ref }, { not: ref }, { lt: ref }, { in: ['a', ref] }, { notIn: [ref] }, { contains: ref }, { startsWith: null }, { endsWith: 1 }, { in: 'a' }]) {
      expect(() => where8From7('Listing', { district: f })(m as never, {} as never), JSON.stringify(f)).toThrow(/operand|takes a/)
    }
  })
})
