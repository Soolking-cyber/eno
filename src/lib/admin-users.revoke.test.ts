import { beforeEach, describe, expect, it, vi } from 'vitest'

/** revokeIdentity over real state, with the real status recompute: one act and one audit row, whatever rows there are. */
type Row = { status: string; decidedAt: Date | null; submittedAt: Date; documentExpiresAt: null; tier: string; method: string; id: string }
const h = vi.hoisted(() => ({ profile: { id: 'p1', verificationStatus: 'verified' } as Record<string, unknown>, rows: [] as unknown[], audits: 0, effects: 0, readFails: false, lock: Promise.resolve() as Promise<void> }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/compliance/audit', () => ({ appendAudit: async () => { h.audits++ } }))
vi.mock('./compliance/identity-holds', () => ({ releaseIdentityHolds: async () => 0 }))
vi.mock('./compliance/identity-effects', () => ({ applyIdentityEffects: async () => { h.effects++; return {} } }))
vi.mock('@/lib/db', () => {
  const rows = () => h.rows as Row[]
  const db = {
    profile: { findUnique: async () => ({ ...h.profile }), update: async ({ data }: { data: object }) => Object.assign(h.profile, data) },
    identityVerification: {
      findMany: async () => { if (h.readFails) throw new Error('down'); return rows().map((r) => ({ ...r })) },
      updateMany: async ({ where, data }: { where: { status: string | { in: string[] } }; data: object }) => {
        const hit = rows().filter((r) => (typeof where.status === 'string' ? r.status === where.status : where.status.in.includes(r.status)))
        hit.forEach((r) => Object.assign(r, data))
        return { count: hit.length }
      },
      count: async () => rows().filter((r) => r.status === 'revoked').length,
    },
    // The profile row's lock is held to the end of the transaction that took it.
    $transaction: async (fn: (tx: unknown) => Promise<unknown>) => {
      let unlock = () => {}
      const $queryRaw = async (s: TemplateStringsArray) => {
        if (/FROM "Profile" .*FOR (NO KEY )?UPDATE$/.test(s.join('?'))) { const before = h.lock; h.lock = new Promise<void>((r) => { unlock = r }); await before }
        return [{ status: h.profile.verificationStatus }]
      }
      try { return await fn({ ...db, $queryRaw, $executeRaw: async () => 1 }) } finally { unlock() }
    },
  }
  return { db }
})
const { revokeIdentity } = await import('./admin-users')
const row = (status: string, decidedAt: Date | null = null): Row => ({ id: status, status, decidedAt, submittedAt: new Date('2024-12-01'), documentExpiresAt: null, tier: 'B', method: 'passport_mrz' })
const revoke = () => revokeIdentity({ profileId: 'p1', admin: 'mod@x', reason: 'fraud' })
const long = new Date('2025-01-01')

beforeEach(() => { h.audits = 0; h.effects = 0; h.lock = Promise.resolve() })

describe.each([
  ['no row', []],
  ['only a pending row', ['pending']],
  ['only a rejected row', ['rejected']],
  ['an old revoked row', ['revoked']],
  ['a verified row', ['verified']],
  ['an expired and a pending row', ['expired', 'pending']],
])('a profile that reads verified with %s', (_n, statuses) => {
  beforeEach(() => { h.profile = { id: 'p1', verificationStatus: 'verified' }; h.rows = statuses.map((s) => row(s, s === 'pending' ? null : long)) })

  it('is revoked, on the record once, and what follows from it runs', async () => {
    expect(await revoke()).toEqual({ ok: true, status: 'revoked' })
    expect(h.profile.verificationStatus).toBe('revoked')
    expect((h.rows as Row[]).some((r) => ['verified', 'expired', 'pending'].includes(r.status))).toBe(false)
    expect([h.audits, h.effects]).toEqual([1, 1])
    expect(await revoke()).toEqual({ ok: false, code: 'nothing_to_revoke' })
    expect(h.audits).toBe(1)
  })

  it('when what follows failed after the commit, a second try runs it, with no second audit row', async () => {
    h.readFails = true
    await expect(revoke()).rejects.toThrow('down')
    h.readFails = false
    expect([h.profile.verificationStatus, h.audits, h.effects]).toEqual(['revoked', 1, 0])
    expect(await revoke()).toEqual({ ok: false, code: 'nothing_to_revoke' })
    expect([h.audits, h.effects]).toEqual([1, 1])
  })

  it('⛔ two at once: one revokes and is recorded, the other had nothing to revoke', async () => {
    const both = await Promise.all([revoke(), revoke()])
    expect(both).toContainEqual({ ok: true, status: 'revoked' })
    expect(both).toContainEqual({ ok: false, code: 'nothing_to_revoke' })
    expect([h.profile.verificationStatus, h.audits]).toEqual(['revoked', 1])
  })
})
