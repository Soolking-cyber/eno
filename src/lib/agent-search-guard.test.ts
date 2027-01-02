import { afterEach, describe, expect, it, vi } from 'vitest'
import { decide, run, usage, FREE_LINE, INGEST_SWITCH, MAX_PAGES, QUERY_SWITCH, SCOPE } from '../../infra/cloudflare/eno-agent-search-guard.js'

const DEC = new Date('2026-12-10T05:00:00Z')

describe('agent search guard (free AI Search allowance → eno.vn free search, automatically)', () => {
  afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

  it('changes nothing before billing starts on 1 Dec 2026', () => {
    expect(decide({ semantic: 99999, fulltext: 99999, tokens: 9e9 }, new Date('2026-11-30T23:59:00Z'))).toMatchObject({ redirect: false, paused: false })
  })

  it('switches queries to the free search at the line, and back below it', () => {
    expect(decide({ semantic: QUERY_SWITCH, fulltext: 0, tokens: 0 }, DEC).redirect).toBe(true)
    expect(decide({ semantic: 0, fulltext: QUERY_SWITCH, tokens: 0 }, DEC).redirect).toBe(true)
    expect(decide({ semantic: QUERY_SWITCH - 1, fulltext: QUERY_SWITCH - 1, tokens: 0 }, DEC).redirect).toBe(false)
  })

  it('pauses ingestion after one crawl and still answers from it; past the free line agents go to the free search', () => {
    expect(decide({ semantic: 0, fulltext: 0, tokens: INGEST_SWITCH - 1 }, DEC)).toMatchObject({ paused: false, redirect: false })
    expect(decide({ semantic: 0, fulltext: 0, tokens: INGEST_SWITCH }, DEC)).toMatchObject({ paused: true, redirect: false })
    expect(decide({ semantic: 0, fulltext: 0, tokens: FREE_LINE }, DEC)).toMatchObject({ paused: true, redirect: true })
  })

  it('does nothing without its token', async () => {
    const f = vi.fn()
    vi.stubGlobal('fetch', f)
    const log = vi.spyOn(console, 'log').mockImplementation(() => {})
    await run({}, DEC)
    expect(f).not.toHaveBeenCalled()
    expect(log.mock.calls[0][0]).toContain('inert')
  })

  it('fails closed from 1 Dec when usage cannot be read: redirect on, ingestion paused, each set on its own', async () => {
    const calls: { method: string; url: string; body?: unknown }[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      calls.push({ method: String(init.method), url, body: init.body ? JSON.parse(String(init.body)) : undefined })
      if (url.endsWith('/graphql')) return new Response('{"errors":[{"message":"range too wide"}]}', { status: 400 })
      if (url.includes('/entrypoint')) return new Response('{"success":false}', { status: 500 }) // the redirect call fails…
      if (init.method === 'GET' && url.includes('/ai-search/instances/')) return new Response(JSON.stringify({ success: true, result: { paused: false } }))
      if (init.method === 'PUT') return new Response(JSON.stringify({ success: true, result: { paused: true } }))
      return new Response('{}', { status: 404 })
    }))
    const log = vi.spyOn(console, 'log').mockImplementation(() => {})
    await run({ CF_GUARD_TOKEN: 't' }, DEC)
    expect(calls.find((c) => c.method === 'PUT')!.body).toEqual({ paused: true }) // …and the pause still happens
    const line = JSON.parse(log.mock.calls.at(-1)![0] as string)
    expect(line.want).toMatchObject({ redirect: true, paused: true })
    expect(line.redirect).toMatch(/^error:/)
  })

  it('adds the redirect once queries cross the line, and pauses ingestion with a PUT of `paused` only', async () => {
    const calls: { method: string; url: string; body?: unknown }[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      const body = init.body ? JSON.parse(String(init.body)) : undefined
      calls.push({ method: String(init.method), url, body })
      const ok = (result: unknown, extra: Record<string, unknown> = {}) => new Response(JSON.stringify({ success: true, result, ...extra }))
      if (url.endsWith('/graphql')) return new Response(JSON.stringify({ data: { viewer: { accounts: [{ sem: [{ count: 980 }], ft: [], ing: [{ sum: { tokens: 5_000_000 } }] }] } } }))
      if (url.includes('/entrypoint')) return ok({ id: 'rs1', rules: [{ id: 'www', description: 'www → apex', enabled: true }] })
      if (url.endsWith('/rulesets/rs1/rules')) return ok({})
      if (init.method === 'GET' && url.includes('/ai-search/instances/')) return ok({ paused: false })
      if (init.method === 'PUT') return ok({ paused: true })
      return new Response('{}', { status: 404 })
    }))
    vi.spyOn(console, 'log').mockImplementation(() => {})
    await run({ CF_GUARD_TOKEN: 't' }, DEC)
    const add = calls.find((c) => c.method === 'POST' && c.url.endsWith('/rulesets/rs1/rules'))!
    expect(add.body).toMatchObject({ enabled: true, action: 'redirect', expression: '(http.host eq "eno.vn" and http.request.uri.path eq "/.well-known/search")' })
    expect((add.body as { action_parameters: { from_value: { status_code: number; target_url: { value: string }; preserve_query_string: boolean } } }).action_parameters.from_value).toEqual({ status_code: 307, target_url: { value: 'https://eno.vn/api/agent-search' }, preserve_query_string: true })
    expect(calls.find((c) => c.method === 'PUT')!.body).toEqual({ paused: true })
  })

  const SMALL = { queued: 0, running: 0, completed: 290, error: 0, outdated: 0 }
  const scoped = { include_items: [...SCOPE].reverse() }
  const instance = (over: Record<string, unknown>, stats: Record<string, number> = SMALL, tokens = 0, job: Record<string, unknown> = { ended_at: 'x' }) => {
    const calls: { method: string; url: string; body?: unknown }[] = []
    vi.stubGlobal('fetch', vi.fn(async (url: string, init: RequestInit) => {
      calls.push({ method: String(init.method), url, body: init.body ? JSON.parse(String(init.body)) : undefined })
      const ok = (result: unknown) => new Response(JSON.stringify({ success: true, result }))
      // usage() sums two windows: the tokens are in the first
      if (url.endsWith('/graphql')) return new Response(JSON.stringify({ data: { viewer: { accounts: [{ sem: [], ft: [], ing: [{ sum: { tokens: tokens / 2 } }] }] } } }))
      if (url.includes('/entrypoint')) return ok({ id: 'rs1', rules: [] })
      if (url.endsWith('/stats')) return ok(stats)
      if (url.endsWith('/jobs')) return job.fails ? new Response('{}', { status: 500 }) : ok([job])
      if (init.method === 'GET') return ok(over)
      return ok({})
    }))
    vi.spyOn(console, 'log').mockImplementation(() => {})
    return calls
  }
  const outcome = async (calls: { method: string; url: string; body?: unknown }[]) => {
    await run({ CF_GUARD_TOKEN: 't' }, DEC)
    return { put: calls.filter((c) => c.method === 'PUT').map((c) => (c.body as { paused: boolean }).paused), redirect: calls.some((c) => c.method === 'POST' && c.url.endsWith('/rules')) }
  }

  it('⛔ reads the last 31 days, not the calendar month: Cloudflare bills from the 15th', async () => {
    const calls = instance({})
    await usage({ CF_GUARD_TOKEN: 't' }, new Date('2027-01-01T00:15:00Z'))
    const v = calls.map((c) => (c.body as { variables: { s: string; e: string } }).variables)
    expect(v.map((x) => [x.s, x.e])).toEqual([['2026-12-01T00:15:00.000Z', '2026-12-16T00:15:00.000Z'], ['2026-12-16T00:15:00.000Z', '2027-01-01T00:15:00.000Z']])
  })

  it('stays under the free 5M with one whole crawl more, and reads no listing and no language folder', () => {
    expect(INGEST_SWITCH + (MAX_PAGES + 93) * 8_000).toBeLessThan(5_000_000)
    expect(SCOPE).toEqual(['https://eno.vn/guides/*', 'https://eno.vn/help/**'])
  })

  it('runs, and is used, only when it reads SCOPE and its whole index fits', async () => {
    expect(await outcome(instance({ paused: true, source_params: scoped }))).toEqual({ put: [false], redirect: false })
    expect(await outcome(instance({ paused: true, source_params: scoped }, { ...SMALL, queued: 8695, completed: 2765 }))).toEqual({ put: [], redirect: true })
    expect(await outcome(instance({ paused: true, source_params: scoped }, {}))).toEqual({ put: [], redirect: true }) // counts missing
    for (const source_params of [undefined, { include_items: [...SCOPE, 'https://eno.vn/**'] }]) {
      expect(await outcome(instance({ paused: false, source_params }))).toEqual({ put: [true], redirect: true })
      expect(await outcome(instance({ paused: true, source_params }, SMALL, 2_000_000))).toEqual({ put: [], redirect: true })
    }
  })

  it('lets a crawl that fits finish, then pauses and still answers from it; past the free line it stops at once', async () => {
    const on = { paused: false, source_params: scoped }
    expect(await outcome(instance(on, { ...SMALL, queued: 100 }, 2_000_000, { ended_at: null }))).toEqual({ put: [], redirect: true })
    expect(await outcome(instance(on, SMALL, 2_000_000))).toEqual({ put: [true], redirect: false })
    expect((await outcome(instance(on, SMALL, 2_000_000, { fails: true }))).put).toEqual([true]) // jobs unreadable
    expect(await outcome(instance(on, SMALL, FREE_LINE, { ended_at: null }))).toEqual({ put: [true], redirect: true })
  })
})
