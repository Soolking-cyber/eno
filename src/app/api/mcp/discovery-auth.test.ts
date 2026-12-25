import { describe, it, expect, vi, beforeEach } from 'vitest'

/**
 * ⛔ THE AUTH BOUNDARY OF THE MCP SERVER, PINNED IN BOTH DIRECTIONS.
 *
 * Discovery (`initialize`, `ping`, `tools/list`) is OPEN; execution (`tools/call`) is NOT.
 * Both halves matter and they fail in opposite ways:
 *
 *  · Close discovery and the server becomes invisible. It was closed until 2026-08-23, and the
 *    cost was measured: the is-agentic audit reported "MCP manifest found at
 *    /.well-known/mcp.json but PROTOCOL HANDSHAKE FAILED", then scored `MCP tool listing`,
 *    `MCP tool descriptions`, `MCP resources exposed` and `Listed in MCP registries` as
 *    "No MCP server detected" — four checks at zero for a server that was running fine.
 *  · Open execution and any anonymous caller acts on a real shop.
 *
 * A test that only checked one direction would pass while the other regressed, which is why both
 * are here.
 *
 * ⚠️ THE REFUSAL IS AT THE TRANSPORT (401), NOT PER-MESSAGE — and an earlier version of this very
 * comment claimed the opposite while the tests below asserted `status === 401`. A reviewer caught
 * the contradiction twice, in two files. 401 + `WWW-Authenticate: Bearer` is deliberate: it is how
 * an MCP client discovers the OAuth authorization server. The cost is that a batch mixing open and
 * gated methods loses its open answers too, which is the right trade for a credential error.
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

const post = (body: unknown, path = '/api/mcp') =>
  new Request(`https://eno.vn${path}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(body),
  }) as never

/**
 * ⚠️ 20s, NOT THE 5s DEFAULT, AND THE REASON IS COLD IMPORTS UNDER LOAD — not a slow assertion.
 * `beforeEach(vi.resetModules)` means every `await import('./route')` below pays the FULL module
 * graph again, and that graph reaches `root-segments.ts`, which `readdirSync`-walks every route
 * directory in the app. Measured 2026-09-19: this file runs in 2.4s on its own (80ms of import),
 * and times out at 5s inside the 306-file suite, where vitest reports ~122s of import time
 * competing across workers. Adding twenty route directories in one commit was enough to tip it.
 *
 * ⛔ IT SITS ON THE `describe`, NOT ONE `it`. A reviewer caught that the first fix contradicted its
 * own diagnosis: if `resetModules` makes EVERY test in this block pay the full import, then pinning
 * the budget on a single test just moves which one fails next. The whole block shares the cost, so
 * the whole block gets the allowance.
 *
 * ⛔ THE BUDGET WAS THE BUG, NOT THE CODE. Nothing here got slower per se — the timeout was set
 * close enough to the cold-import cost that ordinary growth in the app crosses it, which makes this
 * test fail for reasons unrelated to what it asserts. The assertions are unchanged.
 */
describe('MCP discovery is open', { timeout: 20_000 }, () => {
  beforeEach(() => vi.resetModules())

  it('initialize completes without a credential — the handshake the auditor could not finish', async () => {
    const { POST } = await import('./route')
    const res = await POST(post({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18' } }))
    expect(res.status).toBe(200)
    const body = await res.json()
    expect(body.result.protocolVersion).toBe('2025-06-18')
    // ⛔ THIS ASSERTION WAS VACUOUS AND FABLE CAUGHT IT. It read
    //     expect(name).not.toBe('eno.vn Partner API is hardcoded')
    // — comparing against a sentence that could never be the value, so it passed forever,
    // INCLUDING on a services build that really does hardcode 'eno.vn Partner API'. It claimed to
    // pin the fifth instance of this repo's recurring edition leak and pinned nothing at all, on a
    // licensing-adjacent invariant. A test that cannot fail is worse than no test: it reads as
    // covered.
    // The real pin: the name must be DERIVED from SITE_NAME, so on the services edition it must
    // say eno.forum and must not contain the marketplace's domain anywhere.
    // ONE server since 2026-11-23 (owner): "eno Agentic Commerce", a name that holds no host at all, so neither edition can
    // name the other; the edition shows in the website and icon below, which are derived.
    const { SITE_NAME } = await import('@/lib/edition')
    const { MCP_SERVER_TITLE } = await import('@/lib/mcp-registry')
    expect(MCP_SERVER_TITLE).toBe('eno Agentic Commerce')
    expect(body.result.serverInfo.name).toBe(MCP_SERVER_TITLE)
    // What directories show for the server (Manufact, mcptry, 2026-11-13): title, description, website and an icon of at
    // least 128px — the website and icon on THIS deployment's origin, never another edition's.
    const info = body.result.serverInfo
    expect(info.title).toBe(MCP_SERVER_TITLE)
    expect(info.description.length).toBeGreaterThan(40)
    expect(new URL(info.websiteUrl).host).toBe(new URL(info.icons[0].src).host)
    // …and that origin is THIS edition's own host (apex or www) — eno.vn's server must never point at eno.forum.
    expect([SITE_NAME, `www.${SITE_NAME}`]).toContain(new URL(info.websiteUrl).host)
    expect(info.websiteUrl).toMatch(/\/developers\/mcp$/)
    expect(info.icons[0]).toMatchObject({ mimeType: 'image/png', sizes: ['512x512'] })
    if (SITE_NAME !== 'eno.vn') {
      expect(JSON.stringify(body.result)).not.toContain('eno.vn')
    }
  })

  it('a tool name that is not text is an unknown tool, not the tool it spells', async () => {
    const { POST } = await import('./route')
    const { TOOLS } = await import('@/lib/mcp/tools')
    const res = await POST(post({ jsonrpc: '2.0', id: 9, method: 'tools/call', params: { name: [TOOLS[0].name], arguments: {} } }))
    expect((await res.json()).error).toMatchObject({ code: -32602, message: expect.stringMatching(/^Unknown tool/) })
  })

  it('tools/list enumerates every tool without a credential', async () => {
    const { POST } = await import('./route')
    const res = await POST(post({ jsonrpc: '2.0', id: 2, method: 'tools/list' }))
    expect(res.status).toBe(200)
    const { result } = await res.json()
    expect(result.tools.length).toBeGreaterThan(0)
    for (const t of result.tools) {
      expect(t.name, 'every tool needs a name').toBeTruthy()
      expect(t.description, `${t.name} needs a description — the audit scores descriptions`).toBeTruthy()
    }
  })

  it('tools/list describes every argument and carries read/write hints that match the scopes', async () => {
    // Directories (mcptry, 2026-11-13) score both, and an agent picks a tool and fills its arguments from this text
    // alone. Every property at every depth (the listing rows of bulk/sync too) needs a description.
    const { POST } = await import('./route')
    const { TOOLS } = await import('@/lib/mcp/tools')
    // The ads address lists every tool (src/lib/mcp/surfaces.ts), so every one is checked here.
    const res = await POST(post({ jsonrpc: '2.0', id: 4, method: 'tools/list' }, '/api/mcp/ads'))
    const { result } = await res.json()
    type Schema = { properties?: Record<string, Schema & { description?: string }>; items?: Schema; anyOf?: Schema[]; oneOf?: Schema[]; allOf?: Schema[] }
    const undescribed = (s: Schema | undefined, at: string): string[] => !s ? [] : [
      ...Object.entries(s.properties ?? {}).flatMap(([k, p]) => [...(p.description ? [] : [`${at}.${k}`]), ...undescribed(p, `${at}.${k}`)]),
      ...undescribed(s.items, `${at}[]`),
      ...[...(s.anyOf ?? []), ...(s.oneOf ?? []), ...(s.allOf ?? [])].flatMap((x) => undescribed(x, at)),
    ]
    expect(result.tools.flatMap((t: { name: string; inputSchema: Schema }) => undescribed(t.inputSchema, t.name))).toEqual([])
    type Obj = Schema & { required?: string[]; additionalProperties?: unknown }
    const looseOrOptional = (s: Obj | undefined, at: string): string[] => !s ? [] : [
      ...(s.properties && s.additionalProperties !== false ? [`${at}: open object`] : []),
      ...Object.keys(s.properties ?? {}).filter((k) => !(s.required ?? []).includes(k)).map((k) => `${at}.${k}: optional`),
      ...Object.entries(s.properties ?? {}).flatMap(([k, p]) => looseOrOptional(p as Obj, `${at}.${k}`)),
      ...looseOrOptional(s.items as Obj | undefined, `${at}[]`),
      ...[...(s.anyOf ?? []), ...(s.oneOf ?? []), ...(s.allOf ?? [])].flatMap((x) => looseOrOptional(x as Obj, at)),
    ]
    // The shop, chat and ad tools (TOOLS): hints, titles and outputs. The search and docs tools beside them are reads that
    // need no credential (their hints: search.test.ts, docs.test.ts); their outputs follow the same format, checked after.
    const shopTools = result.tools.filter((t: { name: string }) => TOOLS.some((x) => x.name === t.name))
    expect(shopTools.length).toBe(TOOLS.length)
    for (const t of shopTools) {
      const scope = TOOLS.find((x) => x.name === t.name)!.scope
      // A hint is not enforcement (the key's scopes are), but a read hint on a write tool would let a client skip asking.
      expect(t.annotations?.readOnlyHint, `${t.name}: readOnlyHint must say what its scope says`).toBe(scope.endsWith(':read'))
      // ChatGPT's review wants all three hints as booleans on EVERY tool, a read included; Claude's directory wants a title.
      for (const hint of ['openWorldHint', 'destructiveHint', 'idempotentHint']) {
        expect(typeof t.annotations?.[hint], `${t.name} needs ${hint}`).toBe('boolean')
      }
      if (t.annotations.readOnlyHint) expect(t.annotations.destructiveHint, `${t.name}: a read cannot be destructive`).toBe(false)
      // A write changes what the public sees or posts to the shop's webhooks: open world (OpenAI's scan, 2026-11-14).
      // Only delete_webhook, which forgets an endpoint, and the reads stay closed.
      expect(t.annotations.openWorldHint, `${t.name}: openWorldHint`).toBe(!t.annotations.readOnlyHint && t.name !== 'delete_webhook')
      expect(t.title, `${t.name} needs a title`).toBeTruthy()
      // THE OUTPUT FORMAT (2026-11-15, tools.ts "Output schemas"): every object is closed, every key required (a value
      // that does not apply is null), every field described. Safe because each answer is built key by key by a projection
      // pinned to its schema at compile time, and output-schemas*.test.ts parses every handler's answer with it.
      expect(t.outputSchema?.type, `${t.name} needs an outputSchema`).toBe('object')
      expect(looseOrOptional(t.outputSchema, t.name), `${t.name}: every output object closed, every key required`).toEqual([])
      expect(undescribed(t.outputSchema, `${t.name}→`), `${t.name}: every output field described`).toEqual([])
      expect(t.outputSchema.$schema, `${t.name}: no meta-schema URI for a client validator to choke on`).toBeUndefined()
      expect(t.title.length, `${t.name}: a title is a short label`).toBeLessThanOrEqual(40)
    }
    // The search and docs tools answer in the same output format since 2026-11-24 (Manufact scored their open shapes
    // 30–80); search.test.ts and docs.test.ts parse every answer with it.
    const publicTools = result.tools.filter((t: { name: string }) => !TOOLS.some((x) => x.name === t.name))
    expect(publicTools.length).toBeGreaterThan(0)
    for (const t of publicTools) {
      expect(looseOrOptional(t.outputSchema, t.name), `${t.name}: every output object closed, every key required`).toEqual([])
      expect(undescribed(t.outputSchema, `${t.name}→`), `${t.name}: every output field described`).toEqual([])
      expect(t.title.length, `${t.name}: a title is a short label`).toBeLessThanOrEqual(40)
    }
  })

  it('one server: the search and docs tools are listed and answer WITHOUT a credential; a shop tool still asks for one', async () => {
    const { POST } = await import('./route')
    const { TOOLS } = await import('@/lib/mcp/tools')
    const { SEARCH_TOOLS } = await import('./search/tools')
    const { DOCS_TOOLS } = await import('@/lib/mcp/docs-tools')
    const { AD_BUYING_TOOLS } = await import('@/lib/mcp/surfaces')
    const names = (await (await POST(post({ jsonrpc: '2.0', id: 1, method: 'tools/list' }))).json()).result.tools.map((t: { name: string }) => t.name)
    expect(names).toEqual([...SEARCH_TOOLS, ...TOOLS, ...DOCS_TOOLS].map((t) => t.name).filter((n) => !AD_BUYING_TOOLS.has(n)))
    expect(new Set(names).size, 'no name is served twice').toBe(names.length)
    const open = await POST(post({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'list_categories', arguments: {} } }))
    expect(open.status).toBe(200)
    const body = await open.json()
    expect(body.result.isError).toBeUndefined()
    expect(body.result.structuredContent.categories.length).toBeGreaterThan(0)
    expect(body.result.structuredContent.categories.some((c: { slug: string }) => c.slug === 'teachers'), 'teachers are not served here either').toBe(false)
    // In one batch with a public call, a shop call still makes the whole request ask for a credential.
    const shut = await POST(post([
      { jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'list_categories', arguments: {} } },
      { jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'get_shop', arguments: {} } },
    ]))
    expect(shut.status).toBe(401)
    expect(shut.headers.get('www-authenticate')).toContain('resource_metadata=')
    // A keyless body too large to be a search is a shop call (bulk import, sync): the sign-in challenge, never a bare 413.
    const big = await POST(post({ jsonrpc: '2.0', id: 5, method: 'tools/call', params: { name: 'bulk_create_listings', arguments: { listings: [{ title: 'x'.repeat(70_000) }] } } }))
    expect(big.status).toBe(401)
    expect(big.headers.get('www-authenticate')).toContain('resource_metadata=')
  })

  it('⛔ tools/list never advertises a services surface — the licensing pin', async () => {
    // codex's catch, and it is the right one to make: opening tools/list means the tool registry
    // is now published to every ANONYMOUS caller on BOTH editions. The blanket 401 used to hide
    // whatever was in it. `src/lib/mcp/tools.ts` has no edition filter at all — verified — so the
    // ONLY thing keeping eno.vn compliant is that every tool is a generic storefront operation.
    // That is true today (15 tools: get_shop … delete_webhook, zero services vocabulary) and this
    // is what makes it stay true: add a visa/itinerary/PayPal tool to the shared registry and the
    // marketplace edition starts advertising it to crawlers, silently.
    const { POST } = await import('./route')
    const res = await POST(post({ jsonrpc: '2.0', id: 9, method: 'tools/list' }))
    const blob = JSON.stringify((await res.json()).result).toLowerCase()
    for (const word of ['visa', 'itinerary', 'paypal', 'e-visa', 'evisa']) {
      expect(blob, `tools/list must never name "${word}" — eno.vn may not describe that surface`).not.toContain(word)
    }
  })

  it('a browser opening the server URL is sent to the setup page; an MCP client GET still gets 405', async () => {
    const { GET } = await import('./route')
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    const get = (accept: string) => GET(new Request('https://eno.vn/api/mcp', { headers: { accept } }) as never)
    const browser = await get('text/html,application/xhtml+xml,*/*;q=0.8')
    expect(browser.status).toBe(308)
    expect(browser.headers.get('location')).toBe(`${OAUTH_ISSUER}/developers/mcp`)
    const { SITE_NAME } = await import('@/lib/edition')
    expect([SITE_NAME, `www.${SITE_NAME}`]).toContain(new URL(browser.headers.get('location')!).host)
    expect(browser.headers.get('vary')).toBe('Accept')
    expect((await get('text/event-stream')).headers.get('vary')).toBe('Accept')
    // The transport spec has a client's GET ask for a stream; this server has none, so that stays a 405.
    expect((await get('text/event-stream')).status).toBe(405)
    expect((await get('application/json, text/event-stream')).status).toBe(405)
    // Any other GET without a credential is a scanner probing the URL: the protected resource's 401 + WWW-Authenticate.
    const probe = await get('')
    expect(probe.status).toBe(401)
    expect(probe.headers.get('www-authenticate')).toMatch(/^Bearer resource_metadata="https:\/\/[^"]+\/\.well-known\/oauth-protected-resource\/api\/mcp"/)
    expect((await get('*/*')).status).toBe(401)
    // With a credential it is a client that knows the server: the 405, whatever it accepts.
    const keyed = await GET(new Request('https://eno.vn/api/mcp', { headers: { accept: '*/*', authorization: 'Bearer eno_live_x' } }) as never)
    expect(keyed.status).toBe(405)
  })

  it('speaks MCP 2025-11-25 and negotiates any requested revision and stays lenient on the version header', async () => {
    const { POST } = await import('./route')
    const init = (v?: string) => POST(post({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { ...(v ? { protocolVersion: v } : {}), capabilities: {}, clientInfo: { name: 't', version: '1' } } }) as never)
    expect((await (await init('2025-11-25')).json()).result.protocolVersion).toBe('2025-11-25')
    expect((await (await init('2025-06-18')).json()).result.protocolVersion).toBe('2025-06-18')
    expect((await (await init('1999-01-01')).json()).result.protocolVersion).toBe('2025-11-25')
    // A newer client may send its own version as a header on `initialize`: it still negotiates, never a 400 (review).
    const initWithHeader = new Request('https://eno.vn/api/mcp', { method: 'POST', headers: { 'content-type': 'application/json', 'mcp-protocol-version': '2099-01-01' }, body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'initialize', params: { protocolVersion: '2099-01-01', capabilities: {}, clientInfo: { name: 't', version: '1' } } }) })
    const r = await POST(initWithHeader as never)
    expect(r.status).toBe(200)
    expect((await r.json()).result.protocolVersion).toBe('2025-11-25')
    // Lenient on the header, as before: a request naming any version is still served.
    const later = (v: string) => new Request('https://eno.vn/api/mcp', { method: 'POST', headers: { 'content-type': 'application/json', 'mcp-protocol-version': v }, body: JSON.stringify({ jsonrpc: '2.0', id: 3, method: 'ping' }) })
    expect((await POST(later('2025-11-25') as never)).status).toBe(200)
    expect((await POST(later('2099-01-01') as never)).status).toBe(200)
  })

  it('MCP Apps: list_listings and get_listing name the card page; it lists and reads without a credential', async () => {
    const { POST } = await import('./route')
    const { SHOP_UI_URI, UI_MIME } = await import('@/lib/mcp/apps')
    const tools = (await (await POST(post({ jsonrpc: '2.0', id: 1, method: 'tools/list' }))).json()).result.tools as Array<{ name: string; _meta?: { ui?: { resourceUri?: string } } }>
    expect(tools.filter((t) => t._meta?.ui?.resourceUri === SHOP_UI_URI).map((t) => t.name).sort()).toEqual(['get_listing', 'list_listings'])
    const init = (await (await POST(post({ jsonrpc: '2.0', id: 2, method: 'initialize', params: { protocolVersion: '2025-11-25', capabilities: {}, clientInfo: { name: 't', version: '1' } } }))).json()).result
    expect(init.capabilities.resources).toBeDefined()
    const list = (await (await POST(post({ jsonrpc: '2.0', id: 3, method: 'resources/list' }))).json()).result.resources
    const { SEARCH_UI_URI } = await import('@/lib/mcp/apps')
    // The two card pages, then the skills' SKILL.md files (src/lib/mcp/skills.ts).
    expect(list.slice(0, 2)).toEqual([expect.objectContaining({ uri: SEARCH_UI_URI, mimeType: UI_MIME }), expect.objectContaining({ uri: SHOP_UI_URI, mimeType: UI_MIME })])
    expect(list.slice(2).length).toBeGreaterThan(0)
    for (const r of list.slice(2)) expect(r).toMatchObject({ uri: expect.stringMatching(/^skill:\/\/eno\/[a-z-]+\/SKILL\.md$/), mimeType: 'text/markdown' })
    const read = await POST(post({ jsonrpc: '2.0', id: 4, method: 'resources/read', params: { uri: SHOP_UI_URI } }))
    expect(read.status).toBe(200)
    expect((await read.json()).result.contents[0].mimeType).toBe(UI_MIME)
    const missing = (await (await POST(post({ jsonrpc: '2.0', id: 5, method: 'resources/read', params: { uri: 'ui://eno/nope.html' } }))).json())
    expect(missing.error.code).toBe(-32002)
  })

  it('ping answers without a credential', async () => {
    const { POST } = await import('./route')
    expect((await POST(post({ jsonrpc: '2.0', id: 3, method: 'ping' }))).status).toBe(200)
  })
})

describe('MCP execution stays closed', () => {
  beforeEach(() => vi.resetModules())

  it('⛔ tools/call without a credential is refused', async () => {
    const { POST } = await import('./route')
    const res = await POST(post({ jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'list_listings', arguments: {} } }))
    expect(res.status).toBe(401)
    const body = await res.json()
    expect(body.error).toBeTruthy()
    // The challenge points MCP clients at "Sign in with eno" (RFC 9728 §5.1): Claude's and ChatGPT's connectors find
    // the authorization server only through it, and a browser client must be allowed to read it.
    const { OAUTH_ISSUER } = await import('@/lib/api/oauth')
    expect(res.headers.get('www-authenticate')).toBe(`Bearer resource_metadata="${OAUTH_ISSUER}/.well-known/oauth-protected-resource/api/mcp", scope="listings:read listings:write analytics:read messages:read messages:write"`)
    expect(res.headers.get('access-control-expose-headers')).toContain('WWW-Authenticate')
  })

  it('an unknown tool is -32602 "Unknown tool" without a credential too — never a sign-in 401 (orank\'s error probe, 2026-12-08)', async () => {
    const { POST } = await import('./route')
    const res = await POST(post({ jsonrpc: '2.0', id: 7, method: 'tools/call', params: { name: 'no_such_tool', arguments: {} } }))
    expect(res.status).toBe(200)
    const body = await res.json()
    expect(body.id).toBe(7)
    expect(body.error.code).toBe(-32602)
    expect(body.error.message).toMatch(/^Unknown tool: no_such_tool\. tools\/list names every tool here\.$/)
    // No name at all is an unknown tool as well.
    const none = await (await POST(post({ jsonrpc: '2.0', id: 8, method: 'tools/call', params: { arguments: {} } }))).json()
    expect(none.error.code).toBe(-32602)
    // A real shop tool still asks for a credential.
    expect((await POST(post({ jsonrpc: '2.0', id: 9, method: 'tools/call', params: { name: 'list_listings', arguments: {} } }))).status).toBe(401)
  })

  it('⛔ a batch mixing open and gated methods does not smuggle the gated one through', async () => {
    const { POST } = await import('./route')
    const res = await POST(post([
      { jsonrpc: '2.0', id: 5, method: 'tools/list' },
      { jsonrpc: '2.0', id: 6, method: 'tools/call', params: { name: 'list_listings', arguments: {} } },
    ]))
    // The presence of ANY tools/call makes the whole request require a credential.
    expect(res.status).toBe(401)
  })
})
