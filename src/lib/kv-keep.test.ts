/**
 * scripts/kv-keep-ddl.mjs keeps a logged copy of the runtime switches that live in kv_store. It names the keys itself (a
 * script cannot import the app), so a renamed switch would silently stop being kept: these pin the two lists together.
 */
import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'

vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({ db: {} }))

const script = readFileSync('scripts/kv-keep-ddl.mjs', 'utf8')
const kept = [...(/^const KEYS = \[([^\]]+)\]/m.exec(script)?.[1] ?? '').matchAll(/'([^']+)'/g)].map((m) => m[1])

const { MODE_KEY } = await import('@/lib/concierge/config')
const { JOB_DMS_MODE_KEY } = await import('@/lib/teachers/job-dms/constants')

describe('kv_keep', () => {
  it('keeps exactly the switches the app reads', () => {
    expect(kept.sort()).toEqual([MODE_KEY, JOB_DMS_MODE_KEY].sort())
  })
  it('⛔ is a LOGGED table, and a restore never overwrites a switch that is there', () => {
    expect(script).not.toMatch(/CREATE UNLOGGED/i)
    expect(script).toMatch(/INSERT INTO kv_store \(key, value\) SELECT key, value FROM kept\s+ON CONFLICT \(key\) DO NOTHING/)
  })
})
