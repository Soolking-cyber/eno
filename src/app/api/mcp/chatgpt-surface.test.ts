import { describe, it, expect, vi, beforeEach } from 'vitest'

/**
 * ⛔ THE AD-BUYING TOOLS LIVE AT /api/mcp/ads ONLY (owner 2026-12-01, after Manufact's policy review; /chatgpt hid them since
 * 2026-11-26 — route.ts Surface, src/lib/mcp/surfaces.ts). /api/mcp and /api/mcp/chatgpt never list or run get_ad_offer /
 * promote_listing / create_ad, and /api/mcp/ads serves every tool. Each address's 401 names its own metadata document, which
 * names it exactly (RFC 9728 §3.3), and the authorization server accepts each as a resource.
 */

vi.mock('@/lib/ratelimit', () => ({
  rateLimit: vi.fn(async () => ({ success: true, remaining: 59, limit: 60, resetSec: 60, windowSec: 60 })),
}))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.7' }))
vi.mock('@/lib/api/auth', () => ({
  resolveApiKey: vi.fn(async () => ({ ok: false, status: 401, code: 'unauthorized', message: 'Missing or malformed API key.' })),
  API_RATE_PER_MIN: 600,
  API_RATE_WINDOW_SEC: 60,
}))

const HIDDEN = ['get_ad_offer', 'promote_listing', 'create_ad']
const post = (path: string, body: unknown, headers: Record<string, string> = {}) =>
  new Request(`https://eno.vn${path}`, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) }) as never
const names = async (res: Response) => ((await res.json()).result.tools as { name: string }[]).map((t) => t.name)
const LIST = { jsonrpc: '2.0', id: 1, method: 'tools/list' }
const INIT = { jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-11-25' } }

describe('the three addresses of the MCP server', { timeout: 20_000 }, () => {
  beforeEach(() => vi.resetModules())

  it('/api/mcp and /api/mcp/chatgpt list every tool but the three ad-buying ones; /api/mcp/ads lists those three and leaves out the docs tools', async () => {
    const main = await names(await (await import('./route')).POST(post('/api/mcp', LIST)))
    const chatgpt = await names(await (await import('./chatgpt/route')).POST(post('/api/mcp/chatgpt', LIST)))
    const ads = await names(await (await import('./ads/route')).POST(post('/api/mcp/ads', LIST)))
    for (const n of HIDDEN) {
      expect(ads).toContain(n)
      expect(main).not.toContain(n)
      expect(chatgpt).not.toContain(n)
    }
    const DOCS = ['search_docs', 'get_doc']
    for (const n of DOCS) { expect(main).toContain(n); expect(ads).not.toContain(n) }
    expect(main.filter((n) => !DOCS.includes(n))).toEqual(ads.filter((n) => !HIDDEN.includes(n)))
    expect(chatgpt).toEqual(main)
    expect(main).toEqual(expect.arrayContaining(['search_listings', 'list_ads', 'get_ad_stats', 'send_message']))
  })

  it('no tool on /api/mcp or /api/mcp/chatgpt names a tool that address does not serve (Manufact 2026-12-01: list_ads said "see promote_listing")', async () => {
    for (const [mod, path] of [['./route', '/api/mcp'], ['./chatgpt/route', '/api/mcp/chatgpt']] as const) {
      const { tools } = (await (await (await import(mod)).POST(post(path, LIST))).json()).result as { tools: { name: string }[] }
      for (const t of tools) for (const n of HIDDEN) expect(JSON.stringify(t), `${path} ${t.name} names ${n}`).not.toContain(n)
    }
    const { tools } = (await (await (await import('./ads/route')).POST(post('/api/mcp/ads', LIST))).json()).result as { tools: { name: string }[] }
    for (const t of tools) for (const n of ['search_docs', 'get_doc']) expect(JSON.stringify(t), `/api/mcp/ads ${t.name} names ${n}`).not.toContain(n)
  })

  it('a trailing slash is the same address', async () => {
    expect(await names(await (await import('./chatgpt/route')).POST(post('/api/mcp/chatgpt/', LIST)))).not.toContain('promote_listing')
    expect(await names(await (await import('./ads/route')).POST(post('/api/mcp/ads/', LIST)))).toContain('promote_listing')
    expect(await names(await (await import('./route')).POST(post('/api/mcp/', LIST)))).not.toContain('promote_listing')
  })

  it('the main and ChatGPT addresses introduce themselves without the ads; the ads address offers them', async () => {
    for (const [mod, path] of [['./route', '/api/mcp'], ['./chatgpt/route', '/api/mcp/chatgpt']] as const) {
      const { POST } = await import(mod)
      const r = (await (await POST(post(path, INIT))).json()).result
      expect(r.instructions, path).not.toMatch(/promote_listing|get_ad_offer|USDC|x402|an ad the shop pays/)
      expect(r.instructions, path).toMatch(/no tool makes a payment/)
      expect(r.serverInfo.description, path).not.toMatch(/ads/)
    }
    const a = (await (await (await import('./ads/route')).POST(post('/api/mcp/ads', INIT))).json()).result
    expect(a.instructions).toMatch(/promote_listing buys an ad/)
  })

  it('a hidden tool is unknown there, even with a credential', async () => {
    const auth = await import('@/lib/api/auth')
    vi.mocked(auth.resolveApiKey).mockResolvedValue({
      ok: true,
      auth: { keyId: 'k', sellerId: 's', profileId: 'p', scopes: new Set(['ads:write', 'listings:read', 'listings:write']) },
      rate: { limit: 600, remaining: 599 },
    } as never)
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    for (const [mod, path, message] of [
      // The main address says where the ad tools went (an agent re-checking a payment it made there); /chatgpt never had them.
      ['./route', '/api/mcp', `Unknown tool: promote_listing. The ad tools are served at ${OAUTH_ISSUER}/api/mcp/ads`],
      ['./chatgpt/route', '/api/mcp/chatgpt', 'Unknown tool: promote_listing'],
    ] as const) {
      const { POST } = await import(mod)
      const res = await POST(post(path, { jsonrpc: '2.0', id: 7, method: 'tools/call', params: { name: 'promote_listing', arguments: { listingId: 'x' } } }, { authorization: 'Bearer eno_live_x' }))
      expect((await res.json()).error, path).toEqual({ code: -32602, message })
    }
  })

  it('an anonymous call to a hidden tool is unknown, not a sign-in prompt; at the ads address it asks for a sign-in', async () => {
    const call = { jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'create_ad', arguments: {} } }
    for (const [mod, path] of [['./route', '/api/mcp'], ['./chatgpt/route', '/api/mcp/chatgpt']] as const) {
      const res = await (await import(mod)).POST(post(path, call))
      expect(res.status, path).toBe(200)
      expect((await res.json()).error, path).toMatchObject({ code: -32602, message: expect.stringMatching(/^Unknown tool: create_ad/) })
    }
    const ads = await (await import('./ads/route')).POST(post('/api/mcp/ads', call))
    expect(ads.status).toBe(401)
  })

  it('each 401 names its own metadata document, which names the address exactly', async () => {
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    const call = { jsonrpc: '2.0', id: 1, method: 'tools/call', params: { name: 'list_listings' } }
    for (const [mod, path, doc] of [
      ['./route', '/api/mcp', '../well-known/oauth-protected-resource/mcp/route'],
      ['./chatgpt/route', '/api/mcp/chatgpt', '../well-known/oauth-protected-resource/mcp-chatgpt/route'],
      ['./ads/route', '/api/mcp/ads', '../well-known/oauth-protected-resource/mcp-ads/route'],
    ] as const) {
      const res = await (await import(mod)).POST(post(path, call))
      expect(res.status, path).toBe(401)
      expect(res.headers.get('WWW-Authenticate'), path).toContain(`resource_metadata="${OAUTH_ISSUER}/.well-known/oauth-protected-resource${path}"`)
      // Only the ads address asks for ads:write (create_ad's scope).
      expect(res.headers.get('WWW-Authenticate')!.includes('ads:write'), path).toBe(path === '/api/mcp/ads')
      const meta = await (await (await import(doc)).GET()).json()
      expect(meta.resource, path).toBe(`${OAUTH_ISSUER}${path}`)
      // The MCP documents list the sign-in scopes (the chat pair included), never the REST API's.
      expect(meta.scopes_supported, path).toContain('messages:write')
    }
  })

  it('the checkout pilot names its own address and asks for one scope only', async () => {
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    const meta = await (await (await import('../well-known/oauth-protected-resource/mcp-pilot/route')).GET()).json()
    expect(meta).toMatchObject({ resource: `${OAUTH_ISSUER}/api/mcp/pilot`, scopes_supported: ['messages:read'] })
  })

  it('the authorization server accepts the four addresses as resources, and nothing near them', async () => {
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    const { isMcpResource } = await import('@/lib/api/oauth-grant')
    const o = OAUTH_ISSUER
    for (const r of [`${o}/api/mcp`, `${o}/api/mcp/`, `${o}/api/mcp/chatgpt`, `${o}/api/mcp/chatgpt/`, `${o}/api/mcp/ads`, `${o}/api/mcp/ads/`, `${o}/api/mcp/pilot`, `${o}/api/mcp/pilot/`]) expect(isMcpResource(r), r).toBe(true)
    for (const r of [`${o}/api/mcp/chatgpt2`, `${o}/api/mcp/ads2`, `${o}/api/mcp/pilot2`, `${o}/api/mcp/other`, o, `${o}/api/v1`, 'https://evil.test/api/mcp/ads']) expect(isMcpResource(r), r).toBe(false)
  })

  it('the x402 offer sends ad-buying agents to the ads address', async () => {
    const { MCP_URL } = await import('@/lib/ads/offer')
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    expect(MCP_URL).toBe(`${new URL(OAUTH_ISSUER).origin}/api/mcp/ads`)
  })
})
