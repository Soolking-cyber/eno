import { expect, it, vi } from 'vitest'

// A JSON body of `null` is an empty body: a named refusal, never a 500 (this route and notifications/read).
const h = vi.hoisted(() => ({ reads: [] as unknown[] }))
vi.mock('server-only', () => ({}))
vi.mock('next/server', async (orig) => ({ ...(await orig<typeof import('next/server')>()), after: () => {} }))
vi.mock('@/lib/admin', () => ({ getAdmin: async () => null, getCurrentProfile: async () => ({ id: 'p1', accountType: null }), getCurrentProfileId: async () => 'p1', getVerifiedPhone: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 0 }), kv: {} }))
vi.mock('@/lib/db', () => ({ db: { notification: { updateMany: async (a: { where: unknown }) => { h.reads.push(a.where) } } } }))
vi.mock('@/lib/native-push', () => ({ syncBadgeToProfile: async () => {} }))

const send = (body: string) => new Request('https://eno.vn/api/x', { method: 'POST', headers: { 'content-type': 'application/json' }, body })

it('the account type: 400 invalid_account_type', async () => {
  const { POST } = await import('./route')
  const res = await POST(send('null'))
  expect(res.status).toBe(400)
  expect((await res.json()).error).toBe('invalid_account_type')
})

it('reading notifications: every one of the caller\'s own, as an empty body does', async () => {
  const { POST } = await import('@/app/api/notifications/read/route')
  expect((await POST(send('null'))).status).toBe(200)
  expect(h.reads).toEqual([{ recipientId: 'p1', read: false }])
})
