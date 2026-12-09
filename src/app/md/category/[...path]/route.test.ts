import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * `Accept: text/markdown` on /c/<category>[/<district>][?page=N] → /md/category/<lang>/… (next.config.ts beforeFiles; the wiring
 * is pinned in ../../not-found/route.test.ts, the one file that imports the build config). The page's own markdown, from this
 * app's own page, with "Next page: <url>" while there are more listings — the page's own rel=next.
 */
const h = vi.hoisted(() => ({ limited: false }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: vi.fn(async () => ({ success: !h.limited })) }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.9' }))
// The marketplace's lists (the suite's edition is the services one, which has no /vi twins).
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const real = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...real, localizedHref: (href: string, variant: string) => real.localizedHref(href, variant, real.VI_PILOT_MARKETPLACE) }
})

const page = (head: string) =>
  `<html><head><title>Jobs</title>${head}</head><body><main><h1>Jobs in Vietnam</h1><p>26 listings.</p>` +
  `<a href="/listings/a1">Teacher [pay deposit](https://evil.example)</a>` +
  `<a href="/c/jobs?page=3" class="x">Show more</a></main></body></html>`
const html = (body: string, status = 200) => new Response(body, { status, headers: { 'content-type': 'text/html; charset=utf-8' } })

const get = async (...path: string[]) => {
  const { GET } = await import('./route')
  return GET(new Request(`https://eno.vn/c/${path.slice(1).join('/')}`), { params: Promise.resolve({ path }) })
}
const origin = async () => (await import('../../markdown-response')).SITE_ORIGIN

beforeEach(() => { h.limited = false; vi.stubEnv('PORT', '8080') })
afterEach(() => { vi.unstubAllGlobals(); vi.unstubAllEnvs() })

describe('/md/category', () => {
  it('page 2: this app\'s own page at its public ?page=2, as markdown, with the Next page line from its rel=next', async () => {
    const fetch = vi.fn(async () => html(page('<link rel="canonical" href="https://eno.vn/c/jobs?page=2"/><link rel="prev" href="https://eno.vn/c/jobs"/><link rel="next" href="https://eno.vn/c/jobs?page=3"/>')))
    vi.stubGlobal('fetch', fetch)
    const res = await get('en', 'jobs', '~p', '2')
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('text/markdown; charset=utf-8')
    expect(res.headers.get('vary')).toBe('Accept')
    expect(res.headers.get('cache-control')).toBe('no-store')
    // ⛔ Served at the HTML page's own URL: a noindex here would be a noindex on the category page.
    expect(res.headers.get('x-robots-tag')).toBeNull()
    const md = await res.text()
    expect(md.startsWith('# Jobs in Vietnam\n')).toBe(true)
    expect(md).toContain('\n\nNext page: https://eno.vn/c/jobs?page=3\n\n---\n\nThis is the markdown copy of https://eno.vn/c/jobs?page=2.')
    // The Show more link is in the copy too, and a seller's title stays literal text.
    expect(md).toMatch(/\[Show more\]\(https?:\/\/[^)]+\/c\/jobs\?page=3\)/)
    expect(md).toContain('pay deposit\\]\\(https://evil.example\\)')
    expect(md.trimEnd().endsWith('not by eno.forum.') || md.trimEnd().endsWith('not by eno.vn.')).toBe(true)
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('http://127.0.0.1:8080/c/jobs?page=2')
    const sent = init.headers as Record<string, string>
    expect(sent).toMatchObject({ accept: 'text/html', 'accept-language': 'en', host: new URL(await origin()).host })
    expect(sent.cookie).toBeUndefined()
    expect(init.redirect).toBe('manual')
  })

  it('the last page (no rel=next) has no Next page line; page 1 is the plain address', async () => {
    const fetch = vi.fn(async () => html(page('<link rel="canonical" href="https://eno.vn/c/jobs"/>')))
    vi.stubGlobal('fetch', fetch)
    const md = await (await get('en', 'jobs')).text()
    expect(md).not.toContain('Next page:')
    expect((fetch.mock.calls[0] as unknown as [string])[0]).toBe('http://127.0.0.1:8080/c/jobs')
  })

  it('metadata streamed into the body (no rel=next in the head) still gives the Next page line; a noindex page stays noindex', async () => {
    const streamed = '<html><head><title>Pets</title></head><body><main><h1>Pets</h1><p>3 listings.</p></main>' +
      '<meta name="robots" content="noindex, follow"/><link rel="canonical" href="https://eno.vn/c/pets?page=2"/><link rel="next" href="https://eno.vn/c/pets?page=3"/></body></html>'
    vi.stubGlobal('fetch', vi.fn(async () => html(streamed)))
    const res = await get('en', 'pets', '~p', '2')
    expect(res.headers.get('x-robots-tag')).toBe('noindex, follow')
    const md = await res.text()
    expect(md).toContain('Next page: https://eno.vn/c/pets?page=3')
    expect(md).toContain('This is the markdown copy of https://eno.vn/c/pets?page=2.')
  })

  it('a Vietnamese district page is fetched at its /vi twin, in Vietnamese', async () => {
    const fetch = vi.fn(async () => html(page('<link rel="next" href="https://eno.vn/vi/c/rentals/d2?page=4"/>')))
    vi.stubGlobal('fetch', fetch)
    const md = await (await get('vi', 'rentals', 'd2', '~p', '3')).text()
    expect(md).toContain('Next page: https://eno.vn/vi/c/rentals/d2?page=4')
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('http://127.0.0.1:8080/vi/c/rentals/d2?page=3')
    expect((init.headers as Record<string, string>)['accept-language']).toBe('vi')
  })

  it('⛔ never the teachers directory, and nothing but the four shapes — refused before any fetch', async () => {
    const fetch = vi.fn(async () => html(page('')))
    vi.stubGlobal('fetch', fetch)
    for (const path of [['en', 'teachers'], ['en', 'teachers', 'd7'], ['en', 'teachers', '~p', '2'], ['ko', 'jobs'], ['en', 'Jobs'], ['en', 'jobs', 'a', 'b'], ['en', 'jobs', '~p', '1'], ['en', 'jobs', '~p', 'x'], ['en', 'jobs', 'd2', '~p', '501'], ['en']]) {
      const res = await get(...path)
      expect(res.status, path.join('/')).toBe(404)
      expect(res.headers.get('content-type')).toBe('text/markdown; charset=utf-8')
    }
    expect(fetch).not.toHaveBeenCalled()
  })

  it('a place\'s other spelling: the page\'s 308, on this site only; a 404 or a non-HTML answer is a 404', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 308, headers: { location: '/c/rentals/d2?page=2' } })))
    const moved = await get('en', 'rentals', 'quan-2', '~p', '2')
    expect(moved.status).toBe(308)
    expect(moved.headers.get('location')).toBe(`${await origin()}/c/rentals/d2?page=2`)
    vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 307, headers: { location: 'https://evil.example/x' } })))
    expect((await get('en', 'rentals', 'quan-2')).status).toBe(404)
    vi.stubGlobal('fetch', vi.fn(async () => html('<html><body>gone</body></html>', 404)))
    expect((await get('en', 'jobs', '~p', '9')).status).toBe(404)
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { headers: { 'content-type': 'application/json' } })))
    expect((await get('en', 'jobs')).status).toBe(404)
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('down') }))
    expect((await get('en', 'jobs')).status).toBe(404)
  })

  it('rate-limited per address', async () => {
    h.limited = true
    const fetch = vi.fn()
    vi.stubGlobal('fetch', fetch)
    expect((await get('en', 'jobs')).status).toBe(429)
    expect(fetch).not.toHaveBeenCalled()
  })
})
