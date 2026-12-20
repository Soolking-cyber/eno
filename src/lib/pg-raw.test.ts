// The Mac runs at +07 and the box at UTC: plain pg reads `timestamp` in the PROCESS time zone, so this file runs in
// Vietnam's to prove pg-raw does not (plan review 2026-12-20, defect 4). Set before any Date is made.
process.env.TZ = 'Asia/Ho_Chi_Minh'

import { afterAll, beforeEach, describe, expect, it } from 'vitest'
import { pg8 } from '@/test/pg8'
import { isUniqueViolation, sqlState, violatedConstraint } from './db-errors'
import { empty, join, pgExecute, pgQuery, pgTransaction, raw, sql } from './pg-raw'

// ── src/lib/pg-raw.ts — run-time-assembled SQL on the shared pool, with Prisma 7's raw values ───────────────────────────
describe('pg-raw', () => {
  beforeEach(async () => (await pg8()).reset())
  afterAll(async () => (await pg8()).close())

  it('composes like Prisma.sql: values become $n, pieces splice in, raw is text, empty is nothing', () => {
    const where = sql`kind = ${'k'} AND slug IN (${join(['a', 'b'])})`
    const q = sql`SELECT id FROM "School" WHERE ${where} ${raw('ORDER BY slug DESC')}${empty} LIMIT ${5}`.toQuery()
    expect(q.text).toBe('SELECT id FROM "School" WHERE kind = $1 AND slug IN ($2, $3) ORDER BY slug DESC LIMIT $4')
    expect(q.values).toEqual(['k', 'a', 'b', 5])
    expect(() => join([])).toThrow(/empty list/)
  })

  it('reads timestamp and count(*) as Prisma 7 does, whatever the process time zone', async () => {
    const t = await pg8()
    const at = new Date('2026-12-20T00:00:00.000Z')
    await t.db8.orm.public.School.create({ slug: 's1', name: 'A', kind: 'k', createdAt: at })
    const [row] = await pgQuery<{ createdAt: Date; n: bigint }>(sql`SELECT "createdAt", count(*) OVER () AS n FROM "School"`, t.pool)
    expect(row!.createdAt.toISOString()).toBe('2026-12-20T00:00:00.000Z')
    expect(row!.n).toBe(BigInt(1))
    const p7 = await t.db7.$queryRaw<{ createdAt: Date; n: bigint }[]>`SELECT "createdAt", count(*) OVER () AS n FROM "School"`
    expect(p7[0]).toEqual(row)
  })

  it('a Date parameter lands in a timestamp column as UTC, as Prisma 7 writes it', async () => {
    const t = await pg8()
    await t.db8.orm.public.School.create({ slug: 's2', name: 'A', kind: 'k' })
    const at = new Date('2026-01-02T03:04:05.006Z')
    expect(await pgExecute(sql`UPDATE "School" SET "createdAt" = ${at} WHERE slug = ${'s2'}`, t.pool)).toBe(1)
    expect((await t.db8.orm.public.School.where({ slug: 's2' }).first())!.createdAt.toISOString()).toBe(at.toISOString())
  })

  it('the unsafe form takes text and values', async () => {
    const t = await pg8()
    await t.db8.orm.public.School.create({ slug: 's3', name: 'A', kind: 'k' })
    expect(await pgQuery<{ slug: string }>({ text: 'SELECT slug FROM "School" WHERE kind = $1', values: ['k'] }, t.pool)).toEqual([{ slug: 's3' }])
  })

  it('pgTransaction commits on return, rolls back on a throw', async () => {
    const t = await pg8()
    await pgTransaction(async (c) => { await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('x1', 'c1', 'A', 'k', now())`, c) }, { pool: t.pool })
    await expect(pgTransaction(async (c) => {
      await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('x2', 'c2', 'A', 'k', now())`, c)
      throw new Error('boom')
    }, { pool: t.pool })).rejects.toThrow('boom')
    expect((await pgQuery<{ slug: string }>(sql`SELECT slug FROM "School" ORDER BY slug`, t.pool)).map((r) => r.slug)).toEqual(['c1'])
  })

  it('a pg unique violation is recognised like the clients\' ones', async () => {
    const t = await pg8()
    await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('y1', 'd1', 'A', 'k', now())`, t.pool)
    const e = await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('y2', 'd1', 'A', 'k', now())`, t.pool).catch((x: unknown) => x)
    expect(isUniqueViolation(e)).toBe(true)
    expect(sqlState(e)).toBe('23505')
    expect(violatedConstraint(e)).toBe('School_slug_key')
    const p7 = await t.db7.school.create({ data: { slug: 'd1', name: 'A', kind: 'k' } }).catch((x: unknown) => x)
    expect(isUniqueViolation(p7)).toBe(true)
    // Prisma 7 RAW failures are P2010 with the SQLSTATE deep in the driver adapter's cause (gate 2026-12-20).
    const p7raw = await t.db7.$executeRaw`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('y3', 'd1', 'A', 'k', now())`.catch((x: unknown) => x)
    expect((p7raw as { code?: string }).code).toBe('P2010')
    expect(isUniqueViolation(p7raw)).toBe(true)
    expect(sqlState(p7raw)).toBe('23505')
  })

  it('⛔ a callback that catches a failed statement does not report its writes as saved', async () => {
    const t = await pg8()
    await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('c1', 'c1', 'A', 'k', now())`)
    await expect(pgTransaction(async (c) => {
      await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('c2', 'c2', 'B', 'k', now())`, c)
      await pgExecute(sql`INSERT INTO "School" (id, slug, name, kind, "updatedAt") VALUES ('c3', 'c1', 'C', 'k', now())`, c).catch(() => null)
      return 'ok'
    }, { pool: t.pool })).rejects.toThrow(/aborted \(COMMIT answered ROLLBACK\)/)
    expect((await pgQuery<{ id: string }>(sql`SELECT id FROM "School" ORDER BY id`)).map((r) => r.id)).toEqual(['c1'])
  })

  it('Dates inside array parameters and timestamp[] / date[] / int8[] results are UTC, as Prisma 7', async () => {
    const d = new Date('2026-12-20T00:30:00Z') // 07:30 at +07: a local-time conversion would land on another value
    const [row] = await pgQuery<{ hit: boolean; ts: Date[]; ds: Date[]; ns: bigint[] }>(sql`
      SELECT ${'2026-12-20 00:30:00'}::timestamp = ANY(${[d]}::timestamp[]) AS hit,
             ARRAY[${d}::timestamp, NULL] AS ts,
             ARRAY['2026-12-20'::date] AS ds,
             ARRAY[9007199254740993::int8] AS ns`)
    expect(row!.hit).toBe(true)
    expect(row!.ts[0]!.toISOString()).toBe('2026-12-20T00:30:00.000Z')
    expect(row!.ts[1]).toBeNull()
    expect(row!.ds[0]!.toISOString()).toBe('2026-12-20T00:00:00.000Z')
    expect(row!.ns[0]).toBe(BigInt('9007199254740993'))
  })

  it('⛔ under vitest it runs on the harness database only — never the shared pool built from DATABASE_URL', async () => {
    const g = globalThis as { enoPgRawTestPool?: unknown; enoPgPool?: unknown }
    const harness = g.enoPgRawTestPool
    const shared = g.enoPgPool
    try {
      g.enoPgPool = { query: () => { throw new Error('the shared pool was used') } }
      delete g.enoPgRawTestPool
      await expect(pgQuery(sql`SELECT 1`)).rejects.toThrow(/no test database/)
      g.enoPgRawTestPool = harness
      expect(await pgQuery<{ one: number }>(sql`SELECT 1 AS one`)).toEqual([{ one: 1 }])
    } finally {
      g.enoPgRawTestPool = harness
      g.enoPgPool = shared
    }
  })
})
