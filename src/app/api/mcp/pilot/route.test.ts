import { beforeEach, describe, expect, it, vi } from 'vitest'

// The pilot's MCP address: nothing without a sign-in, nothing for a person who is not an admin, and no trace of it elsewhere.
const h = vi.hoisted(() => ({ auth: null as null | { ok: boolean; status?: number; code?: string; message?: string; auth?: object }, admin: true, scope: '' as string | undefined }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<object>()), IS_SERVICES: false, IS_MARKETPLACE: true }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 1, limit: 1, remaining: 1 }), kv: {} }))
vi.mock('@/lib/api/auth', () => ({ resolveApiKey: async (_r: Request, scope?: string) => { h.scope = scope; return h.auth } }))
vi.mock('@/lib/checkout-pilot/core', async (orig) => ({ ...(await orig<object>()), allowed: async () => h.admin, pilotItems: async () => [{ id: 'test-item', title: 'Checkout test item', priceVnd: 10000, image: null, url: null }] }))

const { POST } = await import('./route')
const call = (body: unknown, token = true) => POST(new Request('https://eno.vn/api/mcp/pilot', { method: 'POST', headers: { 'content-type': 'application/json', ...(token ? { authorization: 'Bearer t' } : {}) }, body: JSON.stringify(body) }))
const LIST = { jsonrpc: '2.0', id: 1, method: 'tools/list' }

beforeEach(() => { h.auth = { ok: true, auth: { keyId: 'k', sellerId: '', profileId: 'p1', scopes: new Set(['messages:read']) } }; h.admin = true })

describe('/api/mcp/pilot', () => {
  it('asks for a sign-in on everything, discovery included', async () => {
    for (const m of ['initialize', 'tools/list', 'ping', 'tools/call']) {
      const res = await call({ ...LIST, method: m }, false)
      expect(res.status).toBe(401)
      expect(res.headers.get('WWW-Authenticate')).toContain('/.well-known/oauth-protected-resource/api/mcp/pilot"')
      expect(await res.text()).not.toContain('checkout')
    }
  })
  it('takes sign-in tokens only (a sign-in-only scope is required)', async () => {
    await call(LIST)
    expect(h.scope).toBe('messages:read')
    h.auth = { ok: false, status: 403, code: 'insufficient_scope', message: 'no' }
    const res = await call(LIST)
    expect([res.status, res.headers.has('WWW-Authenticate')]).toEqual([403, true])
  })
  it('tells a signed-in person who is not an admin nothing', async () => {
    h.admin = false
    for (const m of ['initialize', 'tools/list', 'tools/call']) {
      const res = await call({ ...LIST, method: m })
      expect(res.status).toBe(403)
      expect(await res.text()).not.toContain('search_products')
    }
  })
  it('serves its four tools to an admin, and an initialize any version can open', async () => {
    const list = (await (await call(LIST)).json()) as { result: { tools: { name: string; inputSchema: { type: string } }[] } }
    expect(list.result.tools.map((t) => t.name)).toEqual(['search_products', 'create_checkout', 'get_checkout', 'cancel_checkout'])
    expect(list.result.tools.every((t) => t.inputSchema.type === 'object')).toBe(true)
    const init = (await (await call({ ...LIST, method: 'initialize', params: { protocolVersion: '2026-07-28' } })).json()) as { result: { protocolVersion: string } }
    expect(init.result.protocolVersion).toBe('2025-11-25')
    const got = (await (await call({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'search_products', arguments: {} } })).json()) as { result: { structuredContent: { items: object[] } } }
    expect(got.result.structuredContent.items).toEqual([expect.objectContaining({ item_id: 'test-item', price: 10000, currency: 'VND' })])
  })
  it('refuses a bad quantity and an unknown tool', async () => {
    const bad = (await (await call({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'create_checkout', arguments: { item_id: 'test-item', quantity: 99 } } })).json()) as { result: { isError: boolean } }
    expect(bad.result.isError).toBe(true)
    const unknown = (await (await call({ jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'publish_listing' } })).json()) as { error: { code: number } }
    expect(unknown.error.code).toBe(-32602)
  })
  it('is in no public tool list', async () => {
    const { allToolDescriptors } = await import('@/lib/mcp/all-tools')
    const names = allToolDescriptors().map((t) => t.name)
    for (const n of ['search_products', 'create_checkout', 'get_checkout', 'cancel_checkout']) expect(names).not.toContain(n)
  })
})
