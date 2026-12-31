// @vitest-environment node
import { beforeEach, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ limited: [] as unknown[][], refuse: '' as string, ears: null as null | { apiKey: string; url: string }, asked: 0 }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => null, getCurrentProfile: async () => { throw new Error('reads no account') }, getCurrentProfileId: async () => { throw new Error('reads no account') } }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async (...a: unknown[]) => { h.limited.push(a); return { success: a[0] !== h.refuse, remaining: 1, limit: 1, resetSec: 60 } } }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '2001:db8:1:2:aaaa::1' }))
vi.mock('@/lib/log', () => ({ logWarn: () => {}, logError: () => {}, logInfo: () => {} }))
vi.mock('@/lib/concierge/own-ears', () => ({ guestEars: async () => { h.asked++; return h.ears } }))
const { POST } = await import('./route')

const ask = (body: unknown = { lang: 'ko' }) => POST(new Request('https://eno.vn/api/concierge/guest-ears', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }))
beforeEach(() => { h.limited.length = 0; Object.assign(h, { refuse: '', asked: 0, ears: { apiKey: '1.2.gabc.def', url: 'wss://eno.vn/api/guide-ears' } }) })

it('the grant the page\'s listener reads, never kept by a cache', async () => {
  const r = await ask()
  expect(r.status).toBe(200)
  expect(r.headers.get('cache-control')).toBe('private, no-store')
  expect(await r.json()).toMatchObject({ apiKey: '1.2.gabc.def', url: 'wss://eno.vn/api/guide-ears', languageHints: ['ko', 'en', 'vi'] })
})
it('⛔ every limit strict: a minute and a day for a network, a day for a /48 (never one IPv6 address of its 2^64), a day for everyone', async () => {
  await ask()
  expect(h.limited).toEqual([
    ['guest-ears', 'v6:2001:db8:1:2', 8, '1 m', { strict: true }], ['guest-ears-day', 'v6:2001:db8:1:2', 60, '1 d', { strict: true }], ['guest-ears-wide', 'v6:2001:db8:1', 180, '1 d', { strict: true }], ['guest-ears-all', 'all', 3_000, '1 d', { strict: true }],
  ])
  for (const [bucket, status] of [['guest-ears', 429], ['guest-ears-day', 429], ['guest-ears-wide', 429], ['guest-ears-all', 503]] as const) {
    h.refuse = bucket
    const r = await ask()
    expect(r.status, bucket).toBe(status)
    expect(await r.text()).not.toContain('gabc')
  }
})
it('⛔ busy, unwell or off: 503 and no other listener; it uses up nobody\'s day', async () => {
  h.ears = null
  expect((await ask()).status).toBe(503)
  expect(h.limited.map((l) => l[0])).not.toContain('guest-ears-all')
})
it('refuses a body that is not one', async () => {
  expect((await ask({ lang: 'x'.repeat(40) })).status).toBe(400)
  expect(h.asked).toBe(0)
})
