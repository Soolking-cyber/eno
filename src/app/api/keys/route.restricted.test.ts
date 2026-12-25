import { beforeEach, describe, expect, it, vi } from 'vitest'

/** A held or suspended business gets no new API key — "Sign in with eno"'s rule (oauth-grant.ts eligibleShop, run for real). */
const h = vi.hoisted(() => ({ state: 'good_standing', created: 0 }))
vi.mock('@/lib/admin', () => ({ getCurrentProfile: async () => ({ id: 'p1', accountType: 'business' }) }))
vi.mock('@/lib/db', () => ({
  db: {
    profile: { findUnique: async () => ({ accountType: 'business', enforcementState: h.state }) },
    seller: { findUnique: async () => ({ id: 'shop1', name: 'Shop' }) },
    apiKey: { count: async () => 0, create: async () => { h.created += 1; return { id: 'k1' } }, findMany: async () => [{ id: 'k0' }] },
  },
}))
vi.mock('@/lib/api/auth', () => ({ generateApiKey: () => ({ secret: 's', prefix: 'p', hashedKey: 'h' }) }))

const { GET, POST } = await import('./route')
const post = () => POST(new Request('https://eno.vn/api/keys', { method: 'POST', body: '{}' }) as never)
beforeEach(() => { h.state = 'good_standing'; h.created = 0 })

describe('POST /api/keys', () => {
  it.each(['held', 'suspended'])('⛔ %s: 403 restricted, nothing made; the existing keys are still listed', async (state) => {
    h.state = state
    const res = await post()
    expect(res.status).toBe(403)
    expect(await res.json()).toEqual({ error: 'restricted' })
    expect(h.created).toBe(0)
    expect(await (await GET()).json()).toEqual({ keys: [{ id: 'k0' }] })
  })
  it.each(['good_standing', 'warned', 'throttled'])('%s: a key is made', async (state) => {
    h.state = state
    expect((await post()).status).toBe(201)
    expect(h.created).toBe(1)
  })
})
