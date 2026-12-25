import { beforeEach, describe, expect, it, vi } from 'vitest'

/** POST /api/report about a SHOP — only an earlier report about the shop itself is its duplicate or its cooldown. */
type Row = Record<string, any>
const h = vi.hoisted(() => ({ rows: [] as Row[], owner: 'owner' as string | null }))
const match = (r: Row, w: Row) => Object.entries(w).every(([k, v]) => (v && typeof v === 'object' && 'in' in v ? v.in.includes(r[k]) : (r[k] ?? null) === v))
vi.mock('@/lib/admin', () => ({ getCurrentProfile: async () => ({ id: 'rep', falseReportStrikes: 0, reportCooldownUntil: null }), getCurrentProfileId: async () => 'rep', getAdmin: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 0 }) }))
vi.mock('@/lib/dispute', () => ({ DISPUTE_WINDOW_MS: 1000, notifyDispute: async () => {}, respondentProfileId: async () => null }))
vi.mock('@/lib/db', () => ({
  db: {
    seller: { findUnique: async () => ({ id: 's1', ownerId: h.owner }) },
    report: {
      findFirst: async (a: Row) => h.rows.find((r) => match(r, a.where)) ?? null,
      findMany: async (a: Row) => h.rows.filter((r) => match(r, a.where)),
      create: async (a: Row) => { const r = { id: `new${h.rows.length}`, ...a.data }; h.rows.push(r); return r },
    },
  },
}))
const { POST } = await import('./route')
const report = async () => { const res = await POST(new Request('https://eno.vn/api/report', { method: 'POST', body: JSON.stringify({ sellerId: 's1', reason: 'scam' }) }), { params: Promise.resolve({}) }); return { status: res.status, body: await res.json() } }
const row = (over: Row): Row => ({ id: 'r0', reporterProfileId: 'rep', targetProfileId: h.owner, targetSellerId: 's1', listingId: null, conversationId: null, status: 'open', createdAt: new Date(), resolvedAt: new Date(), ...over })

beforeEach(() => { h.rows = []; h.owner = 'owner' })

describe.each(['owner', null])('a report about a shop (owner: %s)', (owner) => {
  beforeEach(() => { h.owner = owner })
  it.each([['an open listing report', { listingId: 'l1' }], ['an open chat report', { conversationId: 'c1' }], ['a dismissed listing report', { listingId: 'l1', status: 'dismissed' }]])(
    '⛔ %s of the same owner does not swallow it', async (_n, over) => {
      h.rows = [row(over)]
      expect((await report()).status).toBe(201)
      expect(h.rows).toHaveLength(2)
    })
  it('an open report about the shop itself is still handed back; a dismissed one still cools down', async () => {
    h.rows = [row({})]
    expect(await report()).toEqual({ status: 200, body: { ok: true, id: 'r0' } })
    h.rows = [row({ status: 'dismissed' })]
    expect(await report()).toEqual({ status: 200, body: { ok: true } })
    expect(h.rows).toHaveLength(1)
  })
})
