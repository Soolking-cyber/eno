import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * GET /api/webhooks/[id] — the signing secret, for its shop's owner only (owner 2026-12-01: the MCP server's register_webhook
 * sends the owner here instead of handing the secret to a model). One 404 for every refusal (not signed in, not a business
 * shop, another shop's webhook), so the route is no oracle for endpoint ids; never cached.
 */
vi.mock('server-only', () => ({}))
const h = vi.hoisted(() => ({
  profile: null as null | { id: string; accountType: string },
  seller: null as null | { id: string },
  hook: null as null | { sellerId: string; secret: string },
}))
vi.mock('@/lib/admin', () => ({ getCurrentProfile: async () => h.profile }))
vi.mock('@/lib/db', () => ({
  db: {
    seller: { findUnique: async () => h.seller },
    webhookEndpoint: { findUnique: async () => h.hook, update: async () => ({}), delete: async () => ({}) },
  },
}))

import { GET } from './route'

const get = async (id = 'w1') => GET(new Request(`https://eno.vn/api/webhooks/${id}`) as never, { params: Promise.resolve({ id }) })

beforeEach(() => {
  h.profile = { id: 'p1', accountType: 'business' }
  h.seller = { id: 's1' }
  h.hook = { sellerId: 's1', secret: 'whsec_test_123' }
})

describe('GET /api/webhooks/[id]', () => {
  it('answers the owner with the secret, uncached', async () => {
    const res = await get()
    expect(res.status).toBe(200)
    expect(res.headers.get('Cache-Control')).toBe('no-store')
    expect(await res.json()).toEqual({ webhook: { id: 'w1', secret: 'whsec_test_123' } })
  })

  it('answers the same 404 to a guest, a personal account, a shopless business and another shop', async () => {
    const cases: Array<() => void> = [
      () => { h.profile = null },
      () => { h.profile = { id: 'p1', accountType: 'individual' } },
      () => { h.seller = null },
      () => { h.hook = { sellerId: 's2', secret: 'whsec_other' } },
      () => { h.hook = null },
    ]
    for (const setUp of cases) {
      h.profile = { id: 'p1', accountType: 'business' }; h.seller = { id: 's1' }; h.hook = { sellerId: 's1', secret: 'whsec_test_123' }
      setUp()
      const res = await get()
      expect(res.status).toBe(404)
      expect(res.headers.get('Cache-Control')).toBe('no-store')
      const body = await res.json()
      expect(body).toEqual({ error: 'not_found' })
      expect(JSON.stringify(body)).not.toContain('whsec')
    }
  })
})
