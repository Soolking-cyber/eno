import { beforeEach, describe, expect, it, vi } from 'vitest'

/** POST /api/report/appeal — re-opening a decided case, and the answer while the reporter has a newer open one. */
type Row = Record<string, any>
const h = vi.hoisted(() => ({ rows: [] as Row[], notified: [] as unknown[][], updateError: null as Error | null }))
vi.mock('@/lib/admin', () => ({ getCurrentProfileId: async () => 'target', getCurrentProfile: async () => null, getAdmin: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 0 }) }))
vi.mock('@/lib/listing-image', () => ({ isListingImageUrl: () => true }))
vi.mock('@/lib/dispute', () => ({ DISPUTE_WINDOW_MS: 1000, notifyDispute: async (...a: unknown[]) => { h.notified.push(a) } }))
const surfaceOf = (r: Row) => [r.reporterProfileId, r.conversationId ?? r.listingId ?? r.targetProfileId].join('|')
vi.mock('@/lib/db', () => ({
  db: {
    report: {
      findUnique: async (a: Row) => h.rows.find((r) => r.id === a.where.id) ?? null,
      // The partial unique index: one OPEN report per reporter and surface.
      update: async (a: Row) => {
        if (h.updateError) throw h.updateError
        const row = h.rows.find((r) => r.id === a.where.id)!
        if (a.data.status === 'open' && h.rows.some((r) => r !== row && r.status === 'open' && surfaceOf(r) === surfaceOf(row))) throw Object.assign(new Error('unique'), { code: 'P2002' })
        return Object.assign(row, a.data)
      },
    },
  },
}))
const { POST } = await import('./route')
const appeal = async () => {
  const res = await POST(new Request('https://eno.vn/api/report/appeal', { method: 'POST', body: JSON.stringify({ reportId: 'old', note: 'I did deliver it' }) }), { params: Promise.resolve({}) })
  return { status: res.status, body: await res.json() }
}
const row = (over: Row): Row => ({ id: 'old', reporterProfileId: 'rep', targetProfileId: 'target', listingId: 'l1', conversationId: null, status: 'confirmed', appealedAt: null, resolvedAt: new Date('2020-01-01'), ...over })

beforeEach(() => { h.rows = [row({})]; h.notified = []; h.updateError = null; vi.spyOn(console, 'error').mockImplementation(() => {}) })

describe('appeal', () => {
  it('re-opens the decided case, however old the decision is', async () => {
    expect(await appeal()).toEqual({ status: 200, body: { ok: true } })
    expect(h.rows[0]).toMatchObject({ status: 'open', appealNote: 'I did deliver it' })
    expect(h.notified).toEqual([['rep', 'old', 'new_message']])
  })

  it.each([
    ['listing', { listingId: 'l1' }],
    ['chat', { listingId: null, conversationId: 'c1' }],
    ['shop', { listingId: null }],
  ])('⛔ a newer open report on the same %s: 409, nothing written; the appeal works once that one is decided', async (_n, surface) => {
    h.rows = [row(surface), row({ ...surface, id: 'new', status: 'open' })]
    const before = structuredClone(h.rows)
    expect(await appeal()).toEqual({ status: 409, body: { error: 'newer_report_open' } })
    expect(await appeal()).toEqual({ status: 409, body: { error: 'newer_report_open' } })
    expect(h.rows).toEqual(before)
    expect(h.notified).toEqual([])
    h.rows[1].status = 'dismissed'
    expect(await appeal()).toEqual({ status: 200, body: { ok: true } })
    expect(h.rows[0]).toMatchObject({ status: 'open', appealNote: 'I did deliver it' })
  })

  it('any other database error is still a 500', async () => {
    h.updateError = new Error('down')
    expect((await appeal()).status).toBe(500)
  })
})
