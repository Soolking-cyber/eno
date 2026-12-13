import { describe, expect, it, vi } from 'vitest'

// The sign-out note (src/lib/sign-in-record.ts): the caller's OWN token names the session, never the body.
const h = vi.hoisted(() => ({ id: 'p1' as string | null, noted: [] as unknown[][] }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/admin', () => ({
  getCurrentProfileId: async () => h.id, getCurrentProfile: async () => null, getAdmin: async () => null,
  getCurrentClaims: async () => ({ sub: h.id, session_id: 's1' }),
}))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 0 }) }))
vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/sign-in-record', () => ({ noteSignOut: (c: unknown, hd: Headers) => { h.noted.push([c, hd.get('cf-connecting-ip')]) } }))
import { POST } from './route'

const post = () => POST(new Request('https://eno.vn/api/auth/signed-out', { method: 'POST', headers: { 'cf-connecting-ip': '203.0.113.9' }, body: JSON.stringify({ session_id: 'someone-else' }) }) as never, { params: Promise.resolve({}) } as never)

describe('POST /api/auth/signed-out', () => {
  it('notes the session the caller’s token names, from the address of this request', async () => {
    expect((await post()).status).toBe(200)
    expect(h.noted).toEqual([[{ sub: 'p1', session_id: 's1' }, '203.0.113.9']])
  })
  it('signed out already: 401 and nothing noted', async () => {
    h.id = null; h.noted = []
    expect((await post()).status).toBe(401)
    expect(h.noted).toEqual([])
  })
})
