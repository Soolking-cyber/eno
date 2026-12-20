import { beforeAll, describe, expect, it } from 'vitest'
import { pg8 } from '@/test/pg8'
import { pgTransaction, sql, pgExecute } from './pg-raw'

// ── pgTransaction's deadline (gate 2026-12-20) ─────────────────────────────────────────────────────────────────────────
// Its own file and database: the timed-out connection is destroyed, which PGlite's single session does not survive
// cleanly, so nothing runs on this instance afterwards.
describe('pgTransaction deadline', () => {
  let t: Awaited<ReturnType<typeof pg8>>
  beforeAll(async () => { t = await pg8() }, 60_000) // starting the database is not the test's 5 s
  it('rejects past timeoutMs, and the callback cannot hold the connection', async () => {
    const started = Date.now()
    await expect(pgTransaction(async (c) => {
      await pgExecute(sql`SELECT 1`, c)
      await new Promise((r) => setTimeout(r, 400))
    }, { pool: t.pool, timeoutMs: 50 })).rejects.toThrow(/timed out after 50 ms/)
    expect(Date.now() - started).toBeLessThan(2_000)
  })
})
