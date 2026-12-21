// REAL-POSTGRES integration for the rent reference store (task 21). Runs only with ENO_IT_DATABASE_URL pointing at a scratch DB whose NAME
// ends in `_it` (never the :5433 tunnel); needs scripts/rent-reference-ddl.mjs applied.
//   ENO_IT_DATABASE_URL=postgresql://postgres@127.0.0.1:5544/eno_growth_it bunx --bun vitest run src/lib/rent-reference-store.it.test.ts
import { afterAll, beforeAll, describe, expect, it } from 'vitest'
import pg from 'pg'
import type { Sql } from './outcome-store'
import { buildReferenceAggregate, referenceCsv, type RefInputRow } from './rent-reference'
import { approvalHistory, approveRevision, approvedRevision, currentApproved, getRevision, latestRevision, saveRevision } from './rent-reference-store'

const URL_ = process.env.ENO_IT_DATABASE_URL
const nameOk = (() => { try { return !!URL_ && /_it$/.test(new URL(URL_).pathname.replace(/^\//, '')) && !URL_.includes(':5433') } catch { return false } })()
const run = nameOk ? describe : describe.skip

let seq = 0
const row = (over: Partial<RefInputRow> = {}): RefInputRow => ({
  id: `it-${++seq}`, price: 10_000_000 + seq * 1000, priceUnit: 'VND/month', currency: '₫', listingType: 'rent', subcategorySlug: 'apartment-rental',
  district: 'Quận 1', areaM2: 40, sellerId: `m-${seq}`, attributes: '{"bedrooms":"1"}', affiliateUrl: null, postedAt: null, status: 'active', verified: true, ...over,
})
const many = (n: number, o: Partial<RefInputRow> = {}) => Array.from({ length: n }, () => row(o))

run('rent reference store on real Postgres', () => {
  let pool: pg.Pool
  let sql: Sql
  // Truncation is impossible (append-only triggers), so each run uses its own asOf days far in the past and never relies on an empty table.
  beforeAll(async () => {
    pool = new pg.Pool({ connectionString: URL_, max: 2 })
    const cur = (await pool.query('select current_database() as d')).rows[0].d as string
    if (!/_it$/.test(cur)) throw new Error(`refusing to write: database is ${cur}`)
    sql = { query: async (t, p) => (await pool.query(t, p as unknown[])).rows, exec: async (t, p) => (await pool.query(t, p as unknown[])).rowCount ?? 0 }
    await pool.query('ALTER TABLE rent_reference_revision DISABLE TRIGGER rent_reference_revision_ro')
    await pool.query('ALTER TABLE rent_reference_approval DISABLE TRIGGER rent_reference_approval_ro')
    await pool.query('DELETE FROM rent_reference_approval'); await pool.query('DELETE FROM rent_reference_revision')
    await pool.query('ALTER TABLE rent_reference_revision ENABLE TRIGGER rent_reference_revision_ro')
    await pool.query('ALTER TABLE rent_reference_approval ENABLE TRIGGER rent_reference_approval_ro')
  })
  afterAll(async () => { if (pool) await pool.end() })

  it('approval is required before the public swap; first approval, then a correction needing a reason', async () => {
    const v1 = buildReferenceAggregate([...many(14), ...many(12, { attributes: '{"bedrooms":"2"}' })], { now: new Date('2026-11-01T05:00:00Z') })
    const v2 = buildReferenceAggregate([...many(15), ...many(12, { attributes: '{"bedrooms":"2"}' })], { now: new Date('2026-12-01T05:00:00Z') })
    expect((await saveRevision(sql, v1, 'staff@example.test')).created).toBe(true)
    expect((await saveRevision(sql, v1, 'staff@example.test')).created).toBe(false) // idempotent
    expect(await currentApproved(sql)).toBeNull() // computed is not public
    expect(await approvedRevision(sql, v1.revision)).toBeNull()
    expect((await latestRevision(sql))?.revision).toBe(v1.revision)

    const a1 = await approveRevision(sql, { revision: v1.revision, actor: 'a@example.test' })
    expect(a1).toMatchObject({ ok: true, approval: { kind: 'initial', approvedBy: 'a@example.test', revision: v1.revision } })
    expect((await currentApproved(sql))?.aggregate.revision).toBe(v1.revision)
    expect(await approveRevision(sql, { revision: v1.revision, actor: 'a@example.test' })).toEqual({ ok: false, error: 'already_approved' })

    await saveRevision(sql, v2, 'staff@example.test')
    expect((await currentApproved(sql))?.aggregate.revision).toBe(v1.revision) // v2 only a preview: public unchanged
    expect(await approveRevision(sql, { revision: v2.revision, actor: 'a@example.test', reason: 'short' })).toEqual({ ok: false, error: 'reason_required' })
    expect(await approveRevision(sql, { revision: 'r-000000000000', actor: 'a' })).toEqual({ ok: false, error: 'unknown_revision' })
    const a2 = await approveRevision(sql, { revision: v2.revision, actor: 'b@example.test', reason: 'A source re-posted 3 homes after the first read' })
    expect(a2).toMatchObject({ ok: true, approval: { kind: 'correction', supersedes: v1.revision, reason: expect.stringContaining('re-posted') } })
    const cur = await currentApproved(sql)
    expect(cur?.aggregate.revision).toBe(v2.revision)
    // Old revision stays downloadable and byte-identical.
    expect(referenceCsv((await approvedRevision(sql, v1.revision))!)).toBe(referenceCsv(v1))
    const hist = await approvalHistory(sql)
    expect(hist.map((h) => h.kind)).toEqual(['correction', 'initial'])
    expect(hist[0].change).toMatchObject({ readBefore: 26, readAfter: 27 })
    // Not older than the current one.
    const old = buildReferenceAggregate(many(12), { now: new Date('2026-10-01T05:00:00Z') })
    await saveRevision(sql, old, 'x')
    expect(await approveRevision(sql, { revision: old.revision, actor: 'a', reason: 'rolling back is not allowed' })).toEqual({ ok: false, error: 'not_newer' })
  })

  it('the tables are append-only', async () => {
    await expect(pool.query(`UPDATE rent_reference_approval SET reason = 'x'`)).rejects.toThrow(/append-only/)
    await expect(pool.query(`DELETE FROM rent_reference_revision`)).rejects.toThrow(/append-only/)
    expect(await getRevision(sql, 'r-nope')).toBeNull()
  })

  it('refuses to store an aggregate that does not verify', async () => {
    const a = buildReferenceAggregate(many(12), { now: new Date('2026-12-05T05:00:00Z') })
    const t = structuredClone(a); t.supply.used += 1
    await expect(saveRevision(sql, t, 'x')).rejects.toThrow(/does not verify/)
  })
})
