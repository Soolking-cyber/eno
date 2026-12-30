import { beforeEach, describe, expect, it, vi } from 'vitest'

/** /api/webmcp (signed in only) and /api/webmcp/used (the daily count). */
const h = vi.hoisted(() => ({ profile: null as { id: string } | null, run: vi.fn(async () => ({ message: 'ok' })), ops: vi.fn() }))
vi.mock('server-only', () => ({}))
vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/admin', () => ({ getCurrentProfile: async () => h.profile, getCurrentProfileId: async () => h.profile?.id ?? null, getAdmin: async () => null }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, remaining: 1, resetSec: 1 }) }))
vi.mock('@/lib/webmcp-tools', () => ({ WEBMCP_RUN: { list_my_chats: () => {} }, runWebmcpTool: h.run }))
vi.mock('@/lib/rum/store', () => ({ allowBeacon: () => true, limiterKey: (ip: string) => ip, recordRumOps: h.ops }))
const { POST } = await import('./route')
const { POST: used } = await import('./used/route')

const call = (body: unknown) => POST(new Request('https://eno.vn/api/webmcp', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }), { params: Promise.resolve({}) })

beforeEach(() => { h.profile = { id: 'me' }; h.run.mockClear(); h.ops.mockClear(); vi.unstubAllEnvs() })

describe('POST /api/webmcp', () => {
  it('signed out: 401, nothing runs', async () => {
    h.profile = null
    expect((await call({ tool: 'list_my_chats' })).status).toBe(401)
    expect(h.run).not.toHaveBeenCalled()
  })
  it('runs a listed tool as the session\'s own account, never cached', async () => {
    const res = await call({ tool: 'list_my_chats', input: { unread_only: true } })
    expect(await res.json()).toEqual({ message: 'ok' })
    expect(res.headers.get('cache-control')).toBe('private, no-store')
    expect(h.run).toHaveBeenCalledWith('me', 'list_my_chats', { unread_only: true })
  })
  it('refuses any other name, inherited ones too', async () => {
    for (const tool of ['make_offer', 'delete_listing', 'constructor', 'toString']) expect((await call({ tool })).status, tool).toBe(400)
    expect(h.run).not.toHaveBeenCalled()
  })
})

describe('POST /api/webmcp/used', () => {
  const count = (tool: string, headers: Record<string, string> = {}) => {
    const body = JSON.stringify({ tool })
    return used(new Request('https://eno.vn/api/webmcp/used', { method: 'POST', headers: { host: 'eno.vn', origin: 'https://eno.vn', 'content-length': String(body.length), ...headers }, body }))
  }
  it('adds one to the tool\'s total, on the live site only, for a known tool from our own page', async () => {
    vi.stubEnv('NODE_ENV', 'production')
    expect((await count('search_listings')).status).toBe(204)
    expect(h.ops.mock.calls[0][2]).toEqual([{ family: 'webmcp', dims: 'search_listings', bucket: 0, delta: 1 }])
    h.ops.mockClear()
    await count('nonsense')
    await count('search_listings', { origin: 'https://evil.example' })
    await count('search_listings', { host: 'localhost:3000', origin: 'https://localhost:3000' })
    await count('search_listings', { 'content-length': '5000' })
    vi.stubEnv('NODE_ENV', 'test')
    await count('search_listings')
    expect(h.ops).not.toHaveBeenCalled()
  })
})
