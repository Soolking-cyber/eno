import { NextRequest } from 'next/server'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// ── POST /api/business-intake — ucp.eno.vn's lead form → one Feedback row, kind 'business' ─────────────────────────

const h = vi.hoisted(() => ({ create: vi.fn(), limited: new Set<string>(), asked: [] as string[] }))
vi.mock('@/lib/db', () => ({ db: { feedback: { create: h.create } } }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async (name: string) => { h.asked.push(name); return { success: !h.limited.has(name) } } }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.9' }))

import { POST } from './route'

const post = (body: unknown) => POST(new NextRequest('https://ucp.eno.vn/api/business-intake', {
  method: 'POST',
  headers: { 'content-type': 'application/json', 'user-agent': 'test-agent' },
  body: typeof body === 'string' ? body : JSON.stringify(body),
}))
const OK = { website: 'shop.vn', contact: '0987 654 321', consent: true, lang: 'vi', ms: 8000 }

beforeEach(() => {
  h.create.mockReset()
  h.create.mockResolvedValue({})
  h.limited.clear()
  h.asked.length = 0
})

describe('POST /api/business-intake', () => {
  it('saves one business row: the site as its url, no email for a phone, no IP anywhere', async () => {
    const res = await post(OK)
    expect(res.status).toBe(201)
    const data = h.create.mock.calls[0][0].data
    expect(data).toMatchObject({ kind: 'business', url: 'https://shop.vn/', email: null, userAgent: 'test-agent' })
    expect(data.message).toContain('Phone/Zalo: +84987654321')
    expect(JSON.stringify(data)).not.toContain('203.0.113.9')
    expect(data).not.toHaveProperty('profileId')
  })

  it('an email contact lands in the email column too', async () => {
    await post({ ...OK, contact: 'owner@shop.vn' })
    expect(h.create.mock.calls[0][0].data.email).toBe('owner@shop.vn')
  })

  it('names the field that is wrong, and saves nothing', async () => {
    expect((await (await post({ ...OK, website: 'not a site' })).json())).toEqual({ error: 'website' })
    expect((await (await post({ ...OK, consent: false })).json())).toEqual({ error: 'consent' })
    expect((await post('{nope')).status).toBe(400)
    expect((await post('null')).status).toBe(400)
    expect(h.create).not.toHaveBeenCalled()
  })

  it('answers a bot like a person, saves nothing, and never spends the site-wide day cap', async () => {
    expect((await post({ ...OK, hp: 'x' })).status).toBe(201)
    expect(h.create).not.toHaveBeenCalled()
    expect(h.asked).not.toContain('business-intake-day')
  })

  it('⛔ a form sent faster than the timer is asked again (visible), never answered as queued (gate review, 2026-12-09)', async () => {
    const res = await post({ ...OK, ms: 300 })
    expect(res.status).toBe(400)
    expect(await res.json()).toEqual({ error: 'too_fast' })
    expect(h.create).not.toHaveBeenCalled()
    expect(h.asked).not.toContain('business-intake-day')
  })

  it('both limits refuse with 429, and nothing is saved', async () => {
    h.limited.add('business-intake')
    expect((await post(OK)).status).toBe(429)
    h.limited.clear(); h.limited.add('business-intake-day')
    const day = await post(OK)
    expect(day.status).toBe(429)
    expect(await day.json()).toEqual({ error: 'busy' }) // the form names the email, not "too many tries from this connection"
    expect(h.create).not.toHaveBeenCalled()
  })

  it('a failed write is a 503, never a silent success', async () => {
    h.create.mockRejectedValueOnce(new Error('down'))
    expect((await post(OK)).status).toBe(503)
  })
})
