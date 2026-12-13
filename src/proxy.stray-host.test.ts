import { afterEach, describe, expect, it, vi } from 'vitest'

/**
 * A page asked of a subdomain that is no site of its own (`cdn`, `app`, `help` …) 301s to the same path on eno.vn (2026-12-14):
 * the wildcard DNS served the whole marketplace there with 200, and Google ranked `cdn.eno.vn/price/…` beside eno.vn's page.
 * Files, `/api/*` and writes answer in place, and every host that IS something keeps its own answer.
 */
vi.mock('@/lib/edition', async (importOriginal) => ({ ...(await importOriginal<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true }))
afterEach(() => vi.unstubAllEnvs())

const run = async (host: string, path: string, init: { method?: string; origin?: string } = {}) => {
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  const { NextRequest } = await import('next/server')
  const { proxy } = await import('./proxy')
  const headers: Record<string, string> = { host }
  if (init.origin) headers.origin = init.origin
  const res = proxy(new NextRequest(`https://${host}${path}`, { method: init.method ?? 'GET', headers }))
  return { status: res.status, location: res.headers.get('location'), cache: res.headers.get('cache-control') }
}

describe('a page on a host that is no site', () => {
  it('301s to eno.vn, path and query kept, for a day in the visitor\'s own browser', async () => {
    expect(await run('cdn.eno.vn', '/price/samsung-galaxy-s25-ultra')).toEqual({ status: 301, location: 'https://eno.vn/price/samsung-galaxy-s25-ultra', cache: 'private, max-age=86400' })
    expect((await run('cdn.eno.vn', '/?category=rentals&homes=1')).location).toBe('https://eno.vn/?category=rentals&homes=1')
    expect((await run('CDN.eno.vn:443', '/vi/c/rentals', { method: 'HEAD' })).location).toBe('https://eno.vn/vi/c/rentals')
    for (const label of ['app', 'static', 'assets', 'dev', 'staging', 'help', 'support', 'm', 'a.b']) expect((await run(`${label}.eno.vn`, '/guides')).location, label).toBe('https://eno.vn/guides')
  })

  it('⛔ never leaves the domain: a protocol-relative path stays a path', async () => {
    expect(new URL((await run('cdn.eno.vn', '//evil.example/x')).location!).host).toBe('eno.vn')
  })

  it('`/api/*` and writes answer in place', async () => {
    expect((await run('cdn.eno.vn', '/api/listings?limit=1')).location).toBeNull()
    expect((await run('cdn.eno.vn', '/c/rentals', { method: 'POST' })).status).not.toBe(301)
  })

  it('every host that is something is left alone: the apex, www, a shop, a local preview, another domain', async () => {
    for (const host of ['eno.vn', 'www.eno.vn', 'localhost:3000', '127.0.0.1:3001', 'cdn.eno.vn.evil.example', 'notreallyeno.vn']) expect((await run(host, '/c/rentals')).location, host).toBeNull()
    expect((await run('saigoncribs.eno.vn', '/')).location).toBeNull()
    expect((await run('docs.eno.vn', '/')).location).toBe('https://eno.vn/developers')
    // The named hosts answer a page path as they did: their own branch returns before this rule (the cache header is the rule's).
    for (const [label, to] of [['teacher', '/c/rentals'], ['ucp', '/c/rentals'], ['api', '/c/rentals'], ['docs', '/c/rentals'], ['schools', '/schools/c/rentals'], ['classroom', '/classroom/c/rentals']]) {
      const r = await run(`${label}.eno.vn`, '/c/rentals')
      expect([r.location, r.cache], label).toEqual([`https://eno.vn${to}`, null])
    }
    expect((await run('api.eno.vn', '/.well-known/mcp.json')).location).toBeNull()
    expect((await run('cdn.eno.vn', '/llms.txt')).location).toBeNull()
  })
})
