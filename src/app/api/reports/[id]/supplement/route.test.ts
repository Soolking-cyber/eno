import { beforeEach, describe, expect, it, vi } from 'vitest'

/** POST /api/reports/[id]/supplement — an addition lands whole or is refused, and never replaces another one. */
type Row = Record<string, any>
const h = vi.hoisted(() => ({ row: {} as Row, between: null as null | (() => void) }))
vi.mock('@/lib/admin', () => ({ getCurrentProfileId: async () => 'rep', getCurrentProfile: async () => null, getAdmin: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 0 }) }))
vi.mock('@/lib/listing-image', () => ({ isListingImageUrl: () => true }))
vi.mock('@/lib/db', () => ({
  db: {
    report: {
      findUnique: async () => { const read = { ...h.row }; const f = h.between; h.between = null; f?.(); return read },
      update: async (a: Row) => Object.assign(h.row, a.data),
      updateMany: async (a: Row) => {
        if (!Object.entries(a.where).every(([k, v]) => h.row[k] === v)) return { count: 0 }
        Object.assign(h.row, a.data); return { count: 1 }
      },
    },
  },
}))
const { POST } = await import('./route')
const send = async (text: string) => {
  const res = await POST(new Request('https://eno.vn/api/reports/r1/supplement', { method: 'POST', body: JSON.stringify({ text }) }), { params: Promise.resolve({ id: 'r1' }) })
  return { status: res.status, body: await res.json() }
}
beforeEach(() => { h.row = { id: 'r1', reporterProfileId: 'rep', status: 'open', detail: 'Filed' }; h.between = null; vi.spyOn(console, 'error').mockImplementation(() => {}) })

describe('adding to a report', () => {
  it('appends under a stamped line', async () => {
    expect((await send('more')).status).toBe(200)
    expect(h.row.detail).toMatch(/^Filed\n\n\[Update \d{4}-\d\d-\d\d \d\d:\d\d\]\nmore$/)
  })

  it('⛔ no room for it → 413 and nothing is stored: never a cut text that looks accepted', async () => {
    h.row.detail = 'x'.repeat(5500)
    expect(await send('y'.repeat(600))).toEqual({ status: 413, body: { error: 'payload_too_large' } })
    expect(h.row.detail).toBe('x'.repeat(5500))
  })

  it('⛔ two sends at once keep both', async () => {
    h.between = () => { h.row.detail += '\n\n[Update 2026-12-25 10:00]\nfirst' }
    expect((await send('second')).status).toBe(200)
    expect(h.row.detail).toContain('first')
    expect(h.row.detail).toMatch(/second$/)
  })

  it('a case decided between the read and the write → 409, unchanged', async () => {
    h.between = () => { h.row.status = 'confirmed' }
    expect((await send('late')).status).toBe(409)
    expect(h.row.detail).toBe('Filed')
  })
})
