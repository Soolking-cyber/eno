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

  it('⛔ a statement error CAUGHT inside a transaction aborts it, yet the transaction RESOLVES — both clients (gate 2026-12-20)', async () => {
    // Postgres answers the COMMIT of an aborted transaction with ROLLBACK, and neither Prisma 7 nor Prisma 8 checks: the
    // callback's value comes back and NOTHING it wrote is saved. Parity, measured — so a port keeps it, and the guide's
    // rule stands: never catch a failed statement inside a transaction and carry on. Use a savepoint (next test).
    const { db8, db7, pool, reset } = await pg8()
    await reset()
    await db8.orm.public.School.create({ slug: 'a1', name: 'A', kind: 'k' })
    const r8 = await db8.transaction(async (tx) => {
      await tx.orm.public.School.create({ slug: 'a2', name: 'B', kind: 'k' })
      await tx.orm.public.School.create({ slug: 'a1', name: 'C', kind: 'k' }).catch(() => null)
      return 'resolved'
    })
    const r7 = await db7.$transaction(async (tx) => {
      await tx.school.create({ data: { slug: 'a3', name: 'B', kind: 'k' } })
      await tx.school.create({ data: { slug: 'a1', name: 'C', kind: 'k' } }).catch(() => null)
      return 'resolved'
    })
    expect([r8, r7]).toEqual(['resolved', 'resolved'])
    expect((await pool.query('SELECT slug FROM "School" ORDER BY slug')).rows.map((r) => r.slug)).toEqual(['a1'])
  })

  it('the right way to try a write inside a transaction: a nested tx.transaction is a SAVEPOINT', async () => {
    const { db8, pool, reset } = await pg8()
    await reset()
    await db8.orm.public.School.create({ slug: 'b1', name: 'A', kind: 'k' })
    const dup = await db8.transaction(async (tx) => {
      await tx.orm.public.School.create({ slug: 'b2', name: 'B', kind: 'k' })
      const r = await tx.transaction(async (sp) => sp.orm.public.School.create({ slug: 'b1', name: 'C', kind: 'k' })).then(() => false, () => true)
      await tx.orm.public.School.create({ slug: 'b3', name: 'D', kind: 'k' })
      return r
    })
    expect(dup).toBe(true)
    expect((await pool.query('SELECT slug FROM "School" ORDER BY slug')).rows.map((r) => r.slug)).toEqual(['b1', 'b2', 'b3'])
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

  it('⛔ an undefined value: the object form would DROP the condition (first row!) — db8 throws; callbacks match nothing (gate 2026-12-20)', async () => {
    const t = await pg8()
    for (const slug of ['a', 'b']) await t.db8.orm.public.School.create({ slug, name: slug, kind: 'k' })
    const none = undefined as unknown as string
    // Prisma 8 itself returns the first row here (measured 2026-12-20); createDb8's guard (db8-client.ts) refuses it, in
    // the client and in a transaction alike, so a port of findUnique cannot read another person's row on a bad input.
    expect(() => t.db8.orm.public.School.where({ slug: none })).toThrow(/would drop the condition/)
    await expect(t.db8.transaction(async (tx) => tx.orm.public.School.where({ slug: none }).first())).rejects.toThrow(/would drop the condition/)
    expect(await t.db8.orm.public.School.where({ slug: 'a' }).select('slug').first()).toEqual({ slug: 'a' }) // defined: untouched
    expect(() => t.db8.orm.public.School.where({})).toThrow(/empty filter/) // `.where(id ? { id } : {})` would read any row
    expect(() => t.db8.orm.public.School.where(undefined as never)).toThrow() // Prisma 8's own refusal
    expect(await t.db8.orm.public.School.where((s) => s.slug.eq(none)).select('slug').first()).toBeNull()
    // Prisma 7 for comparison: findUnique refused, findFirst dropped it too (where8From7 mirrors findMany/findFirst).
    await expect(t.db7.school.findUnique({ where: { slug: none } })).rejects.toThrow()
    expect(await t.db7.school.findFirst({ where: { slug: none } })).not.toBeNull()
  })

})
