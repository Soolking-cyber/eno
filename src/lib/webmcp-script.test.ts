// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { readFileSync } from 'node:fs'
import { HANDOFF_KEY, handoffFields, parseHandoff } from './price-handoff'
import { buildWebmcpScript, FOR_SALE_CATEGORIES, SIGNED_IN_TOOLS, SITE_TEXT_ONLY_TOOLS, WEBMCP_DESCRIPTION_MAX, WEBMCP_DESCRIPTIONS, WEBMCP_HEADERS, WEBMCP_OUTPUTS, WEBMCP_TOOL_NAMES, WEBMCP_TRIAL_TOKEN, WRITE_TOOLS, webmcpDescription, type WebMcpDescriptor } from './webmcp-script'

/**
 * WebMCP (/webmcp.js, built by src/lib/webmcp-script.ts from the search server's tool list, loaded by a plain <script src>
 * in src/app/[lang]/layout.tsx). These tests RUN the generated script. Pinned: nothing at all without `modelContext` or
 * inside a frame; the server's read-only tools only, each registered once per document, exactly as the server describes
 * them, every call a cookie-less tools/call on /api/mcp/search; the two visitor tools (2026-11-19) on the visitor's own
 * session, on the endpoints the page's buttons call; the shape ora.ai's reader credits (a local read from
 * `document.modelContext || navigator.modelContext`, then `mc.registerTool({...})` with literal objects).
 */

vi.mock('@/lib/db', () => ({ db: {} }))

const READ = { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false }
const TOOLS: WebMcpDescriptor[] = [
  { name: 'search_listings', description: 'Search', inputSchema: { type: 'object', properties: { q: { type: 'string' } } }, annotations: { title: 'Search', ...READ } },
  { name: 'get_listing_details', description: 'Details', inputSchema: { type: 'object', properties: { id: { type: 'string' } }, required: ['id'] }, annotations: { title: 'Details', ...READ } },
  // A tool the server does NOT mark read-only: never offered to the page's agent.
  { name: 'post_listing', description: 'Writes', inputSchema: { type: 'object', properties: {} }, annotations: { readOnlyHint: false } },
]

function okFetch() {
  return vi.fn(async (_url: string, init: RequestInit) => {
    const body = JSON.parse(String(init.body)) as { params: { name: string } }
    const row = { id: 'abc', title: `called ${body.params.name}`, price: 5, price_unit: 'VND', listing_type: 'wanted', location: 'gần Quận 10 (Phường 12)', district: 'Quận 1', city: 'Phường 12', image: 'x' }
    const answers: Record<string, unknown> = {
      search_listings: { total: 1, listings: [row], next_offset: null, capped: false },
      get_listing_details: { listing: { ...row, description: 'd'.repeat(900), condition: null, images: ['1', '2', '3'], url: 'u' } },
      list_categories: { categories: [{ slug: 'rentals', name: 'Rentals', name_vi: 'Thuê', subcategories: [{ slug: 'room', name: 'Room', name_vi: 'Phòng' }] }] },
    }
    const answer = answers[body.params.name]
    const result = { content: [{ type: 'text', text: JSON.stringify(answer) }], structuredContent: answer }
    return new Response(JSON.stringify({ jsonrpc: '2.0', id: 1, result }), { headers: { 'content-type': 'application/json' } })
  })
}
/** The requests that do something: every use also sends its count (/api/webmcp/used), which has its own test. */
const real = (fetch: ReturnType<typeof vi.fn>) => (fetch.mock.calls as unknown as [string, RequestInit][]).filter(([u]) => u !== '/api/webmcp/used')
const names = (registerTool: ReturnType<typeof vi.fn>) => registerTool.mock.calls.map((c) => c[0].name)
const READS = ['search_listings', 'get_listing_details']
const WRITES = WRITE_TOOLS.map((w) => w.tool.name)
const ALL = [...READS, ...WRITES]
const tool = (registerTool: ReturnType<typeof vi.fn>, name: string) => registerTool.mock.calls.find((c) => c[0].name === name)![0]

/** One document serves every test here: a script's listeners go with its test. */
const listeners: [string, () => void][] = []
const listen = document.addEventListener.bind(document)
/** A fresh document's run of the script built from `tools`. */
function run(tools: WebMcpDescriptor[] = TOOLS) {
  delete (window as unknown as { __enoWebMcp?: boolean }).__enoWebMcp
  const source = buildWebmcpScript(tools)
  vi.spyOn(document, 'addEventListener').mockImplementation(((type: string, fn: () => void) => { listeners.push([type, fn]); listen(type, fn) }) as typeof document.addEventListener)
  const start = () => new Function(source)()
  start()
  return { again: start }
}
function withContext(registerTool: ReturnType<typeof vi.fn>, on: 'document' | 'navigator' = 'document') {
  ;((on === 'document' ? document : navigator) as unknown as { modelContext: unknown }).modelContext = { registerTool }
}

beforeEach(() => { vi.useFakeTimers() })
afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  for (const [type, fn] of listeners.splice(0)) document.removeEventListener(type, fn)
  delete (document as unknown as { modelContext?: unknown }).modelContext
  delete (navigator as unknown as { modelContext?: unknown }).modelContext
})

describe('WebMCP script', () => {
  it('does nothing — not one request, not one registration — in a browser without modelContext', async () => {
    const fetch = okFetch()
    vi.stubGlobal('fetch', fetch)
    run()
    await vi.advanceTimersByTimeAsync(20 * 60_000)
    expect(fetch).not.toHaveBeenCalled()
  })

  it('registers the read-only tools once each, as the server describes them, then the two visitor tools — never a server write tool — with no request first', async () => {
    const fetch = okFetch()
    vi.stubGlobal('fetch', fetch)
    const registerTool = vi.fn()
    withContext(registerTool)
    const { again } = run()
    again() // the script run again in the same document: still once
    await vi.advanceTimersByTimeAsync(5 * 60_000) // the late checks fire too
    expect(names(registerTool)).toEqual(ALL)
    expect(WRITES).toEqual(['update_saved_listings', 'start_seller_chat', 'fill_post_form'])
    expect(fetch).not.toHaveBeenCalled() // literal definitions: nothing fetched to register
    const tool = registerTool.mock.calls[0][0]
    // The WebMCP short form (Chrome's 500-character guidance), not the fixture's own text, for a tool that has one.
    expect(tool.description).toBe(webmcpDescription(TOOLS[0]))
    expect(tool.inputSchema).toEqual(TOOLS[0].inputSchema)
    expect(tool.annotations.readOnlyHint).toBe(true)
  })

  it('every tool says its answer may carry others\' text (untrustedContentHint) — only a site-text-only tool is exempt', () => {
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    for (const c of registerTool.mock.calls.filter((c) => READS.includes(c[0].name))) expect(c[0].annotations, c[0].name).toMatchObject({ readOnlyHint: true, untrustedContentHint: true })
    // The visitor tools say they write, and fall under the same fail-closed rule (ora 2026-11-19 read the chat tool's
    // answer as other people's words).
    for (const c of registerTool.mock.calls.filter((c) => WRITES.includes(c[0].name))) {
      expect(c[0].annotations, c[0].name).toMatchObject({ readOnlyHint: false, untrustedContentHint: true })
    }
    expect(tool(registerTool, 'start_seller_chat').annotations.consequentialHint).toBe(true)
    // Fails closed: a tool nobody listed is marked; the exempt one is not.
    // Scoped to the tool's own line: the two visitor tools' lines always carry the hint (commit gate, opus).
    expect(buildWebmcpScript([{ name: 'list_seller_reviews', description: 'x', inputSchema: {}, annotations: { readOnlyHint: true } }]))
      .toMatch(/register\(\{"name":"list_seller_reviews"[^\n]*"untrustedContentHint":true/)
    const exempt = buildWebmcpScript([{ name: 'list_categories', description: 'x', inputSchema: {}, annotations: { readOnlyHint: true } }])
    expect(exempt).toMatch(/register\(\{"name":"list_categories"[^\n]*"annotations":\{"readOnlyHint":true\}/)
    expect(exempt).not.toMatch(/register\(\{"name":"list_categories"[^\n]*untrustedContentHint/)
  })

  it('every call is a cookie-less tools/call on /api/mcp/search, answered with the server\'s result cut to what WEBMCP_OUTPUTS says', async () => {
    const fetch = okFetch()
    vi.stubGlobal('fetch', fetch)
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    const result = await registerTool.mock.calls[0][0].execute({ q: 'iphone' })
    expect(result).toEqual({ total: 1, listings: [{ id: 'abc', title: 'called search_listings', price: 5, price_unit: 'VND', listing_type: 'wanted', place: 'gần Quận 10 (Phường 12), Quận 1' }], page_url: `${location.origin}/listings/{id}`, next_offset: null, capped: false })
    const [url, init] = real(fetch)[0]
    expect(url).toBe('/api/mcp/search')
    expect(init.credentials).toBe('omit')
    expect(JSON.parse(String(init.body))).toMatchObject({ method: 'tools/call', params: { name: 'search_listings', arguments: { q: 'iphone' } } })
  })

  it('a failed call answers as a tool error, never a thrown promise', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ jsonrpc: '2.0', id: 1, error: { code: -32000, message: 'rate limited' } }))))
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    const result = await registerTool.mock.calls[0][0].execute({ q: 'x' })
    expect(result.error).toContain('rate limited')
    vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('offline') }))
    expect((await registerTool.mock.calls[1][0].execute({ id: 'x' })).error).toContain('offline')
    // The server's own refusal keeps its sentence.
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ jsonrpc: '2.0', id: 1, result: { content: [{ type: 'text', text: '{"error":{"code":"not_found","message":"No live listing has that id."}}' }], isError: true } }))))
    expect(await registerTool.mock.calls[1][0].execute({ id: 'x' })).toEqual({ error: 'No live listing has that id.' })
  })

  it('the details are cut and carry no empty key; the categories are slugs', async () => {
    vi.stubGlobal('fetch', okFetch())
    const registerTool = vi.fn()
    withContext(registerTool)
    run([...TOOLS, { name: 'list_categories', description: 'x', inputSchema: {}, annotations: READ }])
    const d = await tool(registerTool, 'get_listing_details').execute({ id: 'abc' })
    expect(d).toMatchObject({ id: 'abc', place: 'gần Quận 10 (Phường 12), Quận 1', images: ['1', '2'], url: 'u' })
    expect(d.description).toHaveLength(601)
    expect(d).not.toHaveProperty('condition')
    for (const k of Object.keys(d)) expect((WEBMCP_OUTPUTS.get_listing_details as { properties: object }).properties, k).toHaveProperty(k)
    expect(await tool(registerTool, 'list_categories').execute({})).toEqual({ categories: { rentals: ['room'] } })
  })

  it('adds the origin trial token to the page once, and not where the API is there already or in a frame', () => {
    const tokens = () => [...document.head.querySelectorAll<HTMLMetaElement>('meta[http-equiv="origin-trial"]')].map((m) => m.content)
    document.head.innerHTML = ''
    const { again } = run()
    again()
    expect(tokens()).toEqual([WEBMCP_TRIAL_TOKEN])
    document.head.innerHTML = ''
    withContext(vi.fn())
    run()
    expect(tokens()).toEqual([])
    // Bound to eno.vn: a token of another site or trial does nothing, and nothing says so.
    const raw = Buffer.from(WEBMCP_TRIAL_TOKEN, 'base64')
    expect(JSON.parse(raw.subarray(69, 69 + raw.readUInt32BE(65)).toString())).toMatchObject({ origin: 'https://eno.vn:443', feature: 'WebMCP', isSubdomain: true })
  })

  it('a call that throws before it is sent (input that will not serialise) is a tool error; a "signal" that is not one is ignored', async () => {
    vi.stubGlobal('fetch', okFetch())
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    const circular: Record<string, unknown> = {}
    circular.self = circular
    expect((await registerTool.mock.calls[0][0].execute(circular)).error).toBeTruthy()
    expect((await registerTool.mock.calls[0][0].execute({ q: 'x' }, { signal: 'not a signal' })).total).toBe(1)
  })

  it('an SSE answer the server keeps OPEN after its reply still resolves at once; a notification before it is skipped', async () => {
    const reply = JSON.stringify({ jsonrpc: '2.0', id: 1, result: { content: [{ type: 'text', text: '{"total":7,"listings":[],"next_offset":null}' }] } }, null, 2)
    const sse = `event: message\ndata: {"jsonrpc":"2.0","method":"notifications/progress","params":{}}\n\nevent: message\n${reply.split('\n').map((l) => `data: ${l}`).join('\n')}\n\n`
    const body = new ReadableStream<Uint8Array>({ start(c) { c.enqueue(new TextEncoder().encode(sse)) /* never closed */ } })
    vi.stubGlobal('fetch', vi.fn(async () => new Response(body, { headers: { 'content-type': 'text/event-stream' } })))
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    expect((await registerTool.mock.calls[0][0].execute({})).total).toBe(7)
  })

  it('a modelContext that appears a moment after load is still found (and used once)', async () => {
    const registerTool = vi.fn()
    run()
    await vi.advanceTimersByTimeAsync(5_000)
    withContext(registerTool) // the agent extension arrives
    await vi.advanceTimersByTimeAsync(120_000)
    expect(names(registerTool)).toEqual(ALL)
  })

  it('document.modelContext leads: never a second pick from the deprecated navigator alias (ora 2026-11-17) — one without registerTool registers nothing', () => {
    const registerTool = vi.fn()
    ;(document as unknown as { modelContext: unknown }).modelContext = {}
    withContext(registerTool, 'navigator')
    run()
    expect(registerTool).not.toHaveBeenCalled()
    expect(buildWebmcpScript(TOOLS)).not.toMatch(/mc = navigator\.modelContext/)
  })

  it('one tool the browser refuses — by throwing or by a rejected promise — never stops the others, and is tried again', async () => {
    let refuse = true
    const registerTool = vi.fn((tool: { name: string }) => {
      if (!refuse) return undefined
      if (tool.name === 'search_listings') throw new Error('schema rejected')
      return Promise.reject(new Error('async refusal'))
    })
    withContext(registerTool)
    run()
    await vi.advanceTimersByTimeAsync(0)
    expect(names(registerTool)).toEqual(ALL)
    refuse = false // the agent extension has finished starting up
    await vi.advanceTimersByTimeAsync(2_000)
    expect(names(registerTool)).toEqual([...ALL, ...ALL])
    await vi.advanceTimersByTimeAsync(30 * 60_000)
    expect(registerTool).toHaveBeenCalledTimes(ALL.length * 2) // in now: never registered again
  })

  it('a registerTool that has not settled is never called a second time; when it lands it counts', async () => {
    let resolveFirst: () => void = () => {}
    const registerTool = vi.fn((tool: { name: string }) =>
      tool.name === 'search_listings' && registerTool.mock.calls.length === 1 ? new Promise<void>((r) => { resolveFirst = r }) : undefined)
    withContext(registerTool)
    run()
    await vi.advanceTimersByTimeAsync(100_000) // passes at 2 s, 10 s, 30 s, 90 s while it hangs
    expect(names(registerTool)).toEqual(ALL)
    resolveFirst()
    await vi.advanceTimersByTimeAsync(30 * 60_000)
    expect(registerTool).toHaveBeenCalledTimes(ALL.length)
  })

  it('every call ends within 10 s even when the caller passes a signal of its own', async () => {
    // jsdom's AbortSignal.timeout runs on a real timer the fake clock cannot advance: drive it by the fake clock here.
    vi.spyOn(AbortSignal, 'timeout').mockImplementation((ms: number) => {
      const c = new AbortController()
      setTimeout(() => c.abort(new DOMException('timed out', 'TimeoutError')), ms)
      return c.signal
    })
    vi.stubGlobal('fetch', vi.fn((_url: string, init: RequestInit) => new Promise((_, reject) => {
      init.signal?.addEventListener('abort', () => reject(new DOMException('timed out', 'TimeoutError')))
    })))
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    const pending = registerTool.mock.calls[0][0].execute({ q: 'x' }, { signal: new AbortController().signal })
    await vi.advanceTimersByTimeAsync(10_000)
    expect((await pending).error).toContain('timed out')
  })

  it('⛔ never in a frame: inside an iframe the script does nothing at all', async () => {
    const fetch = okFetch()
    vi.stubGlobal('fetch', fetch)
    const registerTool = vi.fn()
    withContext(registerTool)
    const top = Object.getOwnPropertyDescriptor(window, 'top')
    Object.defineProperty(window, 'top', { configurable: true, get: () => ({}) })
    try {
      run()
      await vi.advanceTimersByTimeAsync(5 * 60_000)
    } finally {
      if (top) Object.defineProperty(window, 'top', top)
    }
    expect(registerTool).not.toHaveBeenCalled()
    expect(fetch).not.toHaveBeenCalled()
  })

  describe('the two visitor tools: the visitor\'s own session, the page\'s own endpoints', () => {
    function siteFetch(answers: Record<string, { status: number; body: unknown }>) {
      return vi.fn(async (url: string, init: RequestInit) => {
        const a = answers[`${init.method} ${url}`] ?? { status: 404, body: { error: 'not_found' } }
        return new Response(JSON.stringify(a.body), { status: a.status, headers: { 'content-type': 'application/json' } })
      })
    }

    it('update_saved_listings reads whose list it is, then writes it for that account only, with the cookies', async () => {
      const fetch = siteFetch({ 'GET /api/saved-listings': { status: 200, body: { uid: 'u-1', ids: [] } }, 'POST /api/saved-listings': { status: 200, body: { ok: true } } })
      vi.stubGlobal('fetch', fetch)
      const registerTool = vi.fn()
      withContext(registerTool)
      run()
      const saved = await tool(registerTool, 'update_saved_listings').execute({ listing_id: 'abc_1' })
      expect(saved.error).toBeUndefined()
      expect(saved.message).toContain('/listings/abc_1')
      const calls = real(fetch)
      expect(calls.map(([u, i]) => `${i.method} ${u}`)).toEqual(['GET /api/saved-listings', 'POST /api/saved-listings'])
      for (const [, i] of calls) expect(i.credentials).toBe('same-origin')
      expect(JSON.parse(String(calls[1][1].body))).toEqual({ uid: 'u-1', add: ['abc_1'] })
      await tool(registerTool, 'update_saved_listings').execute({ listing_id: 'abc_1', saved: false })
      expect(JSON.parse(String(real(fetch)[3][1].body))).toEqual({ uid: 'u-1', remove: ['abc_1'] })
    })

    it('signed out: "sign in first", and nothing is written', async () => {
      const fetch = siteFetch({ 'GET /api/saved-listings': { status: 401, body: { error: 'auth_required' } }, 'POST /api/conversations': { status: 401, body: { error: 'auth_required' } } })
      vi.stubGlobal('fetch', fetch)
      const registerTool = vi.fn()
      withContext(registerTool)
      run()
      const a = await tool(registerTool, 'update_saved_listings').execute({ listing_id: 'x' })
      const b = await tool(registerTool, 'start_seller_chat').execute({ listing_id: 'x', message: 'Is it still available?' })
      for (const r of [a, b]) expect(r.error).toMatch(/^Sign in/)
      expect(real(fetch).map(([u, i]) => `${i.method} ${u}`)).toEqual(['GET /api/saved-listings', 'POST /api/conversations'])
    })

    it('start_seller_chat sends the agent flag (the route adds the 🤖 AI label and the contact rule) and links the chat', async () => {
      const fetch = siteFetch({ 'POST /api/conversations': { status: 200, body: { id: 'c-9', created: true } } })
      vi.stubGlobal('fetch', fetch)
      const registerTool = vi.fn()
      withContext(registerTool)
      run()
      const r = await tool(registerTool, 'start_seller_chat').execute({ listing_id: 'abc', message: '  Is it still available?  ' })
      expect(r.error).toBeUndefined()
      expect(r.message).toContain('/messages/c-9')
      const [, init] = real(fetch)[0]
      expect(init.credentials).toBe('same-origin')
      expect(JSON.parse(String(init.body))).toEqual({ listingId: 'abc', message: 'Is it still available?', agent: 'webmcp' })
    })

    it('a refusal from the route is a tool error that says why — never a thrown promise', async () => {
      vi.stubGlobal('fetch', siteFetch({ 'POST /api/conversations': { status: 400, body: { error: 'contact_in_text' } } }))
      const registerTool = vi.fn()
      withContext(registerTool)
      run()
      const r = await tool(registerTool, 'start_seller_chat').execute({ listing_id: 'abc', message: 'call 0901234567' })
      expect(r.error).toContain('phone numbers')
      vi.stubGlobal('fetch', vi.fn(async () => { throw new TypeError('offline') }))
      expect((await tool(registerTool, 'start_seller_chat').execute({ listing_id: 'a', message: 'hi' })).error).toBeTruthy()
      expect((await tool(registerTool, 'update_saved_listings').execute({ listing_id: 'a' })).error).toBeTruthy()
    })
  })

  describe('the signed-in visitor\'s own tools', () => {
    const MINE = SIGNED_IN_TOOLS.map((t) => t.name)
    const cookie = (v: string) => vi.spyOn(document, 'cookie', 'get').mockReturnValue(v)

    it('are offered only while signed in, and taken back when the visitor signs out', async () => {
      const registerTool = vi.fn()
      withContext(registerTool)
      cookie('NEXT_LOCALE=vi; xsb-a=1')
      run()
      expect(names(registerTool)).toEqual(ALL)
      cookie('a=1; sb-ref-auth-token.0=x')
      await vi.advanceTimersByTimeAsync(2_000)
      expect(names(registerTool)).toEqual([...ALL, ...MINE])
      const signal = registerTool.mock.calls.at(-1)![1].signal as AbortSignal
      expect(signal.aborted).toBe(false)
      cookie('a=1')
      document.dispatchEvent(new Event('visibilitychange'))
      expect(signal.aborted).toBe(true)
      cookie('sb-ref-auth-token=x')
      document.dispatchEvent(new Event('visibilitychange'))
      expect(names(registerTool)).toEqual([...ALL, ...MINE, ...MINE])
      expect(registerTool.mock.calls.at(-1)![1].signal.aborted).toBe(false)
    })

    it('fit Chrome\'s guidance, and each says whether it changes something', () => {
      const registerTool = vi.fn()
      withContext(registerTool)
      cookie('sb-ref-auth-token=x')
      run()
      for (const name of [...MINE, 'fill_post_form']) {
        const t = tool(registerTool, name)
        expect(name.length, name).toBeLessThanOrEqual(30)
        expect(t.title, name).toBeTruthy()
        expect(t.description.length, name).toBeLessThanOrEqual(WEBMCP_DESCRIPTION_MAX)
        for (const p of Object.values(t.inputSchema.properties) as { description: string }[]) expect(p.description.length, name).toBeLessThanOrEqual(150)
        expect(t.annotations.untrustedContentHint, name).toBe(true)
        if (MINE.includes(name)) expect(t.annotations.consequentialHint === true, name).toBe(!t.annotations.readOnlyHint)
        expect(!!t.outputSchema, name).toBe(t.annotations.readOnlyHint)
        expect(WEBMCP_TOOL_NAMES.has(name), name).toBe(true)
      }
      // ⛔ Never offered here (the owner was told): binding offers, deleting, ads, webhooks, bulk writes.
      expect(names(registerTool).join(' ')).not.toMatch(/make_offer|accept|delete|promote|webhook|bulk|sync/)
    })

    it('call /api/webmcp with the visitor\'s session and pass its answer on; a refusal is { error }', async () => {
      const answers = [{ status: 200, body: { chats: [], more: false } }, { status: 401, body: { error: 'auth_required' } }, { status: 429, body: { error: 'rate_limited' } }, { status: 502, body: {} }]
      const fetch = vi.fn(async (url: string, _init: RequestInit) => {
        if (url === '/api/webmcp/used') return new Response(null, { status: 204 })
        const a = answers.shift()!
        return new Response(JSON.stringify(a.body), { status: a.status })
      })
      vi.stubGlobal('fetch', fetch)
      const registerTool = vi.fn()
      withContext(registerTool)
      cookie('sb-ref-auth-token=x')
      run()
      const chats = tool(registerTool, 'list_my_chats')
      expect(await chats.execute({ unread_only: true })).toEqual({ chats: [], more: false })
      const [url, init] = real(fetch)[0]
      expect(url).toBe('/api/webmcp')
      expect(init.credentials).toBe('same-origin')
      expect(JSON.parse(String(init.body))).toEqual({ tool: 'list_my_chats', input: { unread_only: true } })
      expect((await chats.execute({})).error).toMatch(/^Sign in/)
      expect((await chats.execute({})).error).toContain('Too many')
      // It may have been done before the failure: never "not done", or a message goes out twice.
      expect((await chats.execute({})).error).toContain('not certain')
    })
  })

  it('each use sends the tool\'s name to the daily count, without cookies and without the input; a failed count changes nothing', async () => {
    const answer = okFetch()
    const fetch = vi.fn((url: string, init: RequestInit) => (url === '/api/webmcp/used' ? Promise.reject(new Error('down')) : answer(url, init)))
    vi.stubGlobal('fetch', fetch)
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    expect((await registerTool.mock.calls[0][0].execute({ q: 'secret' })).total).toBe(1)
    const counts = fetch.mock.calls.filter(([u]) => u === '/api/webmcp/used')
    expect(counts).toHaveLength(1)
    expect(counts[0][1]).toMatchObject({ method: 'POST', credentials: 'omit', body: '{"tool":"search_listings"}' })
  })

  it('fill_post_form leaves what the post form itself accepts, publishes nothing, and refuses what the form would drop', async () => {
    const kept = new Map<string, string>()
    vi.stubGlobal('localStorage', { setItem: (k: string, v: string) => { kept.set(k, v) } })
    vi.stubGlobal('fetch', okFetch())
    const registerTool = vi.fn()
    withContext(registerTool)
    run()
    const fill = tool(registerTool, 'fill_post_form')
    const good = { title: 'iPhone 13 128GB', price: 7_500_000, condition: 'used', category: 'electronics', subcategory: 'phones-tablets', description: 'Scratch on the back. '.repeat(60) }
    for (const bad of [{ title: 'x' }, { price: 7.5 }, { price: '7500000' }, { condition: 'broken' }, { category: 'jobs' }, { category: 'constructor' }, { subcategory: 'sofas' }, { category: 'rentals' }]) {
      expect((await fill.execute({ ...good, ...bad })).error, JSON.stringify(bad)).toBeTruthy()
    }
    expect(kept.size).toBe(0)
    const r = await fill.execute(good)
    // From a Vietnamese page too: /vi/post does not exist.
    expect(r.message).toContain(`${location.origin}/post.`)
    history.replaceState(null, '', '/vi')
    document.documentElement.lang = 'vi'
    expect((await fill.execute(good)).message).toContain(`${location.origin}/post.`)
    history.replaceState(null, '', '/')
    document.documentElement.lang = ''
    expect(FOR_SALE_CATEGORIES).toContain('electronics')
    expect(FOR_SALE_CATEGORIES.filter((c) => ['pets', 'property', 'food-drink', 'rentals', 'jobs', 'services', 'teachers'].includes(c))).toEqual([])
    const h = parseHandoff(kept.get(HANDOFF_KEY), Date.now())!
    expect(h.source).toBe('browser-assistant')
    expect(handoffFields(h)).toEqual({ categorySlug: 'electronics', subcategorySlug: 'phones-tablets', title: 'iPhone 13 128GB', price: '7500000', condition: 'used', defects: good.description.trim() })
  })

  it('⛔ keeps the shape ora.ai\'s reader credits: a local from document/navigator modelContext, then mc.registerTool on literal objects', () => {
    // ora, 2026-11-16, on the version that registered what tools/list returned: "found no registerTool() call that runs on
    // a modelContext read from document or navigator". Its own pages use exactly this shape.
    const source = buildWebmcpScript(TOOLS)
    expect(source).toContain('var mc = document.modelContext || navigator.modelContext;')
    expect(source).toContain('mc.registerTool(tool)')
    expect(source).toContain(`register({"name":"search_listings","description":${JSON.stringify(webmcpDescription(TOOLS[0]))},`)
    expect(source).not.toContain('post_listing')
    expect(() => new Function(source)).not.toThrow() // valid JavaScript
  })
})

// A cold import of the search tools reaches the PDP and feed modules: 30 s, like search.test.ts's 20 s per test.
describe('/webmcp.js — the route and the page that loads it', { timeout: 30_000 }, () => {
  it('serves the script built from the search server\'s OWN tool list, as JavaScript', async () => {
    const { GET } = await import('@/app/webmcp.js/route')
    const { searchToolDescriptors } = await import('@/app/api/mcp/search/tools')
    const res = GET()
    expect(res.headers.get('content-type')).toBe(WEBMCP_HEADERS['content-type'])
    expect(res.headers.get('cache-control')).toBe('public, max-age=300, s-maxage=3600')
    const body = await res.text()
    expect(body).toBe(buildWebmcpScript(searchToolDescriptors()))
    for (const t of searchToolDescriptors()) {
      if (t.annotations.readOnlyHint === true) expect(body).toContain(`register({"name":${JSON.stringify(t.name)},`)
    }
  })

  it('⛔ the script registers EXACTLY what /api/mcp/search answers tools/list with (name, description, input schema)', async () => {
    const { POST } = await import('@/app/api/mcp/search/route')
    const res = await POST(new Request('https://eno.vn/api/mcp/search', {
      method: 'POST',
      headers: { 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} }),
    }))
    const listed = ((await res.json()) as { result: { tools: WebMcpDescriptor[] } }).result.tools
    const { GET } = await import('@/app/webmcp.js/route')
    const registerTool = vi.fn()
    withContext(registerTool)
    delete (window as unknown as { __enoWebMcp?: boolean }).__enoWebMcp
    new Function(await GET().text())()
    const registered = registerTool.mock.calls
      .filter((c) => !WRITES.includes(c[0].name)) // the two visitor tools are this script's own (WRITE_TOOLS), not the server's
      .map((c) => ({ name: c[0].name, description: c[0].description, inputSchema: c[0].inputSchema, annotations: c[0].annotations }))
    const readOnly = listed.filter((t) => t.annotations?.readOnlyHint === true)
    expect(readOnly.length).toBeGreaterThan(0)
    // The server's own annotations, plus WebMCP's untrustedContentHint on the tools that answer with sellers' text.
    // The description is the WebMCP one (WEBMCP_DESCRIPTIONS) where there is one, else the server's own.
    expect(registered).toEqual(readOnly.map((t) => ({
      name: t.name, description: webmcpDescription(t), inputSchema: t.inputSchema,
      annotations: SITE_TEXT_ONLY_TOOLS.has(t.name) ? t.annotations : { ...t.annotations, untrustedContentHint: true },
    })))
    // ⛔ Chrome's WebMCP guidance (ora.ai 2026-11-24): every description a browser agent is given fits 500 characters, the
    // visitor tools' too, and a short form exists only for a tool the server really lists.
    for (const c of registerTool.mock.calls) expect(c[0].description.length, c[0].name).toBeLessThanOrEqual(WEBMCP_DESCRIPTION_MAX)
    for (const name of Object.keys(WEBMCP_DESCRIPTIONS)) {
      expect(readOnly.find((t) => t.name === name), name).toBeDefined()
    }
    // Every read tool says what it answers, and the script cuts the server's answer to it: one without the other would lie.
    expect(Object.keys(WEBMCP_OUTPUTS).sort()).toEqual(readOnly.map((t) => t.name).sort())
    for (const c of registerTool.mock.calls) expect(c[0].title, c[0].name).toBeTruthy()
    for (const [name, out] of Object.entries(WEBMCP_OUTPUTS)) expect(registerTool.mock.calls.find((c) => c[0].name === name)![0].outputSchema).toEqual(out)
    // The search short form names its filters: each must still be a parameter the server takes.
    const searchProps = Object.keys((readOnly.find((t) => t.name === 'search_listings')!.inputSchema as { properties: object }).properties)
    for (const p of ['q', 'category', 'subcategory', 'province', 'type', 'condition', 'offset']) expect(searchProps).toContain(p)
    // The real server today: the two listing tools carry sellers' text; list_categories is the site's own taxonomy.
    expect(registered.filter((t) => t.annotations.untrustedContentHint).map((t) => t.name).sort()).toEqual(['get_listing_details', 'search_listings'])
  })

  it('⛔ the layout loads it by a plain <script src> — what agent-readiness checkers read', () => {
    const layout = readFileSync('src/app/[lang]/layout.tsx', 'utf8')
    expect(layout).toContain('<script src="/webmcp.js" async />')
  })
})
