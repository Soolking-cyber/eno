import { afterAll, beforeEach, describe, expect, it } from 'vitest'
import pg from 'pg'
import { pg8 } from './pg8'

afterAll(async () => (await pg8()).close())

// ── Prisma 7 → 8 behaviours the port relies on, measured on a real Postgres (src/test/pg8.ts) ──────────────────────────
describe('Prisma 8 semantics the port depends on', () => {
  beforeEach(async () => (await pg8()).reset())

  it('@updatedAt: set on create AND moved forward by an ORM update', async () => {
    const { db8 } = await pg8()
    const s = await db8.orm.public.School.create({ slug: 's1', name: 'A', kind: 'k' })
    expect(s.updatedAt).toBeInstanceOf(Date)
    await new Promise((r) => setTimeout(r, 15))
    const u = await db8.orm.public.School.where({ id: s.id }).updateFirst({ name: 'B' })
    expect(u!.updatedAt.getTime()).toBeGreaterThan(s.updatedAt.getTime())
  })

  it('updateAll (updateMany) also moves @updatedAt', async () => {
    const { db8 } = await pg8()
    const s = await db8.orm.public.School.create({ slug: 's2', name: 'A', kind: 'k' })
    await new Promise((r) => setTimeout(r, 15))
    await db8.orm.public.School.where({ kind: 'k' }).updateAll({ name: 'C' })
    const after = await db8.orm.public.School.where({ id: s.id }).first()
    expect(after!.updatedAt.getTime()).toBeGreaterThan(s.updatedAt.getTime())
  })

  it('Promise.all of reads inside a transaction', async () => {
    const { db8 } = await pg8()
    await db8.orm.public.School.create({ slug: 's3', name: 'A', kind: 'k' })
    const r = await db8.transaction(async (tx) => Promise.all([
      tx.orm.public.School.aggregate((a) => ({ n: a.count() })),
      tx.orm.public.School.where({ slug: 's3' }).first(),
    ]))
    expect(r[0].n).toBe(1)
    expect(r[1]!.slug).toBe('s3')
  })

  it('isolation level: SET TRANSACTION as the first statement of db8.transaction', async () => {
    const { db8 } = await pg8()
    const level = await db8.transaction(async (tx) => {
      await tx.execute(tx.raw.sql`SET TRANSACTION ISOLATION LEVEL SERIALIZABLE`.affectedCount().build())
      const rows = await tx.query(tx.raw.sql`SELECT current_setting('transaction_isolation') AS l`.returnsRow({ l: 'pg/text@1' }).build())
      return rows[0]!.l
    })
    expect(level).toBe('serializable')
  })

  it('String[] columns and their default', async () => {
    const { db8 } = await pg8()
    const s = await db8.orm.public.School.create({ slug: 's4', name: 'A', kind: 'k', districts: ['d1', 'd3'] })
    expect(s.districts).toEqual(['d1', 'd3'])
    expect((await db8.orm.public.School.create({ slug: 's5', name: 'A', kind: 'k' })).curricula).toEqual([])
  })
})

// ── Plan review 2026-12-20, defects 2 and 7: what the conversion table must say ──────────────────────────────────────────
describe('guarded writes, cursors and LIKE patterns', () => {
  beforeEach(async () => (await pg8()).reset())

  it('updateFirst drops the filter after choosing a row; updateAll keeps it in ONE UPDATE (the guarded-write form)', async () => {
    const t = await pg8()
    await t.db8.orm.public.School.create({ slug: 'g1', name: 'A', kind: 'k' })
    const seen: string[] = []
    const proto = pg.Client.prototype as unknown as { query: (...a: unknown[]) => unknown }
    const orig = proto.query
    proto.query = function (this: unknown, q: unknown, ...rest: unknown[]) {
      seen.push(typeof q === 'string' ? q : String((q as { text?: string })?.text ?? ''))
      return orig.call(this, q, ...rest)
    }
    try {
      const rows = await t.db8.orm.public.School.where({ slug: 'g1', kind: 'other' }).updateAll({ name: 'B' })
      expect(rows).toEqual([]) // the guard held: nothing matched, nothing changed
      const updates = seen.filter((q) => /^\s*UPDATE/i.test(q))
      expect(updates).toHaveLength(1)
      expect(updates[0]).toMatch(/WHERE[\s\S]*"slug" = [\s\S]*"kind" = /)
      expect(seen.some((q) => /^\s*SELECT/i.test(q))).toBe(false)
      seen.length = 0
      await t.db8.orm.public.School.where({ slug: 'g1', kind: 'k' }).updateFirst({ name: 'C' })
      // updateFirst: a SELECT picks the row, then UPDATE … WHERE id — the rest of the filter is not re-checked.
      expect(seen.filter((q) => /^\s*(SELECT|UPDATE)/i.test(q)).map((q) => q.trim().split(/\s/)[0]!.toUpperCase())).toEqual(['SELECT', 'UPDATE'])
      const where = /\bWHERE\b([\s\S]*?)(?:\bRETURNING\b|$)/i.exec(seen.find((q) => /^\s*UPDATE/i.test(q))!)![1]!
      expect(where).toMatch(/"id" = /)
      expect(where).not.toMatch(/"kind"/)
    } finally {
      proto.query = orig
    }
    expect((await t.db8.orm.public.School.where({ slug: 'g1' }).first())!.name).toBe('C')
  })

  it('cursor is exclusive: Prisma 7 `cursor + skip: 1` is Prisma 8 `cursor` alone', async () => {
    const t = await pg8()
    for (const slug of ['s1', 's2', 's3', 's4']) await t.db8.orm.public.School.create({ slug, name: 'A', kind: 'k' })
    const p7 = await t.db7.school.findMany({ cursor: { slug: 's1' }, skip: 1, take: 2, orderBy: { slug: 'asc' }, select: { slug: true } })
    const p8 = await t.db8.orm.public.School.orderBy((s) => s.slug.asc()).cursor({ slug: 's1' }).limit(2).select('slug').all()
    expect(p8).toEqual(p7)
  })

  it('Prisma 7 `contains` does NOT escape % and _ — the port keeps that (parity), using like with the raw value', async () => {
    const t = await pg8()
    for (const name of ['a%b', 'a_b', 'axb', 'plain']) await t.db8.orm.public.School.create({ slug: name, name, kind: 'k' })
    for (const needle of ['%', '_', 'a_', 'x']) {
      const p7 = (await t.db7.school.findMany({ where: { name: { contains: needle } }, select: { name: true }, orderBy: { name: 'asc' } })).map((r) => r.name)
      const p8 = (await t.db8.orm.public.School.where((s) => s.name.like(`%${needle}%`)).orderBy((s) => s.name.asc()).select('name').all()).map((r) => r.name)
      expect(p8, needle).toEqual(p7)
    }
  })

})
