import { describe, expect, it } from 'vitest'
import { TRANSACTION_TIMEOUT_MS } from '@/lib/db8-client'
import { pg8 } from './pg8'

// ── db8 transactions time out after Prisma 7's 5 s by DEFAULT (src/lib/db8-client.ts; gate 2026-12-20) ─────────────────
// No timeout option is passed: this is the default every port gets. The harness's client comes from the app's own
// factory (createDb8), so this is the production setting. Its own file and its own database: a timed-out transaction's
// connection is torn down; one read on a new connection checks the write is gone, and nothing else runs here.
describe('Prisma 8 transaction timeout', () => {
  it('a transaction that outlives the DEFAULT 5 s rejects, and nothing it wrote stays', async () => {
    expect(TRANSACTION_TIMEOUT_MS).toBe(5_000)
    const t = await pg8()
    const started = Date.now()
    await expect(t.db8.transaction(async (tx) => {
      await tx.orm.public.School.create({ slug: 'to', name: 'A', kind: 'k' })
      await new Promise((r) => setTimeout(r, TRANSACTION_TIMEOUT_MS + 400))
    })).rejects.toBeTruthy()
    const took = Date.now() - started
    expect(took).toBeGreaterThanOrEqual(TRANSACTION_TIMEOUT_MS - 50)
    expect(took).toBeLessThan(TRANSACTION_TIMEOUT_MS + 3_000)
    // …and its write is gone (read on a new connection: the timed-out one was torn down).
    expect((await t.pool.query(`SELECT count(*)::int AS n FROM "School" WHERE slug = 'to'`)).rows[0].n).toBe(0)
  }, 20_000)
})
