import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { PGlite } from '@electric-sql/pglite'

// Import only the repository's SQL constants. Never load an operator's .env,
// create a pg connection, or invoke the CLI during a test.
vi.mock('dotenv/config', () => ({}))
vi.mock('pg', () => ({ default: {} }))
const { FORWARD, UNDO } = await import('../../scripts/unsubscribe-token-ddl.mjs')

let pg: PGlite
afterEach(async () => { await pg?.close() })
beforeEach(async () => {
  pg = await PGlite.create()
  await pg.exec(`
    CREATE TEMP TABLE "Profile" (
      id text PRIMARY KEY,
      "unsubscribeToken" text UNIQUE NOT NULL DEFAULT (gen_random_uuid())::text
    );
    INSERT INTO "Profile" VALUES ('existing', 'fixture-legacy-link');
  `)
}, 120_000)
const apply = async (statements: string[]) => {
  await pg.transaction(async (tx) => { for (const sql of statements) await tx.exec(sql) })
}
const value = async (id: string) => (await pg.query<{ token: string | null }>(
  'SELECT "unsubscribeToken" AS token FROM "Profile" WHERE id = $1', [id])).rows[0].token

describe('unsubscribe token DDL in a disposable in-memory database', () => {
  it('keeps existing links working and stops filling new rows, including on a repeated release', async () => {
    await apply(FORWARD)
    await pg.exec(`INSERT INTO "Profile" (id) VALUES ('new-a'), ('new-b')`)
    await apply(FORWARD)
    expect(await value('existing')).toBe('fixture-legacy-link')
    expect(await value('new-a')).toBeNull()
    expect(await value('new-b')).toBeNull()
  })

  it('restores required values for an old reader without changing existing ones', async () => {
    await apply(FORWARD)
    await pg.exec(`INSERT INTO "Profile" (id) VALUES ('new-a'), ('new-b')`)
    await apply(UNDO)
    const first = await value('new-a')
    expect(first).toBeTruthy()
    expect(await value('new-b')).toBeTruthy()
    expect(await value('new-b')).not.toBe(first)
    await apply(UNDO)
    expect(await value('new-a')).toBe(first)
    expect(await value('existing')).toBe('fixture-legacy-link')
    await pg.exec(`INSERT INTO "Profile" (id) VALUES ('after')`)
    expect(await value('after')).toBeTruthy()
    await expect(pg.exec(`INSERT INTO "Profile" VALUES ('explicit-null', NULL)`)).rejects.toThrow()
  })
})
