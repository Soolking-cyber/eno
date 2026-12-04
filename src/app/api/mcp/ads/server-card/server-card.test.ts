import { describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, remaining: 1, limit: 1, resetSec: 30, windowSec: 60 }) }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.9' }))
const { GET } = await import('./route')
const { adsServerCard } = await import('@/lib/mcp/ads-server-card')
const { POST } = await import('../route')

const rpc = async (method: string, params?: object) => (await (await POST(new Request('https://eno.vn/api/mcp/ads', {
  method: 'POST', headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' }, body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params }),
}) as never)).json())

describe('the ads address: its server card', () => {
  it('describes /api/mcp/ads, in the card shape', async () => {
    const res = GET(new Request('https://eno.vn/api/mcp/ads/server-card') as never)
    expect(res.status).toBe(200)
    const card = await res.json()
    expect(card.$schema).toBe('https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json')
    expect(card.name).toMatch(/^[a-zA-Z0-9.-]+\/ads$/)
    expect(card.remotes).toHaveLength(1)
    expect(card.remotes[0].url).toMatch(/\/api\/mcp\/ads$/)
    expect(card.remotes[0].headers[0]).toMatchObject({ name: 'Authorization', isRequired: false, isSecret: true })
    expect(card.description.length).toBeLessThanOrEqual(100)
    expect(card.tools).toBeUndefined()
    expect(Object.values(card._meta as Record<string, { scopes: string[] }>)[0].scopes).toContain('ads:write')
    expect(JSON.stringify(card)).not.toMatch(/visa|itinerar|paypal/i)
  })
  it('agrees with what the server says when an agent connects', async () => {
    for (const v of ['2025-11-25', '2025-06-18', '2025-03-26', '2024-11-05']) {
      expect(adsServerCard().remotes[0].supportedProtocolVersions).toContain(v)
      const { result } = await rpc('initialize', { protocolVersion: v, capabilities: {}, clientInfo: { name: 't', version: '1' } })
      expect(result.protocolVersion).toBe(v)
      expect(result.serverInfo).toMatchObject({ title: adsServerCard().title, version: adsServerCard().version })
    }
  })
})

describe('the ads address: its tools', () => {
  it('the ad tools, and no docs tool listed, answered or named', async () => {
    const names = (await rpc('tools/list')).result.tools.map((t: { name: string }) => t.name)
    for (const n of ['get_ad_offer', 'promote_listing', 'create_ad', 'search_listings']) expect(names).toContain(n)
    for (const n of ['search_docs', 'get_doc']) {
      expect(names).not.toContain(n)
      expect((await rpc('tools/call', { name: n, arguments: {} })).error.message).toMatch(new RegExp(`^Unknown tool: ${n}\\. The docs tools are served at https://[^ ]+/api/mcp/docs$`))
    }
    expect((await rpc('initialize', { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 't', version: '1' } })).result.instructions).not.toMatch(/search_docs|get_doc\b/)
  })
})
