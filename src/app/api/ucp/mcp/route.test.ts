import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * UCP over MCP, end to end over the real checkout, idempotency and tool code (kv, the limiter, the profile fetch and the
 * listing read are stand-ins): the spec's tool names and shapes, its error codes with their HTTP status, the budgets shared
 * with REST, retries by key, and that nothing is answered to another platform.
 */
const h = vi.hoisted(() => {
  process.env.NEXT_PUBLIC_ENO_EDITION = 'marketplace'
  return { kv: new Map<string, unknown>(), kvDown: false, refuse: new Set<string>(), limits: [] as string[], fetch: vi.fn(), search: vi.fn() }
})
vi.mock('@/lib/ratelimit', () => ({
  kv: {
    get: async (k: string) => { if (h.kvDown && k.startsWith('ucp:idem')) throw new Error('kv down'); return h.kv.has(k) ? structuredClone(h.kv.get(k)) : null },
    set: async (k: string, v: unknown, o?: { nx?: boolean }) => { if (o?.nx && h.kv.has(k)) return null; h.kv.set(k, structuredClone(v)); return 'OK' },
    del: async (k: string) => { h.kv.delete(k) },
  },
  rateLimit: async (name: string) => { h.limits.push(name); return { success: !h.refuse.has(name), resetSec: 17 } },
}))
vi.mock('@/lib/ssrf', () => ({ safeFetch: h.fetch }))
vi.mock('@/lib/log', () => ({ logError: vi.fn(), logInfo: vi.fn() }))
vi.mock('@/lib/db', () => ({ db: { listingAd: { findMany: async () => [], findUnique: async () => null } } }))
vi.mock('@/lib/ucp/ad-item', async (orig) => ({ ...(await orig<typeof import('@/lib/ucp/ad-item')>()), adTarget: async (id: string) => (id === 'L1' ? { listingId: 'L1', title: 'Flat', image: null, url: 'https://eno.vn/listings/L1' } : null) }))
vi.mock('@/lib/ucp/catalog', async (orig) => ({ ...(await orig<typeof import('@/lib/ucp/catalog')>()), ucpSearch: h.search }))

const { POST, GET } = await import('./route')
const { UCP_MCP_TOOLS, ucpMcpDescriptors } = await import('@/lib/ucp/mcp')
const { UcpRequestError } = await import('@/lib/ucp/catalog')

const PLATFORM = 'https://agent.example/.well-known/ucp'
const PROFILE = { ucp: { version: '2026-08-25', capabilities: { 'dev.ucp.shopping.checkout': [{ version: '2026-08-25' }] } } }
const send = async (body: unknown, headers: Record<string, string> = {}) => {
  const res = await POST(new Request('https://eno.vn/api/ucp/mcp', { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: typeof body === 'string' ? body : JSON.stringify(body) }))
  const text = await res.text()
  return { status: res.status, headers: res.headers, json: text ? JSON.parse(text) : null }
}
const call = (name: string, args: unknown, id: number | string = 1) => send({ jsonrpc: '2.0', id, method: 'tools/call', params: { name, arguments: args } })
const meta = (key?: string, profile = PLATFORM) => ({ 'ucp-agent': { profile }, ...(key ? { 'idempotency-key': key } : {}) })
const week = { line_items: [{ item: { id: 'ad:L1:week' }, quantity: 1 }] }
const create = async (key?: string) => (await call('create_checkout', { meta: meta(key), checkout: week })).json.result.structuredContent

beforeEach(() => {
  h.kv.clear(); h.kvDown = false; h.refuse.clear(); h.limits.length = 0
  h.fetch.mockReset(); h.fetch.mockImplementation(async () => new Response(JSON.stringify(PROFILE), { status: 200 }))
  h.search.mockReset(); h.search.mockResolvedValue({ ucp: { version: '2026-08-25' }, products: [] })
})

describe('the protocol', () => {
  it('initialize, ping, tools/list; a notification is accepted and answers nothing', async () => {
    expect((await send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18' } })).json.result).toMatchObject({ protocolVersion: '2025-06-18', capabilities: { tools: {} } })
    expect((await send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2024-11-05' } })).json.result.protocolVersion).toBe('2025-11-25')
    expect((await send({ jsonrpc: '2.0', id: 'a', method: 'ping' })).json).toEqual({ jsonrpc: '2.0', id: 'a', result: {} })
    const list = (await send({ jsonrpc: '2.0', id: 1, method: 'tools/list' })).json.result.tools as { name: string }[]
    // The spec's own names (mcp.openrpc.json): every core checkout tool, and the two catalog capabilities the profile lists.
    expect(list.map((t) => t.name)).toEqual(['create_checkout', 'get_checkout', 'update_checkout', 'complete_checkout', 'cancel_checkout', 'search_catalog', 'lookup_catalog', 'get_product'])
    const note = await send({ jsonrpc: '2.0', method: 'tools/call', params: { name: 'create_checkout' } })
    expect([note.status, note.json]).toEqual([202, null])
  })

  it('refuses bad JSON, a batch, an unknown method, tool or protocol version, and GET', async () => {
    expect(await send('{')).toMatchObject({ status: 400, json: { error: { code: -32700 } } })
    expect(await send([{ jsonrpc: '2.0', id: 1, method: 'ping' }])).toMatchObject({ status: 400, json: { error: { code: -32600 } } })
    expect(await send('null')).toMatchObject({ status: 400, json: { id: null, error: { code: -32600 } } })
    expect((await send({ jsonrpc: '2.0', id: 1, method: 'nope' })).json.error.code).toBe(-32601)
    expect((await call('nope', {})).json.error).toMatchObject({ code: -32602, message: 'Unknown tool: nope' })
    expect((await send({ jsonrpc: '2.0', id: 1, method: 'ping' }, { 'mcp-protocol-version': '1999-01-01' })).status).toBe(400)
    expect(GET().status).toBe(405)
  })

  it('every tool and every field says what it is, and the list stays small (ora docks a list over 10,000 tokens)', () => {
    const undescribed: string[] = []
    const walk = (s: any, at: string) => {
      for (const [k, v] of Object.entries((s?.properties ?? {}) as Record<string, any>)) { if (!v.description) undescribed.push(`${at}.${k}`); walk(v, `${at}.${k}`) }
      if (s?.items) walk(s.items, `${at}[]`)
    }
    for (const t of ucpMcpDescriptors()) { expect(t.title && t.description).toBeTruthy(); walk(t.inputSchema, `${t.name}.in`); walk(t.outputSchema, `${t.name}.out`) }
    expect(undescribed).toEqual([])
    expect(JSON.stringify(ucpMcpDescriptors().map(({ outputSchema: _o, ...t }) => t)).length / 4).toBeLessThan(5_000)
  })
})

describe('checkout', () => {
  it('create → get → update → complete → cancel, each the UCP object as structuredContent and as text', async () => {
    const made = (await call('create_checkout', { meta: meta(), checkout: week })).json.result
    expect(JSON.parse(made.content[0].text)).toEqual(made.structuredContent)
    const c = made.structuredContent
    expect(c).toMatchObject({ status: 'requires_escalation', currency: 'VND', totals: [{ amount: 99000 }, { amount: 99000 }] })
    expect(c.continue_url).toMatch(new RegExp(`/dashboard/ads/pay/${c.id}$`))
    expect((await call('get_checkout', { meta: meta(), id: c.id })).json.result.structuredContent.id).toBe(c.id)
    const month = { line_items: [{ item: { id: 'ad:L1:month' } }] }
    expect((await call('update_checkout', { meta: meta(), id: c.id, checkout: month })).json.result.structuredContent.totals[1].amount).toBe(349000)
    expect((await call('complete_checkout', { meta: meta('k-done'), id: c.id, checkout: {} })).json.result.structuredContent.status).toBe('requires_escalation')
    expect((await call('cancel_checkout', { meta: meta('k-cancel'), id: c.id })).json.result.structuredContent.status).toBe('canceled')
  })

  it('a checkout answers only the platform that made it', async () => {
    const c = await create()
    const other = await call('get_checkout', { meta: meta(undefined, 'https://other.example/ucp'), id: c.id })
    expect(other.json.result.structuredContent).toMatchObject({ ucp: { status: 'error' }, messages: [{ code: 'not_found' }] })
  })

  it('what cannot be sold is a result to act on, not a transport error', async () => {
    const out = await call('create_checkout', { meta: meta(), checkout: { line_items: [{ item: { id: 'some-phone' } }] } })
    expect(out.status).toBe(200)
    expect(out.json.result.structuredContent.messages[0]).toMatchObject({ code: 'item_unavailable', path: '$.line_items[0].item.id' })
  })

  it('a missing, unreadable or incompatible platform profile: the spec\'s discovery codes', async () => {
    for (const m of [undefined, {}, { 'ucp-agent': {} }, meta(undefined, 'http://a.example/p')]) {
      expect(await call('create_checkout', { meta: m, checkout: week })).toMatchObject({ status: 400, json: { error: { code: -32001, data: { code: 'invalid_profile_url' } } } })
    }
    expect(h.fetch).not.toHaveBeenCalled()
    h.fetch.mockRejectedValueOnce(new Error('timeout'))
    expect(await call('create_checkout', { meta: meta(undefined, 'https://slow.example/ucp'), checkout: week })).toMatchObject({ status: 424, json: { error: { code: -32001, data: { code: 'profile_unreachable' } } } })
    h.fetch.mockResolvedValueOnce(new Response(JSON.stringify({ ucp: { capabilities: {} } }), { status: 200 }))
    expect((await call('create_checkout', { meta: meta(undefined, 'https://old.example/ucp'), checkout: week })).json.result.structuredContent.messages[0].code).toBe('capabilities_incompatible')
  })

  it('wrong arguments come back as a tool error the agent can fix; complete and cancel need a key', async () => {
    const bad = await call('create_checkout', { meta: meta(), checkout: {} })
    expect(bad.json.result).toMatchObject({ isError: true, structuredContent: { messages: [{ code: 'invalid_request' }] } })
    expect(bad.json.result.structuredContent.messages[0].content).toContain('checkout.line_items')
    for (const tool of ['complete_checkout', 'cancel_checkout']) for (const key of [undefined, '   ']) expect((await call(tool, { meta: meta(key), id: 'chk_x' })).json.result.isError).toBe(true)
  })

  it('⛔ complete never calls an odd payment a "recoverable" mistake: it answers the checkout, with the payment refused', async () => {
    const c = await create()
    for (const checkout of [undefined, null, { payment: null }]) {
      const out = (await call('complete_checkout', { meta: meta('k'), id: c.id, checkout })).json.result
      expect(out.isError).toBeUndefined()
      expect(out.structuredContent).toMatchObject({ id: c.id, messages: [{ code: 'buyer_handoff' }] })
    }
    for (const checkout of [{ payment: 'x' }, { payment: { instruments: [{ handler_id: 7 }] } }]) {
      const out = (await call('complete_checkout', { meta: meta('k'), id: c.id, checkout })).json.result
      expect(out.isError).toBeUndefined()
      expect(out.structuredContent.messages.map((m: { code: string; severity: string }) => [m.code, m.severity])).toEqual([['buyer_handoff', 'requires_buyer_input'], ['payment_failed', 'requires_buyer_input']])
    }
  })

  it('the same key answers the same checkout; a different line under it is refused; another tool never replays it', async () => {
    const a = await create('k1')
    const again = (await call('create_checkout', { meta: meta('k1'), checkout: week }, 99)).json
    expect([again.id, again.result.structuredContent.id]).toEqual([99, a.id])
    expect(await call('create_checkout', { meta: meta('k1'), checkout: { line_items: [{ item: { id: 'ad:L1:month' } }] } })).toMatchObject({ status: 409, json: { error: { code: -32000, data: { code: 'idempotency_key_reused' } } } })
    const b = await create('k2')
    expect(b.id).not.toBe(a.id)
    expect((await call('cancel_checkout', { meta: meta('k1'), id: a.id })).json.result.structuredContent).toMatchObject({ id: a.id, status: 'canceled' })
    expect((await call('cancel_checkout', { meta: meta('k1'), id: b.id })).json.result.structuredContent).toMatchObject({ id: b.id, status: 'canceled' })
  })

  it('key storage down → 503 and nothing runs; a card sent by mistake is stored nowhere', async () => {
    h.kvDown = true
    expect(await call('create_checkout', { meta: meta('k1'), checkout: week })).toMatchObject({ status: 503, json: { error: { code: -32000 } } })
    h.kvDown = false
    const before = h.kv.size
    const card = { payment: { instruments: [{ id: 'p', handler_id: 'x', type: 'card', credential: { number: '4242424242424242' } }] } }
    await call('create_checkout', { meta: meta('k3'), checkout: { ...week, ...card } })
    expect(h.kv.size).toBeGreaterThan(before)
    expect(JSON.stringify([...h.kv])).not.toContain('4242')
    // The key's hash leaves the payment out too: the same call without it is the same call.
    expect((await call('create_checkout', { meta: meta('k3'), checkout: week })).status).toBe(200)
  })
})

describe('budgets and the catalog', () => {
  it('spends REST\'s own buckets, the address first; a refusal is -32000 with 429 and when to retry', async () => {
    await create()
    expect(h.limits).toEqual(['ucp-mcp-ip', 'ucp-chk-ip', 'ucp-chk-global', 'ucp-agent-fetch', 'ucp-agent-fetch-all', 'ucp-chk-create-ip', 'ucp-chk-create-profile'])
    for (const bucket of ['ucp-mcp-ip', 'ucp-chk-ip', 'ucp-chk-create-ip']) {
      h.refuse = new Set([bucket]); h.limits.length = 0
      const out = await call('create_checkout', { meta: meta(), checkout: week })
      expect(out).toMatchObject({ status: 429, json: { error: { code: -32000, data: { retry_after: 17 } } } })
      expect(out.headers.get('retry-after')).toBe('17')
      expect(h.limits.at(-1), 'a refused address spends no shared budget').toBe(bucket)
    }
  })

  it('reads the catalog without a platform profile, passes the search through, and says what was wrong with one', async () => {
    const out = await call('search_catalog', { catalog: { query: 'iphone', filters: { price: { max: 5_000_000 } } } })
    expect(out.json.result.structuredContent.products).toEqual([])
    expect(h.search).toHaveBeenCalledWith({ query: 'iphone', filters: { price: { max: 5_000_000 } } })
    expect(h.limits).toEqual(['ucp-mcp-ip', 'ucp-ip', 'ucp-global'])
    h.search.mockRejectedValueOnce(new UcpRequestError('invalid_cursor', 'Not a cursor of ours.'))
    expect((await call('search_catalog', { catalog: {} })).json.result).toMatchObject({ isError: true, structuredContent: { messages: [{ code: 'invalid_cursor' }] } })
    h.search.mockRejectedValueOnce(new Error('db down'))
    expect(await call('search_catalog', { catalog: {} })).toMatchObject({ status: 500, json: { error: { code: -32603 } } })
  })

  it('looks up the ad for a listing with its prices', async () => {
    const one = (await call('get_product', { catalog: { id: 'ad:L1' } })).json.result.structuredContent
    expect(one.product.variants.map((v: { price: { amount: number } }) => v.price.amount)).toEqual([99000, 349000, 899000])
    expect((await call('get_product', { catalog: { id: 'ad:GONE' } })).json.result.structuredContent.messages[0].code).toBe('not_found')
  })

  it('answers fit the output schema each tool declares', async () => {
    const c = await create()
    const tool = (n: string) => UCP_MCP_TOOLS.find((t) => t.name === n)!
    expect(tool('create_checkout').output.safeParse(c).success).toBe(true)
    const gone = (await call('get_checkout', { meta: meta(), id: 'chk_nope' })).json.result.structuredContent
    expect(tool('get_checkout').output.safeParse(gone).success).toBe(true)
    const ad = (await call('lookup_catalog', { catalog: { ids: ['ad:L1:month', 'ad:GONE'] } })).json.result.structuredContent
    expect(tool('lookup_catalog').output.safeParse(ad).success).toBe(true)
  })
})
