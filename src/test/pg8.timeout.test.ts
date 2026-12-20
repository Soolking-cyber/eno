import { describe, expect, it } from 'vitest'
import { pg8 } from './pg8'

// ── db8 transactions time out (src/lib/db8.ts sets Prisma 7's 5 s default; plan review 2026-12-20, defect 3) ─────────────
// Its own file and its own database: a timed-out transaction's connection is torn down, which PGlite's one session does
// not survive cleanly — nothing else runs on this instance afterwards.
describe('Prisma 8 transaction timeout', () => {
  it('a transaction that outlives its timeout rejects', async () => {
    const t = await pg8()
    const started = Date.now()
    await expect(t.db8.transaction(async (tx) => {
      await tx.orm.public.School.create({ slug: 'to', name: 'A', kind: 'k' })
      await new Promise((r) => setTimeout(r, 400))
    }, { timeout: 50 })).rejects.toBeTruthy()
    expect(Date.now() - started).toBeLessThan(5_000)
  })
})
