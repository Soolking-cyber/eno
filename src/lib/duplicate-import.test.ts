import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The read runs on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the query.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The edition scope, in the shape the real scopedListingWhere returns (the desk and the teachers category excluded); its
// own tests cover what it adds — here it proves the read applies it.
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: Record<string, unknown>) => ({ AND: [w, { sellerId: { notIn: ['desk'] } }, { categoryId: { not: 'teachers' } }] }),
}))
const { isDuplicateImport, DUPLICATE_IMPORT_SQL } = await import('./duplicate-import')
const { scopedListingWhere } = await import('@/lib/edition-scope')
const { isThinImport } = await import('@/lib/thin-import')
type Row = Parameters<typeof isDuplicateImport>[0]

const AT = new Date('2026-11-20T00:00:00Z')
const BEFORE = new Date('2026-11-19T00:00:00Z')
const LONG = 'x'.repeat(400)
const row: Row = { id: 'cm2', sellerId: 's1', externalId: 'partner:42', title: '2-bedroom villa · Victoria Village', price: 19_340_000, description: LONG, createdAt: AT }

/** A listing row: by default a live import of s1, older than `row`, repeating nothing. */
const seed = async (id: string, over: Record<string, unknown> = {}) => {
  const { db7 } = await pg8()
  await db7.listing.create({
    data: {
      id, sellerId: 's1', categoryId: 'rentals', externalId: `partner:${id}`, title: `Other ${id}`, price: 1, description: `other ${id} ${'y'.repeat(300)}`,
      verified: true, status: 'active', location: 'l', city: 'c', images: '[]', createdAt: BEFORE, ...over,
    },
  })
}

beforeEach(async () => {
  const { db7, reset } = await pg8()
  await reset()
  await db7.category.createMany({
    data: [
      { id: 'rentals', name: 'Rentals', nameVi: 'Cho thuê', slug: 'rentals', icon: 'i', color: 'c' },
      { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
    ],
  })
  await db7.seller.createMany({ data: [{ id: 's1', name: 'S1' }, { id: 's2', name: 'S2' }, { id: 'desk', name: 'Desk' }] })
  await seed('cm2', { externalId: row.externalId, title: row.title, price: row.price, description: row.description, createdAt: row.createdAt })
}, 60_000) // the first pg8() of the file starts the database
afterAll(async () => (await pg8()).close())

describe('isDuplicateImport', () => {
  it('a member post is never a repeat, and is not even looked up', async () => {
    const { pool } = await pg8()
    await seed('cm1', { title: row.title, price: row.price })
    let reads = 0
    const count = () => { reads++ }
    pool.on('acquire', count)
    try {
      expect(await isDuplicateImport({ ...row, externalId: null })).toBe(false)
      expect(await isDuplicateImport({ ...row, externalId: 'fb:123' })).toBe(false)
      expect(reads).toBe(0)
    } finally { pool.off('acquire', count) }
  })

  it('an import is a repeat when an older live listing of its seller has its title at its price, or its description', async () => {
    await seed('cm1', { title: row.title, price: row.price })
    expect(await isDuplicateImport(row)).toBe(true)
    const { db7 } = await pg8()
    await db7.listing.update({ where: { id: 'cm1' }, data: { title: row.title, price: row.price + 1 } }) // same title, another price
    expect(await isDuplicateImport(row)).toBe(false)
    await db7.listing.update({ where: { id: 'cm1' }, data: { title: 'Another title', price: 5, description: row.description } }) // same description
    expect(await isDuplicateImport(row)).toBe(true)
  })

  it('the oldest copy is not a repeat', async () => {
    await seed('cm1', { title: row.title, price: row.price })
    expect(await isDuplicateImport({ ...row, id: 'cm1', externalId: 'partner:cm1', createdAt: BEFORE })).toBe(false)
  })

  it('the same instant: the smaller id is the older', async () => {
    await seed('cm1', { title: row.title, price: row.price, createdAt: AT })
    await seed('cm3', { title: row.title, price: row.price, createdAt: AT })
    expect(await isDuplicateImport({ ...row, id: 'cm1', externalId: 'partner:cm1' })).toBe(false)
    expect(await isDuplicateImport(row)).toBe(true) // cm1 < cm2
  })

  it('⛔ an older copy that is thin (noindex itself) does not push this one out: the group keeps an indexed page', async () => {
    await seed('cm1', { title: row.title, price: row.price, description: 'short' })
    expect(await isDuplicateImport(row)).toBe(false)
  })

  it('an empty description is never matched as the same description', async () => {
    await seed('cm1', { description: '' })
    expect(await isDuplicateImport({ ...row, description: '' })).toBe(false)
  })

  it('⛔ …so 25+ empty-description listings cannot crowd a real repeat out of the 25 rows read (gate 2026-12-20)', async () => {
    // Without the `row.description ?` guard the filter also matches every empty description: these 30 come first in the
    // table, fill the unordered LIMIT 25, and the real repeat (same title at the same price) is never read.
    for (let i = 0; i < 30; i++) await seed(`ce${String(i).padStart(2, '0')}`, { description: '' })
    await seed('cm1', { title: row.title, price: row.price })
    expect(await isDuplicateImport({ ...row, description: '' })).toBe(true)
  })

  it.each([
    ['another seller', { sellerId: 's2' }],
    ['not verified', { verified: false }],
    ['not active', { status: 'sold' }],
    ['a link-out (affiliateUrl)', { affiliateUrl: 'https://example.com/x' }],
    ['a member post', { externalId: null }],
    ['a Facebook import', { externalId: 'fb:9' }],
    ['outside the edition scope: the desk', { sellerId: 'desk' }],
    ['outside the edition scope: a teacher', { categoryId: 'teachers' }],
    ['newer', { createdAt: new Date('2026-11-21T00:00:00Z') }],
  ])('an older copy that is %s does not count', async (_, over) => {
    await seed('cm1', { title: row.title, price: row.price, ...over })
    expect(await isDuplicateImport(row)).toBe(false)
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    await seed('cm1', { title: row.title, price: row.price, createdAt: AT })
    await seed('cm0', { title: row.title, price: row.price, description: 'short', createdAt: BEFORE })
    await seed('cm4', { description: LONG, createdAt: new Date('2026-11-22T00:00:00Z') })
    await seed('cm5', { sellerId: 's2', title: row.title, price: row.price })
    await seed('cm6', { description: '', createdAt: new Date('2026-11-23T00:00:00Z') })
    await seed('cm7', { description: '', createdAt: new Date('2026-11-24T00:00:00Z') })
    await seed('cm8', { externalId: 'fb:8', title: row.title, price: row.price })
    const all = await db7.listing.findMany({ select: { id: true, sellerId: true, externalId: true, title: true, price: true, description: true, createdAt: true } })
    const answers: boolean[] = []
    for (const r of all) {
      const p7 = !r.externalId || r.externalId.startsWith('fb:') ? [] : await db7.listing.findMany({
        where: await scopedListingWhere({
          sellerId: r.sellerId, id: { not: r.id }, verified: true, status: 'active', affiliateUrl: null, externalId: { not: null },
          NOT: { externalId: { startsWith: 'fb:' } },
          AND: [
            { OR: [{ createdAt: { lt: r.createdAt } }, { createdAt: r.createdAt, id: { lt: r.id } }] },
            { OR: [{ title: r.title, price: r.price }, ...(r.description ? [{ description: r.description }] : [])] },
          ],
        }),
        select: { externalId: true, description: true },
        take: 25,
      })
      const got = await isDuplicateImport(r)
      expect(got, r.id).toBe(p7.some((o) => !isThinImport(o)))
      answers.push(got)
    }
    expect(answers).toContain(true)
    expect(answers).toContain(false)
  })

  it('the sitemap SQL states the same rule', () => {
    const sql = DUPLICATE_IMPORT_SQL.sql.replace(/\s+/g, ' ')
    expect(sql).toContain('o."sellerId" = l."sellerId"')
    expect(sql).toContain('o.verified AND o.status = \'active\'')
    expect(sql).toContain('o."affiliateUrl" IS NULL AND o."externalId" IS NOT NULL AND o."externalId" NOT LIKE \'fb:%\'')
    expect(sql).toContain('length(o.description) >=')
    expect(sql).toContain('(o.title = l.title AND o.price = l.price) OR (l.description <> \'\' AND o.description = l.description)')
  })
})
