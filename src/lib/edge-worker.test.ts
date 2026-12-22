import { afterAll, afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { RequestCookies } from 'next/dist/compiled/@edge-runtime/cookies'
import { langVariantFor, LANG_COOKIE } from '@/lib/lang-variant'
import { LANGS } from '@/lib/i18n/langs'
import { computeCacheBustingSearchParam, computeLegacyCacheBustingSearchParam } from 'next/dist/shared/lib/router/utils/cache-busting-search-param'

/**
 * infra/cloudflare/eno-html-edge-cache.js — the edge Worker that caches HTML per language.
 *
 * ⛔ THE DRIFT TEST IS THE POINT. The Worker keys its cache on the language the ORIGIN will render,
 * and it has to compute that itself (it deploys as one file). Its first version keyed on the raw
 * inputs and drifted from Next's cookie parsing — audit #127: `lang=EN`, `lang=%76%69` and a
 * duplicated `lang=` were each keyed one language and rendered the other. So the matrix below runs
 * the REAL Worker against Next's REAL cookie parser and the app's REAL langVariantFor: a Worker copy
 * that drifts fails here, not in the cache.
 *
 * Also pinned: markdown requests reach the origin (audit #88); a force-dynamic page is never stored
 * and is evicted on refresh (#402); a response in the wrong language is never stored; an RSC payload is cached only
 * under an `_rsc` the Worker checked against Next's OWN hash function, only for a navigation or a route-tree prefetch,
 * and is never served stale (speed plan item 10c).
 */

import worker from '../../infra/cloudflare/eno-html-edge-cache.js'

type Origin = { status?: number; html?: string | ReadableStream<Uint8Array>; headers?: Record<string, string> }
const h = {
  store: new Map<string, Response>(),
  matched: [] as string[],
  origin: [] as Request[],
  respond: (_req: Request): Origin | Promise<Origin> => ({}),
  waits: [] as Promise<unknown>[],
}

function originResponse(o: Origin, variant: string): Response {
  return new Response(o.html ?? `<html lang="${variant}">x</html>`, {
    status: o.status ?? 200,
    headers: { 'content-type': 'text/html; charset=utf-8', 'content-language': variant, 'cache-control': 's-maxage=21600', ...o.headers },
  })
}

beforeEach(() => {
  h.store = new Map(); h.matched = []; h.origin = []; h.waits = []
  h.respond = () => ({})
  vi.stubGlobal('caches', {
    default: {
      match: async (req: Request) => { h.matched.push(req.url); const r = h.store.get(req.url); return r ? r.clone() : undefined },
      put: async (req: Request, res: Response) => { h.store.set(req.url, res.clone()) },
      delete: async (req: Request) => h.store.delete(req.url),
    },
  })
  vi.stubGlobal('fetch', async (req: Request) => {
    h.origin.push(req)
    // The origin renders whatever the app's own rule says for these headers.
    const variant = langVariantFor(new RequestCookies(req.headers).get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
    return originResponse(await h.respond(req), variant)
  })
})
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks() })

const ctx = { waitUntil: (p: Promise<unknown>) => { h.waits.push(p) } }
const call = (path: string, headers: Record<string, string> = {}) =>
  worker.fetch(new Request(`https://eno.vn${path}`, { headers }), {}, ctx) as Promise<Response>
const keyVariant = () => new URL(h.matched.at(-1)!).searchParams.get('__k')
/**
 * An ADAPTIVE routed page. `/` was the probe path until V5 pinned it to English on eno.vn (the `/vi`
 * pilot, below), and these suites are about the negotiated key; `/privacy` is routed and negotiates.
 */
const ADAPTIVE = '/privacy'

describe('edge Worker — the key is the language the origin renders (audit #127)', () => {
  const COOKIES = [
    null, 'lang=en', 'lang=vi', 'lang=EN', 'lang=VI', 'lang=%76%69', 'lang=%65%6E', 'lang=en; lang=vi', 'lang=vi; lang=en',
    'lang=vi;lang=en', 'lang=ko', 'lang=de', 'lang=zh-Hant', 'lang=fil', 'lang=tl', 'lang=zh-Hans', 'lang=zh-hans', 'lang=garbage', 'lang=', 'lang="vi"', 'x=1; lang=vi',
    'lang=vi; x=1', 'xlang=vi', 'lang=%E0%A4', 'lang', 'lang=vi%', 'a=b;  lang=vi',
    // A duplicate whose LAST value cannot be decoded: Next skips it, so the earlier one stands.
    'lang=vi; lang=%E0%A4', 'lang=en; lang=%E0%A4',
    // Regional tags are NOT supported cookie values at the origin either — both fall through.
    'lang=en-US', 'lang=vi-VN',
    // Whitespace: Next's parser does not trim, so neither may the Worker's copy.
    'lang=vi ; x=1', 'x=1;\tlang=vi', ' lang=vi', 'lang= vi',
  ]
  const ACCEPT = [
    null, 'vi', 'en-US,en;q=0.9', 'vi-VN,vi;q=0.9,en;q=0.8', 'zh-CN,vi;q=0.5', 'fr;q=0,vi', '*', 'ko,vi', 'VI', 'en;q=0.1, vi;q=0.9',
    'zh-TW,vi', 'de,vi;q=0.8', 'tl,vi', 'iw-IL,vi', 'in,vi', 'yue,vi', 'zh_TW,vi', 'fil-PH,vi', 'pt-BR,vi', 'ar-EG,vi', 'vi;q=0.5,en;q=0.5', 'vi;q=abc,en', 'en;q=1.5,vi', ' vi , en ', 'x-klingon,vi', '',
  ]

  for (const cookie of COOKIES) {
    for (const al of ACCEPT) {
      it(`cookie=${JSON.stringify(cookie)} accept-language=${JSON.stringify(al)}`, async () => {
        const headers: Record<string, string> = {}
        if (cookie != null) headers.cookie = cookie
        if (al != null) headers['accept-language'] = al
        await call(ADAPTIVE, headers)
        const expected = langVariantFor(new RequestCookies(new Headers(headers)).get(LANG_COOKIE)?.value, al)
        expect(keyVariant()).toBe(expected)
      })
    }
  }

  it("the Worker's LANGS literal is EXACTLY the app's list — both directions", async () => {
    // The loop below catches a code the Worker LACKS; only a direct comparison catches one it KEEPS
    // after the app drops it (that cookie would then key `en` while the origin falls through).
    const { readFileSync } = await import('node:fs')
    const src = readFileSync(new URL('../../infra/cloudflare/eno-html-edge-cache.js', import.meta.url), 'utf8')
    const literal = /const LANGS = (\[[^\]]*\]);/.exec(src)?.[1]
    expect(literal, 'LANGS literal not found in the Worker').toBeTruthy()
    expect(JSON.parse(literal!)).toEqual([...LANGS])
  })

  it("the Worker's LANGS list is the app's (a new language must reach both)", async () => {
    // Every supported code as a cookie, WITH a Vietnamese browser: a supported cookie wins, so the
    // app renders en for every code but vi. A code missing from the Worker's copy would fall through
    // to Accept-Language and key `vi` — without the header it would fall to `en` and pass anyway.
    for (const code of LANGS) {
      h.matched = []
      await call(ADAPTIVE, { cookie: `lang=${code}`, 'accept-language': 'vi' })
      expect(keyVariant(), code).toBe(code === 'vi' ? 'vi' : 'en')
    }
  })
})

describe('edge Worker — what may be stored', () => {
  it('a normal page is stored and the next reader HITs', async () => {
    const a = await call('/terms', { 'accept-language': 'vi' })
    expect(a.headers.get('x-eno-cache')).toBe('MISS')
    const b = await call('/terms', { 'accept-language': 'vi' })
    expect(b.headers.get('x-eno-cache')).toBe('HIT')
    expect(h.origin).toHaveLength(1)
  })

  it('a force-dynamic page (private, no-store) is passed through and NEVER stored (audit #402)', async () => {
    h.respond = () => ({ headers: { 'cache-control': 'private, no-cache, no-store, max-age=0, must-revalidate' } })
    const r = await call('/sellers/s1')
    expect(r.headers.get('x-eno-cache')).toBeNull()
    expect(r.headers.get('cache-control')).toMatch(/no-store/)
    expect(h.store.size).toBe(0)
    await call('/sellers/s1')
    expect(h.origin).toHaveLength(2) // every reader reaches the origin
  })

  it('a response that sets a cookie was rendered for one visitor — passed through, never stored', async () => {
    h.respond = () => ({ headers: { 'set-cookie': 'eno_handoff=abc; Path=/; HttpOnly' } })
    const r = await call('/')
    expect(r.headers.get('set-cookie')).toMatch(/eno_handoff/) // the visitor still gets it
    expect(h.store.size).toBe(0)
  })

  it('a page the origin does not mark shared-cacheable (no s-maxage, or no-cache) is never stored', async () => {
    for (const cc of ['public, max-age=0', 'public, max-age=60', 's-maxage=60, no-cache', 's-maxage=0']) {
      h.store.clear()
      h.respond = () => ({ headers: { 'cache-control': cc } })
      await call('/terms')
      expect(h.store.size, cc).toBe(0)
    }
  })

  it('a refresh refused ONLY for its Set-Cookie keeps the shared copy — one visitor cannot empty it', async () => {
    const now = Date.now()
    await call('/terms')
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    h.respond = () => ({ headers: { 'set-cookie': 'ab=1; Path=/' } })
    await call('/terms')
    await Promise.all(h.waits)
    expect(h.store.size).toBe(1)
  })

  it('a 304 on refresh keeps the copy (unchanged is not moved)', async () => {
    const now = Date.now()
    await call('/terms')
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    vi.stubGlobal('fetch', async () => new Response(null, { status: 304 }))
    await call('/terms')
    await Promise.all(h.waits)
    expect(h.store.size).toBe(1)
  })

  it('a response in the wrong language for its key is never stored', async () => {
    // The origin disagrees with the key (a future drift): it renders en for a vi request.
    vi.stubGlobal('fetch', async (req: Request) => { h.origin.push(req); return originResponse({}, 'en') })
    await call(ADAPTIVE, { 'accept-language': 'vi' })
    expect(h.store.size).toBe(0)
  })

  it('a page that TURNS force-dynamic is evicted on the next stale refresh', async () => {
    const now = Date.now()
    await call('/sellers/s2') // stored while it still sent s-maxage
    expect(h.store.size).toBe(1)
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000) // past FRESH_TTL
    h.respond = () => ({ headers: { 'cache-control': 'private, no-store' } })
    const r = await call('/sellers/s2')
    expect(r.headers.get('x-eno-cache')).toBe('STALE')
    await Promise.all(h.waits)
    expect(h.store.size).toBe(0)
  })

  it('a refresh that comes back in the wrong language neither overwrites NOR evicts the copy', async () => {
    // The mismatch describes this visitor's headers, not the document — the stored copy was checked
    // against its key when it was stored. Evicting would let one visitor empty the entry for all.
    const now = Date.now()
    await call(ADAPTIVE, { 'accept-language': 'vi' })
    const before = await h.store.get([...h.store.keys()][0])!.clone().text()
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    vi.stubGlobal('fetch', async (req: Request) => { h.origin.push(req); return originResponse({ html: 'ENGLISH' }, 'en') })
    await call(ADAPTIVE, { 'accept-language': 'vi' })
    await Promise.all(h.waits)
    expect(h.store.size).toBe(1)
    expect(await h.store.get([...h.store.keys()][0])!.clone().text()).toBe(before)
  })
})

describe('edge Worker — the deploy purges stored HTML by tag (speed plan item 2)', () => {
  it('every stored document carries Cache-Tag eno-html — the tag eno-deploy.sh purges instead of everything', async () => {
    await call('/terms', { 'accept-language': 'vi' })
    expect(h.store.size).toBe(1)
    expect([...h.store.values()][0].headers.get('cache-tag')).toBe('eno-html')
  })

  it('the tag never reaches a reader — MISS, HIT and STALE alike', async () => {
    const now = Date.now()
    const miss = await call('/terms')
    const hit = await call('/terms')
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    const stale = await call('/terms')
    await Promise.all(h.waits)
    expect([miss, hit, stale].map((r) => r.headers.get('x-eno-cache'))).toEqual(['MISS', 'HIT', 'STALE'])
    for (const r of [miss, hit, stale]) expect(r.headers.get('cache-tag')).toBeNull()
  })

  it('the tag in eno-deploy.sh is the tag the Worker stores (a rename breaks the purge silently)', async () => {
    const { readFileSync } = await import('node:fs')
    const deploy = readFileSync(new URL('../../infra/vn-node/eno-deploy.sh', import.meta.url), 'utf8')
    expect(deploy).toMatch(/EDGE_DEPLOY_TAGS="[^"]*\beno-html\b/)
  })
})

describe('edge Worker — markdown negotiation reaches the origin (audit #88)', () => {
  it('Accept: text/markdown bypasses the cache even when an HTML entry exists', async () => {
    await call('/') // plant an HTML entry for the default key
    h.matched = []
    h.respond = () => ({ html: '# eno', headers: { 'content-type': 'text/markdown; charset=utf-8' } })
    const r = await call('/', { accept: 'text/markdown' })
    expect(r.headers.get('content-type')).toMatch(/markdown/)
    expect(h.matched).toEqual([]) // never looked in the cache
  })
  it('is case-insensitive, unlike the zone Cache Rule it replaces', async () => {
    await call('/', { accept: 'TEXT/MARKDOWN' })
    expect(h.matched).toEqual([])
  })

  it('⛔ an AI fetcher that accepts any format, asking for /, /terms or /privacy, is sent to the origin asking for markdown', async () => {
    await call('/') // plant an HTML entry
    for (const [ua, path, accept] of [['Mozilla/5.0 (compatible; ChatGPT-User/1.0; +https://openai.com/bot)', '/', '*/*'], ['Claude-User/1.0', '/terms', '*/*'], ['Perplexity-User/1.0', '/privacy', '']]) {
      h.matched = []
      h.origin = []
      h.respond = () => ({ html: '# eno.vn', headers: { 'content-type': 'text/markdown; charset=utf-8' } })
      const r = await call(path, accept ? { 'user-agent': ua, accept } : { 'user-agent': ua })
      expect(r.headers.get('content-type'), `${ua} ${path}`).toMatch(/markdown/)
      expect(h.matched).toEqual([]) // never the stored HTML
      expect(h.origin.at(-1)!.headers.get('accept')).toBe('text/markdown')
      expect(r.headers.get('vary')).toBe('accept, user-agent')
    }
    h.respond = () => ({})
  })

  it('⛔ never for a crawler (search engines\' or the AI assistants\'), a browser, another path or the forum\'s zone', async () => {
    // The origin answers markdown ONLY when asked for it: if the Worker wrongly asked, the response turns markdown and
    // this fails, whether or not the request was answered from the cache (commit gate, opus).
    h.respond = (req: Request) => (req.headers.get('accept') === 'text/markdown' ? { html: '# md', headers: { 'content-type': 'text/markdown; charset=utf-8' } } : {})
    for (const [ua, path, host] of [['Mozilla/5.0 (compatible; Googlebot/2.1)', '/', 'eno.vn'], ['Mozilla/5.0 (compatible; bingbot/2.0)', '/', 'eno.vn'],
      // The AI assistants' crawlers read the HTML, as an audit of "content in the raw HTML" does (owner 2026-11-22).
      ['Mozilla/5.0 (compatible; GPTBot/1.2; +https://openai.com/gptbot)', '/', 'eno.vn'], ['ClaudeBot/1.0', '/', 'eno.vn'], ['OAI-SearchBot/1.0', '/', 'eno.vn'],
      ['Claude-SearchBot/1.0', '/', 'eno.vn'], ['PerplexityBot/1.0', '/', 'eno.vn'],
      ['Mozilla/5.0 (Macintosh) Safari/605.1.15', '/terms', 'eno.vn'], ['ChatGPT-User/1.0', '/c/rentals', 'eno.vn'], ['ChatGPT-User/1.0', '/', 'www.eno.forum'],
      ['ChatGPT-User/1.0', '/?category=teachers', 'eno.vn']]) {
      // `*/*`, the one Accept an AI fetcher gets markdown for: so this proves the UA, host and path exclusions themselves.
      const r = await worker.fetch(new Request(`https://${host}${path}`, { headers: { 'user-agent': ua, accept: '*/*' } }), {}, ctx)
      expect(r.headers.get('content-type') ?? '', `${ua} ${host}${path}`).not.toMatch(/markdown/)
    }
    // …and the same responder DOES give an agent markdown, so the check above can fail.
    const agent = await worker.fetch(new Request('https://eno.vn/terms', { headers: { 'user-agent': 'ChatGPT-User/1.0', accept: '*/*' } }), {}, ctx)
    expect(agent.headers.get('content-type')).toMatch(/markdown/)
    h.respond = () => ({})
  })

  it('⛔ an AI fetcher that asks for HTML gets the HTML (ora.ai 2026-11-28: "an agent that asks for HTML should get HTML")', async () => {
    h.respond = (req: Request) => (req.headers.get('accept') === 'text/markdown' ? { html: '# md', headers: { 'content-type': 'text/markdown; charset=utf-8' } } : {})
    for (const [ua, accept] of [['Claude-User/1.0', 'text/html'], ['ChatGPT-User/1.0', 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8'], ['Perplexity-User/1.0', 'TEXT/HTML']]) {
      const r = await worker.fetch(new Request('https://eno.vn/', { headers: { 'user-agent': ua, accept } }), {}, ctx)
      expect(r.headers.get('content-type') ?? '', `${ua} ${accept}`).not.toMatch(/markdown/)
    }
    h.respond = () => ({})
  })
})

/**
 * ⛔ THE `/vi` PILOT AT THE EDGE (SEO wave B, V4). On a piloted plain path the origin renders English
 * for everyone and `/vi` + the path Vietnamese for everyone (src/lib/lang-pinned.ts pinnedRoute), so
 * the key must follow the PATH there, not the visitor — or a Vietnamese visitor to `/` keys `vi`, the
 * origin answers `en`, storable() refuses it, and that visitor is never served from the edge.
 * The Worker ships with `PINNED_EN_PATHS` equal to the app's `VI_PREFIX_PATHS` (the drift test), so
 * the matrix runs a copy of the REAL Worker with the list filled (as V5 fills it) against an origin
 * that renders by the app's REAL pinnedRoute, and asserts key === rendered language for every combo.
 */
describe('edge Worker — the /vi pilot (V4)', () => {
  const PILOT = ['/', '/c/furniture-appliances']
  const SRC_URL = new URL('../../infra/cloudflare/eno-html-edge-cache.js', import.meta.url)
  const LITERAL = /const PINNED_EN_PATHS = (\[[^\]]*\]);/

  const temps: string[] = []
  afterAll(async () => {
    const { rmSync } = await import('node:fs')
    for (const d of temps.splice(0)) rmSync(d, { recursive: true, force: true })
  })

  /** The real Worker source with its pinned list replaced, written to a temp dir and imported fresh. */
  async function workerWith(list: string[]): Promise<typeof worker> {
    const { readFileSync, writeFileSync, mkdtempSync } = await import('node:fs')
    const { tmpdir } = await import('node:os')
    const { join } = await import('node:path')
    const src = readFileSync(SRC_URL, 'utf8')
    expect(LITERAL.test(src), 'PINNED_EN_PATHS literal not found in the Worker').toBe(true)
    const dir = mkdtempSync(join(tmpdir(), 'eno-worker-'))
    temps.push(dir)
    const file = join(dir, 'worker.mjs')
    writeFileSync(file, src.replace(LITERAL, `const PINNED_EN_PATHS = ${JSON.stringify(list)};`))
    return (await import(/* @vite-ignore */ file)).default
  }

  /** The origin: the app's pinnedRoute with the pilot ON for eno.vn (never on the forum), else langVariantFor. */
  async function pilotOrigin(live: readonly string[] = PILOT) {
    const { pinnedRoute, viPilotFor } = await import('@/lib/lang-pinned')
    vi.stubGlobal('fetch', async (req: Request) => {
      h.origin.push(req)
      const u = new URL(req.url)
      // The eno.vn container pilots (the marketplace edition); the forum's never does, and the proxy never
      // pins a storefront host (`apple.eno.vn`) — modelled here as "not the eno.vn site itself".
      const lists = viPilotFor(!['eno.vn', 'www.eno.vn'].includes(u.hostname.replace(/\.$/, '')), live, [])
      const pinned = pinnedRoute(u.pathname, lists)
      const negotiated = langVariantFor(new RequestCookies(req.headers).get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
      // Next strips a trailing slash with a 308 before the proxy runs; a `/vi…` the pilot does not serve
      // is a 404 at the origin (INTERNAL_PREFIX), as before the pilot.
      if (u.pathname.length > 1 && u.pathname.endsWith('/')) return originResponse({ status: 308, headers: { location: u.pathname.slice(0, -1) } }, negotiated)
      if (!pinned && /^\/vi(\/|$)/.test(u.pathname)) return originResponse({ status: 404 }, negotiated)
      return originResponse({}, pinned && 'variant' in pinned ? pinned.variant : negotiated)
    })
  }

  const callOn = (w: typeof worker, url: string, headers: Record<string, string> = {}) =>
    w.fetch(new Request(url, { headers }), {}, ctx) as Promise<Response>

  const COOKIES = [null, 'lang=en', 'lang=vi', 'lang=VI', 'lang=%76%69', 'lang=en; lang=vi', 'lang=ko', 'lang=garbage']
  const ACCEPT = [null, 'vi', 'vi-VN,vi;q=0.9,en;q=0.8', 'en-US,en;q=0.9', 'fr;q=0,vi', '*']
  const combos = COOKIES.flatMap((c) => ACCEPT.map((a) => {
    const headers: Record<string, string> = {}
    if (c != null) headers.cookie = c
    if (a != null) headers['accept-language'] = a
    return headers
  }))

  it('⛔ drift: the Worker\'s PINNED_EN_PATHS is EXACTLY the app\'s VI_PREFIX_PATHS', async () => {
    const { readFileSync } = await import('node:fs')
    const { VI_PREFIX_PATHS } = await import('@/lib/lang-pinned')
    const literal = LITERAL.exec(readFileSync(SRC_URL, 'utf8'))?.[1]
    expect(literal, 'PINNED_EN_PATHS literal not found in the Worker').toBeTruthy()
    expect(JSON.parse(literal!)).toEqual([...VI_PREFIX_PATHS])
  })

  it('pilot on, eno.vn apex and www: plain piloted paths key en and /vi twins key vi, for EVERY cookie × Accept-Language — and the origin agrees', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const host of ['https://eno.vn', 'https://www.eno.vn', 'https://ENO.VN', 'https://eno.vn.', 'https://www.eno.vn.']) {
      for (const [path, want] of [['/', 'en'], ['/c/furniture-appliances', 'en'], ['/vi', 'vi'], ['/vi/c/furniture-appliances', 'vi']] as const) {
        for (const headers of combos) {
          h.matched = []; h.store.clear()
          const r = await callOn(w, `${host}${path}?q=1`, headers)
          expect(keyVariant(), `${host}${path} ${JSON.stringify(headers)}`).toBe(want)
          // the origin rendered the key's language, so the entry is stored (guard 2 agrees)
          expect(r.headers.get('x-eno-cache'), `${host}${path} ${JSON.stringify(headers)}`).toBe('MISS')
          expect(h.store.size).toBe(1)
        }
      }
    }
  })

  it('pilot on: a Vietnamese visitor to `/` now HITs the en entry an English visitor stored', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    await callOn(w, 'https://eno.vn/', { 'accept-language': 'en-US' })
    const r = await callOn(w, 'https://eno.vn/', { 'accept-language': 'vi', cookie: 'lang=vi' })
    expect(r.headers.get('x-eno-cache')).toBe('HIT')
    expect(r.headers.get('content-language')).toBe('en')
    expect(h.origin).toHaveLength(1)
  })

  it('pilot on: a /vi path the pilot does not serve keys vi, 404s (or 308s off a slash) at the origin, never stored', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const [path, status] of [['/vi/c/rentals', 404], ['/vi/c/furniture-appliances/binh-trung', 404], ['/vi/vi', 404], ['/vi/', 308], ['/vi/c/furniture-appliances/', 308]] as const) {
      h.store.clear()
      const r = await callOn(w, `https://eno.vn${path}`, { cookie: 'lang=en' })
      expect(keyVariant(), path).toBe('vi')
      expect(r.status, path).toBe(status)
      expect(h.store.size, path).toBe(0)
    }
  })

  it('pilot on: every other path still negotiates — /c/rentals, /privacy, a sub-path, a slash', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const path of ['/c/rentals', '/privacy', '/c/furniture-appliances/binh-trung', '/c/furniture-appliances/']) {
      for (const headers of combos) {
        h.matched = []
        await callOn(w, `https://eno.vn${path}`, headers)
        const expected = langVariantFor(new RequestCookies(new Headers(headers)).get(LANG_COOKIE)?.value, headers['accept-language'] ?? null)
        expect(keyVariant(), `${path} ${JSON.stringify(headers)}`).toBe(expected)
      }
    }
  })

  /**
   * ⛔ THE ADDRESS-PINNED SECTIONS (2026-12-11, PINNED_SECTIONS). The origin renders `/guides…` and `/price…` English and
   * `/huong-dan…` and `/gia…` Vietnamese for everyone; the key must follow, or the other language's visitors (Googlebot
   * among them: no Accept-Language → `en`) are refused by storable() and never served from the edge.
   */
  const SECTION_PATHS = [
    ['/guides', 'en'], ['/guides/cpo-iphone-meaning', 'en'], ['/price', 'en'], ['/price/apple-iphone-16', 'en'],
    ['/huong-dan', 'vi'], ['/huong-dan/iphone-cpo-la-gi', 'vi'], ['/gia', 'vi'], ['/gia/apple-iphone-16-pro-max', 'vi'],
  ] as const

  it('⛔ drift: the address-pinned sections key exactly what the app\'s pinnedRoute renders, for EVERY cookie × Accept-Language, apex and www — and are stored', async () => {
    const { pinnedVariant } = await import('@/lib/lang-pinned')
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const host of ['https://eno.vn', 'https://www.eno.vn', 'https://eno.vn.']) {
      for (const [path, want] of SECTION_PATHS) {
        expect(pinnedVariant(path), `the app pins ${path}`).toBe(want)
        for (const headers of combos) {
          h.matched = []; h.store.clear()
          const r = await callOn(w, `${host}${path}`, headers)
          expect(keyVariant(), `${host}${path} ${JSON.stringify(headers)}`).toBe(want)
          expect(r.headers.get('content-language'), `${host}${path} ${JSON.stringify(headers)}`).toBe(want)
          expect(r.headers.get('x-eno-cache'), `${host}${path} ${JSON.stringify(headers)}`).toBe('MISS')
          expect(h.store.size, `${host}${path} ${JSON.stringify(headers)}`).toBe(1)
        }
      }
    }
  })

  it('a crawler with no Accept-Language HITs the /huong-dan and /gia entry a Vietnamese reader stored (measured DYNAMIC 2026-12-11)', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const path of ['/huong-dan/iphone-cpo-la-gi', '/gia/apple-iphone-16-pro-max']) {
      h.store.clear(); h.origin = []
      await callOn(w, `https://eno.vn${path}`, { 'accept-language': 'vi-VN,vi;q=0.9', cookie: 'lang=vi' })
      const bot = await callOn(w, `https://eno.vn${path}`, { 'user-agent': 'Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)' })
      expect(bot.headers.get('x-eno-cache'), path).toBe('HIT')
      expect(bot.headers.get('content-language'), path).toBe('vi')
      expect(h.origin, path).toHaveLength(1)
    }
  })

  it('a path that only LOOKS like a pinned section keeps negotiating — deeper, capitalised, a hyphenated sibling — and the app agrees it is not pinned', async () => {
    const { pinnedVariant } = await import('@/lib/lang-pinned')
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const path of ['/guides/a/b', '/price/apple/iphone', '/gia/a/b', '/huong-dan/A', '/gia-re', '/huong-dan-x', '/price-list', '/guides/a--b']) {
      expect(pinnedVariant(path), `the app does not pin ${path}`).toBeNull()
      for (const headers of combos) {
        h.matched = []
        await callOn(w, `https://eno.vn${path}`, headers)
        const expected = langVariantFor(new RequestCookies(new Headers(headers)).get(LANG_COOKIE)?.value, headers['accept-language'] ?? null)
        expect(keyVariant(), `${path} ${JSON.stringify(headers)}`).toBe(expected)
      }
    }
  })

  it('⛔ a storefront or forum host never reaches the sections\' pin — it is not a content path there, so it is never keyed', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const host of ['https://apple.eno.vn', 'https://www.eno.forum', 'https://eno.vn.evil.example']) {
      for (const [path] of SECTION_PATHS) {
        h.matched = []; h.store.clear()
        await callOn(w, `${host}${path}`, { 'accept-language': 'en-US' })
        expect(h.matched, `${host}${path}`).toEqual([])
        expect(h.store.size, `${host}${path}`).toBe(0)
      }
    }
  })

  it('pilot on: a path that only LOOKS like the pilot\'s is never keyed at all — /vietnam-evisa, /video, a capital /C/ (speed plan item 10)', async () => {
    // These were never routed (`/vi*` is the forbidden pattern; route paths are case-sensitive). Under the catch-all they
    // reach the Worker, and cacheablePath hands them straight to the origin: never keyed, so never pinned either way.
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const path of ['/vietnam-evisa', '/vietnam', '/video', '/C/furniture-appliances']) {
      for (const headers of combos) {
        h.matched = []; h.store.clear()
        await callOn(w, `https://eno.vn${path}`, headers)
        expect(h.matched, `${path} ${JSON.stringify(headers)}`).toEqual([])
        expect(h.store.size).toBe(0)
      }
    }
  })

  it('⛔ forum hosts and storefront hosts are NEVER pinned to en — `/` keeps negotiating there', async () => {
    const w = await workerWith(PILOT)
    await pilotOrigin()
    for (const host of ['https://eno.forum', 'https://www.eno.forum', 'https://apple.eno.vn', 'https://eno.vn.evil.example']) {
      for (const path of ['/', '/c/furniture-appliances']) {
        h.matched = []; h.store.clear()
        const r = await callOn(w, `${host}${path}`, { 'accept-language': 'vi' })
        expect(keyVariant(), `${host}${path}`).toBe('vi')
        expect(r.headers.get('content-language'), `${host}${path}`).toBe('vi')
        expect(h.store.size, `${host}${path}`).toBe(1)
      }
    }
  })

  it('as shipped — the real Worker against an origin on the app\'s real list: every entry is stored, then HITs', async () => {
    const { VI_PREFIX_PATHS } = await import('@/lib/lang-pinned')
    await pilotOrigin(VI_PREFIX_PATHS)
    for (const path of ['/', '/c/furniture-appliances', '/c/rentals', '/privacy']) {
      for (const headers of combos) {
        h.matched = []; h.store.clear(); h.origin = []
        const first = await call(path, headers)
        const negotiated = langVariantFor(new RequestCookies(new Headers(headers)).get(LANG_COOKIE)?.value, headers['accept-language'] ?? null)
        const want = VI_PREFIX_PATHS.includes(path) ? 'en' : negotiated
        expect(keyVariant(), `${path} ${JSON.stringify(headers)}`).toBe(want)
        expect(first.headers.get('x-eno-cache'), `${path} ${JSON.stringify(headers)}`).toBe('MISS')
        const again = await call(path, headers)
        expect(again.headers.get('x-eno-cache')).toBe('HIT')
        expect(again.headers.get('content-language')).toBe(want)
        expect(h.origin).toHaveLength(1)
      }
    }
  })
})

describe('edge Worker — Server-Timing for the page-speed totals (speed plan item 5)', () => {
  /** A Workers request carries `cf`; the test Request does not, so it is attached here. */
  const callCf = (path: string, headers: Record<string, string> = {}, colo = 'HKG') => {
    const req = new Request(`https://eno.vn${path}`, { headers })
    Object.defineProperty(req, 'cf', { value: { colo } })
    return worker.fetch(req, {}, ctx) as Promise<Response>
  }
  const timing = (r: Response) => (r.headers.get('server-timing') || '').split(/\s*,\s*/).filter(Boolean)
  /** What nginx adds to every app answer (infra/vn-node/nginx/eno.conf — the eno_st_* maps). */
  const NGINX = 'edge;desc="SIN", app;dur=12, ncache;desc="MISS"'

  it('MISS: the origin\'s own entries, the edge state and the Worker\'s wait — and the STORED copy carries none of it', async () => {
    h.respond = () => ({ headers: { 'server-timing': NGINX } })
    const r = await callCf(ADAPTIVE)
    const t = timing(r)
    expect(t).toEqual(expect.arrayContaining(['edge;desc="SIN"', 'app;dur=12', 'ncache;desc="MISS"', 'ecache;desc="MISS"']))
    expect(t.find((e) => e.startsWith('origin;dur='))).toMatch(/^origin;dur=\d+$/)
    // nginx already named the data centre: the Worker does not add a second edge entry.
    expect(t.filter((e) => e.startsWith('edge;'))).toHaveLength(1)
    expect([...h.store.values()][0].headers.get('server-timing')).toBeNull()
  })

  it('HIT and STALE: the reader\'s own colo and state, never the fill\'s numbers', async () => {
    h.respond = () => ({ headers: { 'server-timing': NGINX } })
    await callCf(ADAPTIVE)
    const hit = await callCf(ADAPTIVE, {}, 'HKG')
    expect(timing(hit)).toEqual(['edge;desc="HKG"', 'ecache;desc="HIT"'])
    const key = [...h.store.keys()][0]
    const old = h.store.get(key)!
    const aged = new Response(old.body, old)
    aged.headers.set('x-eno-stored', String(Date.now() - 3_600_000))
    h.store.set(key, aged)
    const stale = await callCf(ADAPTIVE, {}, 'SIN')
    expect(stale.headers.get('x-eno-cache')).toBe('STALE')
    expect(timing(stale)).toEqual(['edge;desc="SIN"', 'ecache;desc="STALE"'])
    await Promise.all(h.waits)
  })

  /** Workers hand back fetch() responses with IMMUTABLE headers: setting one throws (the visitor would get a 1101). */
  const immutable = (res: Response): Response => {
    const headers = new Proxy(res.headers, {
      get(t, p) {
        if (p === 'set' || p === 'append' || p === 'delete') return () => { throw new TypeError("Can't modify immutable headers.") }
        const v = Reflect.get(t, p, t)
        return typeof v === 'function' ? v.bind(t) : v
      },
    })
    Object.defineProperty(res, 'headers', { value: headers })
    return res
  }

  it('DYN (an origin page the edge may not keep) and PASS (signed in) are COPIED before timing — never a throw', async () => {
    vi.stubGlobal('fetch', async () => immutable(new Response('<html lang="en">x</html>', {
      headers: { 'content-type': 'text/html', 'content-language': 'en', 'cache-control': 'private, no-store', 'server-timing': NGINX },
    })))
    const dyn = await callCf('/sellers/s1')
    expect(await dyn.text()).toBe('<html lang="en">x</html>')
    expect(timing(dyn)).toEqual(expect.arrayContaining(['app;dur=12', 'ecache;desc="DYN"']))
    expect(h.store.size).toBe(0)
    const pass = await callCf(ADAPTIVE, { cookie: 'sb-x-auth-token=abc' })
    expect(timing(pass)).toEqual(expect.arrayContaining(['ecache;desc="PASS"', 'app;dur=12']))
    expect(timing(pass).find((e) => e.startsWith('origin;dur='))).toBeTruthy()
  })

  it('no nginx timing (not installed yet): the Worker still names the colo; a colo that is not 3 letters is left out', async () => {
    const r = await callCf(ADAPTIVE)
    expect(timing(r)).toEqual(expect.arrayContaining(['edge;desc="HKG"', 'ecache;desc="MISS"']))
    h.store.clear()
    const odd = await callCf(ADAPTIVE, {}, 'hkg"; evil')
    expect(timing(odd).some((e) => e.startsWith('edge;'))).toBe(false)
  })

  it('markdown, RSC, API and non-GET requests are passed through untouched (no timing added)', async () => {
    for (const r of [
      await callCf(ADAPTIVE, { accept: 'text/markdown' }),
      await callCf(ADAPTIVE, { rsc: '1' }),
      await callCf('/api/x'),
    ]) expect(r.headers.get('server-timing')).toBeNull()
  })
})

describe('edge Worker — the catch-all route (speed plan item 10)', () => {
  /** Every request the cache logic handles reads the cache first; a pass-through never does. */
  const throughCache = async (path: string) => {
    h.matched = []
    await call(path)
    return h.matched.length > 0
  }

  it('a path the old routes did not cover is handed to the origin untouched — no cache read, no timing, same URL', async () => {
    for (const path of ['/listings/abc', '/dashboard', '/teachers/join', '/messages/x', '/vietnam-evisa', '/vi-en', '/c', '/sellers',
      '/robots.txt', '/manifest.webmanifest', '/saved?x=1']) {
      h.matched = []; h.origin = []
      const r = await call(path)
      expect(h.matched, path).toEqual([])
      expect(r.headers.get('server-timing'), path).toBeNull()
      expect(h.origin.map((q) => q.url), path).toEqual([`https://eno.vn${path}`])
    }
  })

  it('every path the old routes covered still goes through the cache — and the home page now WITH a query', async () => {
    for (const path of ['/', '/?q=fridge', '/?category=rentals', '/c/rentals', '/c/rentals?q=studio', '/privacy', '/safety', '/safety-tips',
      '/terms', '/terms/old', '/sellers/s1', '/vi', '/vi/c/rentals']) {
      expect(await throughCache(path), path).toBe(true)
    }
  })

  it('the content pages go through the cache on eno.vn only (owner, 2026-11-19) — guides, schools, about; never the evisa desk, a vi- prefix or a deeper hyphen path', async () => {
    for (const path of ['/guides', '/huong-dan', '/schools', '/schools/awards/2026', '/about', '/partners', '/trust', '/help/x',
      '/moving-to-vietnam', '/mua-iphone-o-dau-uy-tin', '/teach-in-vietnam', '/moving-to-vietnam?fbclid=x',
      // the model price pages and hubs (owner, 2026-12-11)
      '/gia', '/gia/apple-iphone-16', '/price', '/price/apple-iphone-16',
      // the teaching guides and the calculators (2026-12-14)
      '/teach-in-vietnam/english-teacher-salary-in-vietnam', '/tools', '/tools/x']) {
      expect(await throughCache(path), path).toBe(true)
    }
    for (const path of ['/vietnam-evisa', '/vi-en', '/listings/abc', '/dashboard', '/teachers/join', '/a-b/c', '/aboutx', '/toolsx', '/teach-in-vietnamx/a']) {
      expect(await throughCache(path), path).toBe(false)
    }
    // www and a fully-qualified host are eno.vn; the forum zone, apex or www, keeps the old list.
    for (const [host, cached] of [['www.eno.vn', true], ['eno.vn.', true], ['www.eno.forum', false], ['eno.forum', false]] as const) {
      h.matched = []
      await worker.fetch(new Request(`https://${host}/moving-to-vietnam`), {}, ctx)
      expect(h.matched.length > 0, host).toBe(cached)
    }
  })

  it('a hyphenated name is routed, not trusted: a store page (/eno-trading answers private, measured 2026-11-19) or one that sets a cookie is never stored', async () => {
    const answers: Record<string, string>[] = [{ 'cache-control': 'private, no-cache, no-store, max-age=0, must-revalidate' }, { 'set-cookie': 'a=1; Path=/' }]
    for (const headers of answers) {
      h.respond = () => ({ headers })
      h.origin = []
      expect((await call('/eno-trading')).headers.get('x-eno-cache')).not.toBe('HIT')
      expect((await call('/eno-trading')).headers.get('x-eno-cache')).not.toBe('HIT')
      expect(h.origin).toHaveLength(2)
    }
  })

  it('a click id or campaign tag does not split the entry: the tagged visit HITs what the plain one stored', async () => {
    const plain = await call('/c/rentals')
    expect(plain.headers.get('x-eno-cache')).toBe('MISS')
    for (const q of ['fbclid=IwAR123', 'utm_source=facebook&utm_medium=paid&utm_campaign=c1', 'zarsrc=31&utm_source=zalo&gidzl=abc', 'FBCLID=x&UTM_TERM=y',
      'gclid=a&gbraid=b&srsltid=c&ttclid=d&msclkid=e&igshid=f&_gl=g&mc_cid=h']) {
      const tagged = await call(`/c/rentals?${q}`)
      expect(tagged.headers.get('x-eno-cache'), q).toBe('HIT')
    }
    expect(h.origin).toHaveLength(1)
  })

  it('the key drops only the tags — the rest of the query keeps its own entry, in the reader\'s order', async () => {
    const keyOf = async (path: string) => { h.matched = []; await call(path); return h.matched[0] }
    expect(await keyOf('/?fbclid=1')).toBe('https://eno.vn/?__k=en')
    expect(await keyOf('/?category=rentals&fbclid=1&sort=new')).toBe('https://eno.vn/?category=rentals&sort=new&__k=en')
    // Not tags: an unknown name is assumed to change the page.
    expect(await keyOf('/c/rentals?ref=abc&utm=1')).toBe('https://eno.vn/c/rentals?ref=abc&utm=1&__k=en')
    // The same parameters to Next share one entry, whatever the spelling.
    expect(await keyOf('/c/rentals?q=a%20b')).toBe(await keyOf('/c/rentals?q=a+b&fbclid=x'))
  })

  it('the origin still gets the reader\'s whole URL — only the KEY drops the tags', async () => {
    await call('/c/rentals?q=x&fbclid=IwAR9&utm_source=zalo')
    expect(h.origin.map((q) => q.url)).toEqual(['https://eno.vn/c/rentals?q=x&fbclid=IwAR9&utm_source=zalo'])
  })

  it('a MISS answers without waiting for the store — a put that never settles cannot hold the reader', async () => {
    vi.stubGlobal('caches', {
      default: {
        match: async () => undefined,
        put: () => new Promise(() => {}),
        delete: async () => true,
      },
    })
    const r = await call('/terms', { 'accept-language': 'vi' })
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    expect(await r.text()).toBe('<html lang="vi">x</html>')
    expect(r.headers.get('x-eno-diag')).toBeNull()
    expect(h.waits).toHaveLength(1)
  })

  it('a put that REJECTS still answers the reader, and says so in the Worker log', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    vi.stubGlobal('caches', {
      default: {
        match: async () => undefined,
        put: async () => { throw new Error('quota') },
        delete: async () => true,
      },
    })
    const r = await call('/terms')
    expect(r.status).toBe(200)
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    await Promise.all(h.waits)
    expect(warn).toHaveBeenCalledWith('eno-html-edge-cache: cache.put failed:', 'quota')
  })

  it('fails open only for the GETs it caches — a write or a passed-through page is never re-sent by the runtime', async () => {
    const pass = vi.fn()
    const failOpen = { waitUntil: ctx.waitUntil, passThroughOnException: pass }
    await worker.fetch(new Request('https://eno.vn/terms'), {}, failOpen)
    expect(pass).toHaveBeenCalledTimes(1)
    await worker.fetch(new Request('https://eno.vn/dashboard'), {}, failOpen)
    await worker.fetch(new Request('https://eno.vn/post', { method: 'POST', body: 'x' }), {}, failOpen)
    await worker.fetch(new Request('https://eno.vn/', { method: 'POST', body: 'x' }), {}, failOpen)
    await worker.fetch(new Request('https://eno.vn/c/rentals', { headers: { rsc: '1' } }), {}, failOpen)
    expect(pass).toHaveBeenCalledTimes(1)
  })

  it('the forum\'s canonical host behaves the same — and its entries never answer eno.vn (the key carries the host)', async () => {
    const at = (url: string) => worker.fetch(new Request(url, { headers: { 'accept-language': 'vi' } }), {}, ctx) as Promise<Response>
    expect((await at('https://www.eno.forum/')).headers.get('x-eno-cache')).toBe('MISS')
    expect((await at('https://www.eno.forum/?fbclid=IwAR1&utm_source=zalo')).headers.get('x-eno-cache')).toBe('HIT')
    expect([...h.store.keys()]).toEqual(['https://www.eno.forum/?__k=vi'])
    // The same path on eno.vn is its own entry.
    expect((await at('https://eno.vn/privacy')).headers.get('x-eno-cache')).toBe('MISS')
    expect((await at('https://www.eno.forum/privacy')).headers.get('x-eno-cache')).toBe('MISS')
    // A forum page the Worker does not cache is handed through.
    h.matched = []
    const r = await at('https://www.eno.forum/brands')
    expect(h.matched).toEqual([])
    expect(r.headers.get('server-timing')).toBeNull()
  })
})

describe('edge Worker — signed-in readers read the shared copy, never write it (speed plan item 10)', () => {
  const AUTH = 'sb-sbenovn-auth-token=base64-session; eno-consent-v2=v2.010.1.abcdefgh'
  const age = (key: string, secondsAgo: number) => {
    const old = h.store.get(key)!
    const aged = new Response(old.body, old)
    aged.headers.set('x-eno-stored', String(Date.now() - secondsAgo * 1000))
    h.store.set(key, aged)
  }

  it('a HIT serves a signed-in reader the copy an anonymous reader stored — no origin call', async () => {
    const anon = await call('/terms', { 'accept-language': 'en-US' })
    const stored = await anon.text()
    const r = await call('/terms', { 'accept-language': 'en-US', cookie: AUTH })
    expect(r.headers.get('x-eno-cache')).toBe('HIT')
    expect(await r.text()).toBe(stored)
    expect(h.origin).toHaveLength(1)
  })

  it('a signed-in MISS is passed through WITH their cookies and never stored — even when the page is storable', async () => {
    const r = await call('/terms', { 'accept-language': 'en-US', cookie: AUTH })
    expect(r.headers.get('server-timing')).toContain('ecache;desc="PASS"')
    expect(h.origin).toHaveLength(1)
    expect(h.origin[0].headers.get('cookie')).toBe(AUTH)
    expect(h.store.size).toBe(0)
  })

  it('a STALE behind a signed-in reader refreshes WITHOUT the session — only the lang cookie goes', async () => {
    await call('/terms', { cookie: 'lang=vi' })
    const key = [...h.store.keys()][0]
    age(key, 3600)
    h.origin = []
    const r = await call('/terms', { cookie: `lang=vi; ${AUTH}` })
    expect(r.headers.get('x-eno-cache')).toBe('STALE')
    await Promise.all(h.waits)
    expect(h.origin).toHaveLength(1)
    expect(h.origin[0].headers.get('cookie')).toBe('lang=vi')
    expect(h.store.get(key)!.headers.get('content-language')).toBe('vi')
  })

  it('an anonymous refresh carries the lang cookie alone too (consent and the rest stay with the reader)', async () => {
    await call('/terms', { 'accept-language': 'en-US' })
    const key = [...h.store.keys()][0]
    age(key, 3600)
    h.origin = []
    const before = Number(h.store.get(key)!.headers.get('x-eno-stored'))
    await call('/terms', { 'accept-language': 'en-US', cookie: 'eno-consent-v2=v2.010.1.abcdefgh; eno_attr=x' })
    await Promise.all(h.waits)
    expect(h.origin[0].headers.get('cookie')).toBeNull()
    // …and the cookie-less answer was storable: the entry was replaced, not left to age.
    expect(Number(h.store.get(key)!.headers.get('x-eno-stored'))).toBeGreaterThan(before)
  })

  it('a signed-in reader\'s language still picks the key — lang=vi reads the vi copy', async () => {
    await call('/terms', { cookie: 'lang=vi' })
    h.matched = []
    const r = await call('/terms', { cookie: `lang=vi; ${AUTH}`, 'accept-language': 'en-US' })
    expect(keyVariant()).toBe('vi')
    expect(r.headers.get('x-eno-cache')).toBe('HIT')
    expect(r.headers.get('content-language')).toBe('vi')
  })
})

describe('edge Worker — RSC payloads are cached under a CHECKED `_rsc` (speed plan item 10c, 2026-10-18)', () => {
  /**
   * Next's own hash, fed exactly the way next/dist/server/base-server.js (16.5.3) feeds it: the prefetch value only if it
   * is 1/2/3/4 (16.3.8: 1/2/3); the segment header — or, prefetch exactly "1", the same header kept as request meta by handleRSCRequest, so
   * an EMPTY one hashes as "" there and as absent otherwise. The Worker must agree with THIS, not with a copy of itself
   * (review 2026-10-18: the first helper copied the Worker's own rule, so nine combinations agreed by construction).
   */
  const baseServer = (hd: Record<string, string>) => {
    const p = hd['next-router-prefetch']
    const sg = hd['next-router-segment-prefetch']
    return [p === '1' || p === '2' || p === '3' || p === '4' ? p : undefined,
      sg || (p === '1' && sg !== undefined ? sg : undefined), hd['next-router-state-tree'], hd['next-url']] as const
  }
  const nextRsc = (hd: Record<string, string>) => computeCacheBustingSearchParam(...baseServer(hd))
  const TREE = encodeURIComponent('["",{"children":[["lang","en","d",null],{"children":["__PAGE__",{}]}]},null,null,true]')
  /** The two shapes the Worker caches, as the 16.3.8 client sends them (captured on production, 10-18): a tap… */
  const NAV = { rsc: '1', 'next-router-state-tree': TREE, 'next-url': '/en' }
  /** …and the route-tree prefetch of a visible link. */
  const TREE_PREFETCH = { rsc: '1', 'next-router-prefetch': '1', 'next-router-segment-prefetch': '/_tree', 'next-url': '/en' }
  const AUTH = 'sb-sbenovn-auth-token=base64-session'
  const PAYLOAD = '0:{"b":"build-1","f":[]}\n'
  const ORIGIN_VARY = 'rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Accept-Encoding'
  /**
   * The origin as measured on /c/rentals, running base-server's own check: `rsc: 1` with the `_rsc` its headers hash to
   * (or the legacy one) gets the payload and these headers; a mismatch gets the 307 to the right one; anything else the
   * page. Its rewrite header echoes the whole query, as the live one does.
   */
  const rscOrigin = async (req: Request): Promise<Origin> => {
    if (req.headers.get('rsc') !== '1') return {}
    const hd = Object.fromEntries(req.headers)
    const u = new URL(req.url)
    const sent = u.searchParams.get('_rsc')
    const right = await nextRsc(hd)
    if (sent !== right && (sent === null || sent !== computeLegacyCacheBustingSearchParam(...baseServer(hd)))) {
      u.searchParams.set('_rsc', right)
      return { status: 307, html: '', headers: { location: u.pathname + u.search } }
    }
    return { html: PAYLOAD, headers: { 'content-type': 'text/x-component', 'cache-control': 's-maxage=21600, stale-while-revalidate=31514400',
      vary: ORIGIN_VARY, 'x-nextjs-stale-time': '300', 'x-nextjs-deployment-id': 'build-1', 'x-middleware-rewrite': `/en${u.pathname}${u.search}` } }
  }
  const withHeaders = (extra: Record<string, string>, html?: string) => async (req: Request): Promise<Origin> => {
    const o = await rscOrigin(req)
    return { ...o, ...(html ? { html } : {}), headers: { ...o.headers, ...extra } }
  }
  const rscCall = async (path: string, hd: Record<string, string>, extra: Record<string, string> = {}) =>
    call(`${path}${path.includes('?') ? '&' : '?'}_rsc=${await nextRsc(hd)}`, { ...hd, ...extra })
  const age = (key: string, ms: number) => {
    const old = h.store.get(key)!
    const aged = new Response(old.body, old)
    aged.headers.set('x-eno-stored', String(Date.now() - ms))
    h.store.set(key, aged)
  }
  beforeEach(() => { h.respond = rscOrigin })

  it('pins the values production answered (2026-10-18) — Next\'s function fed the way base-server feeds it', async () => {
    // The live origin's 307 targets for a bare prefetch, and for the same with an EMPTY segment header — "" in the hash,
    // not "0", the case the first copy got wrong.
    expect(await nextRsc({ rsc: '1', 'next-router-prefetch': '1' })).toBe('HEAvJdHAQJrUAe2K')
    expect(await nextRsc({ rsc: '1', 'next-router-prefetch': '1', 'next-router-segment-prefetch': '' })).toBe('OqDmGSecg0TLFAKA')
    // The route-tree prefetch an English home page fires for /c/teachers: cached under exactly that value.
    expect(await nextRsc(TREE_PREFETCH)).toBe('ry-B8umWgNEV4JR9')
    expect((await call('/c/teachers?_rsc=ry-B8umWgNEV4JR9', TREE_PREFETCH)).headers.get('x-eno-cache')).toBe('MISS')
    expect((await call('/c/teachers?_rsc=ry-B8umWgNEV4JR9', TREE_PREFETCH)).headers.get('x-eno-cache')).toBe('HIT')
  })

  it('⛔ pins the Next version the Worker\'s copy was checked against — an upgrade must re-check it, not inherit it', async () => {
    // expectedRscParam and rscCacheable copy Next 16.3.8: what base-server.js hashes into `_rsc` and how it normalises
    // the headers, is-rsc-request.js, and the client's next-url rule (a refresh sends none). After an upgrade, re-read
    // those and re-capture a home visit, a tap and a router.refresh() against the preview, then bump this.
    // 16.5.3, re-checked 2026-12-20: cache-busting-search-param.js, is-rsc-request.js and the Vary list unchanged;
    // base-server also hashes prefetch "4" (runtime-prefetch navigation; copied, never cached); a refresh still sends
    // no next-url. Captured on a local production preview: the home visit's route-tree prefetch ("1" + /_tree), a tap
    // (no prefetch header, tree + next-url) and a router.refresh() (no next-url) — the first two cached under Next's
    // own `_rsc`, the refresh and every segment prefetch passed through; no "4" was sent.
    const { createRequire } = await import('node:module')
    expect(createRequire(import.meta.url)('next/package.json').version).toBe('16.5.3')
  })

  it('⛔ drift: the Worker takes exactly Next\'s own `_rsc`, and only for its two shapes — every combination of the four router headers', async () => {
    const cacheable = (hd: Record<string, string>) =>
      (hd['next-url'] ?? '').startsWith('/') &&
      (hd['next-router-prefetch'] === undefined
        ? hd['next-router-segment-prefetch'] === undefined
        : hd['next-router-prefetch'] === '1' && hd['next-router-segment-prefetch'] === '/_tree')
    let checked = 0
    let cached = 0
    for (const p of [undefined, '0', '1', '2', '3', '4', 'x', ''])
      for (const sg of [undefined, '', '0', '/_tree', '/$d$lang/!KGhvbWUp/__PAGE__'])
        for (const t of [undefined, '', TREE])
          for (const u of [undefined, '', '0', '/en/c/rentals']) {
            const hd: Record<string, string> = { rsc: '1' }
            if (p !== undefined) hd['next-router-prefetch'] = p
            if (sg !== undefined) hd['next-router-segment-prefetch'] = sg
            if (t !== undefined) hd['next-router-state-tree'] = t
            if (u !== undefined) hd['next-url'] = u
            const right = await nextRsc(hd)
            const wrong = right ? right.replace(/^./, (c) => (c === 'A' ? 'B' : 'A')) : 'AAAAAAAAAAAAAAAA'
            h.matched = []
            await call(`/c/rentals?_rsc=${right}`, hd)
            expect(h.matched.length > 0, JSON.stringify(hd)).toBe(cacheable(hd))
            h.matched = []
            await call(`/c/rentals?_rsc=${wrong}`, hd)
            expect(h.matched, JSON.stringify(hd)).toEqual([])
            checked++
            if (cacheable(hd)) cached++
          }
    expect([checked, cached]).toEqual([480, 6])
  })

  it('⛔ drift: the HASH alone is Next\'s for every combination — run through a copy of the Worker that checks every `rsc: 1` request', async () => {
    // The real Worker never gets as far as hashing most of these (rscCacheable turns them away first), so the shape
    // filter would hide a hash that drifted — the empty segment the first copy got wrong is one of them. Widen it here.
    const { readFileSync, writeFileSync, mkdtempSync, rmSync } = await import('node:fs')
    const { tmpdir } = await import('node:os')
    const { join } = await import('node:path')
    const src = readFileSync(new URL('../../infra/cloudflare/eno-html-edge-cache.js', import.meta.url), 'utf8')
    const head = 'function rscCacheable(headers) {'
    expect(src.includes(head), 'rscCacheable not found in the Worker').toBe(true)
    const dir = mkdtempSync(join(tmpdir(), 'eno-rsc-hash-'))
    try {
      const file = join(dir, 'worker.mjs')
      writeFileSync(file, src.replace(head, `${head} return headers.get("rsc") === "1";`))
      const hashOnly = (await import(/* @vite-ignore */ file)).default as typeof worker
      let checked = 0
      for (const p of [undefined, '0', '1', '2', '3', '4', 'x', ''])
        for (const sg of [undefined, '', '0', '/_tree', '/$d$lang/!KGhvbWUp/__PAGE__'])
          for (const t of [undefined, '', TREE])
            for (const u of [undefined, '', '0', '/en/c/rentals']) {
              const hd: Record<string, string> = { rsc: '1' }
              if (p !== undefined) hd['next-router-prefetch'] = p
              if (sg !== undefined) hd['next-router-segment-prefetch'] = sg
              if (t !== undefined) hd['next-router-state-tree'] = t
              if (u !== undefined) hd['next-url'] = u
              const right = await nextRsc(hd)
              const wrong = right ? right.replace(/^./, (c) => (c === 'A' ? 'B' : 'A')) : 'AAAAAAAAAAAAAAAA'
              for (const [q, want] of [[right, true], [wrong, false]] as const) {
                h.matched = []
                await hashOnly.fetch(new Request(`https://eno.vn/c/rentals?_rsc=${q}`, { headers: hd }), {}, ctx)
                expect(h.matched.length > 0, `${JSON.stringify(hd)} _rsc=${q}`).toBe(want)
              }
              checked++
            }
      expect(checked).toBe(480)
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  })

  it('a payload is stored under its own key — its `_rsc`, the language, `__r=1` — and the next tap HITs it without the origin', async () => {
    const miss = await rscCall('/c/rentals', NAV, { 'accept-language': 'vi' })
    expect(miss.headers.get('x-eno-cache')).toBe('MISS')
    expect(await miss.text()).toBe(PAYLOAD)
    expect([...h.store.keys()]).toEqual([`https://eno.vn/c/rentals?_rsc=${await nextRsc(NAV)}&__k=vi&__r=1`])
    const hit = await rscCall('/c/rentals', NAV, { 'accept-language': 'vi' })
    expect(hit.headers.get('x-eno-cache')).toBe('HIT')
    expect(await hit.text()).toBe(PAYLOAD)
    expect(h.origin).toHaveLength(1)
    // A click id does not split it either; `_rsc` and the rest of the query stay in the key.
    expect((await rscCall('/c/rentals?fbclid=IwAR1&utm_source=zalo', NAV, { 'accept-language': 'vi' })).headers.get('x-eno-cache')).toBe('HIT')
    expect((await rscCall('/c/rentals?q=studio', NAV, { 'accept-language': 'vi' })).headers.get('x-eno-cache')).toBe('MISS')
  })

  it('⛔ the payload never answers the page, nor the page the payload — the same URL holds two entries', async () => {
    const url = `/c/rentals?_rsc=${await nextRsc(NAV)}`
    await call(url, NAV)
    const doc = await call(url)
    expect(doc.headers.get('x-eno-cache')).toBe('MISS')
    expect(doc.headers.get('content-type')).toContain('text/html')
    expect(h.store.size).toBe(2)
    const again = await call(url, NAV)
    expect(again.headers.get('x-eno-cache')).toBe('HIT')
    expect(again.headers.get('content-type')).toBe('text/x-component')
    const docAgain = await call(url)
    expect(docAgain.headers.get('x-eno-cache')).toBe('HIT')
    expect(docAgain.headers.get('content-type')).toContain('text/html')
  })

  it('a payload goes out `private, no-cache` — never the origin\'s stale-while-revalidate — with the origin\'s Vary and Next\'s own headers', async () => {
    const miss = await rscCall('/c/rentals', TREE_PREFETCH)
    const hit = await rscCall('/c/rentals', TREE_PREFETCH)
    for (const r of [miss, hit]) {
      expect(r.headers.get('content-type')).toBe('text/x-component')
      expect(r.headers.get('cache-control')).toBe('private, no-cache')
      expect(r.headers.get('vary')).toBe(ORIGIN_VARY)
      expect(r.headers.get('x-nextjs-stale-time')).toBe('300')
      expect(r.headers.get('x-nextjs-deployment-id')).toBe('build-1')
      for (const ours of ['x-eno-vary', 'cache-tag', 'x-middleware-rewrite']) expect(r.headers.get(ours), ours).toBeNull()
    }
    const stored = [...h.store.values()][0]
    expect(stored.headers.get('vary')).toBeNull() // the Cache API would never match it…
    expect(stored.headers.get('x-eno-vary')).toBe(ORIGIN_VARY) // …so it rides beside the copy
    expect(stored.headers.get('cache-tag')).toBe('eno-html') // the deploy's purge evicts payloads too
    expect(stored.headers.get('cache-control')).toBe('public, s-maxage=300') // kept no longer than it may be served
    expect(stored.headers.get('x-middleware-rewrite')).toBeNull() // the filler's query is not replayed
  })

  it('a DOCUMENT keeps the app\'s freshness window, no Vary and the stale window — and no longer replays the filler\'s query', async () => {
    h.respond = () => ({ headers: { vary: 'rsc, Accept-Encoding', 'x-middleware-rewrite': '/en/terms?fbclid=VISITOR_A' } })
    await call('/terms?fbclid=VISITOR_A')
    const r = await call('/terms')
    expect(r.headers.get('x-eno-cache')).toBe('HIT')
    expect(r.headers.get('cache-control')).toBe('public, max-age=300, s-maxage=300')
    expect(r.headers.get('vary')).toBeNull()
    expect(r.headers.get('x-middleware-rewrite')).toBeNull()
    const stored = [...h.store.values()][0]
    expect(stored.headers.get('cache-control')).toBe('public, s-maxage=21600')
    expect(stored.headers.get('x-eno-vary')).toBeNull()
  })

  it('an answer that is not a payload is never stored as one — HTML to an RSC request, a payload to a page request, a 307', async () => {
    h.respond = () => ({})
    expect((await rscCall('/c/rentals', NAV)).headers.get('server-timing')).toContain('ecache;desc="DYN"')
    h.respond = () => ({ html: PAYLOAD, headers: { 'content-type': 'text/x-component' } })
    await call('/c/rentals')
    h.respond = () => ({ status: 307, html: '', headers: { location: '/c/rentals?_rsc=other' } })
    expect((await rscCall('/c/rentals', NAV)).status).toBe(307)
    expect(h.store.size).toBe(0)
  })

  it('a payload in the wrong language, or one that sets a cookie, is never stored — the document\'s guards hold for payloads', async () => {
    h.respond = withHeaders({ 'content-language': 'vi' })
    expect((await rscCall('/c/rentals', NAV, { 'accept-language': 'en' })).headers.get('server-timing')).toContain('ecache;desc="DYN"')
    h.respond = withHeaders({ 'set-cookie': 'visitor=1; Path=/' })
    expect((await rscCall('/c/rentals', NAV)).headers.get('server-timing')).toContain('ecache;desc="DYN"')
    expect(h.store.size).toBe(0)
  })

  it('the pinned home page keys its payload `en` whatever the browser says — the language the origin renders there', async () => {
    h.respond = withHeaders({ 'content-language': 'en' })
    for (const hd of [{ 'accept-language': 'vi' }, { cookie: 'lang=vi' }] as Record<string, string>[]) await rscCall('/', NAV, hd)
    expect([...h.store.keys()]).toEqual([`https://eno.vn/?_rsc=${await nextRsc(NAV)}&__k=en&__r=1`])
    expect(h.origin).toHaveLength(1)
  })

  it('anything else carrying `rsc` is passed through untouched — a refresh, a segment or full prefetch, an `rsc` that is not "1", an `_rsc` that does not check out', async () => {
    const v = await nextRsc(NAV)
    const legacy = computeLegacyCacheBustingSearchParam(...baseServer(NAV))
    expect(legacy).not.toBe(v)
    const REFRESH = { rsc: '1', 'next-router-state-tree': TREE } // router.refresh(): no next-url (measured)
    const SEGMENT = { ...TREE_PREFETCH, 'next-router-segment-prefetch': '/$d$lang/!KGhvbWUp/__PAGE__' }
    const FULL = { rsc: '1', 'next-router-prefetch': '1', 'next-url': '/en' }
    const NOT_A_PATH = { ...NAV, 'next-url': '0' }
    const cases: [string, string, Record<string, string>][] = [
      ['missing', '/c/rentals', NAV],
      ['wrong', `/c/rentals?_rsc=${v.replace(/^./, (c) => (c === 'A' ? 'B' : 'A'))}`, NAV],
      ['legacy', `/c/rentals?_rsc=${legacy}`, NAV],
      ['another request\'s', `/c/rentals?_rsc=${await nextRsc(TREE_PREFETCH)}`, NAV],
      ['empty', '/c/rentals?_rsc=', NAV],
      ['a refresh', `/c/rentals?_rsc=${await nextRsc(REFRESH)}`, REFRESH],
      ['a next-url that is not a path', `/c/rentals?_rsc=${await nextRsc(NOT_A_PATH)}`, NOT_A_PATH],
      ['a segment prefetch', `/?_rsc=${await nextRsc(SEGMENT)}`, SEGMENT],
      ['a full prefetch', `/c/rentals?_rsc=${await nextRsc(FULL)}`, FULL],
      ['rsc: 0', `/c/rentals?_rsc=${v}`, { ...NAV, rsc: '0' }],
      ['rsc: true', `/c/rentals?_rsc=${v}`, { ...NAV, rsc: 'true' }],
      ['two rsc lines', `/c/rentals?_rsc=${v}`, { ...NAV, rsc: '1, 1' }],
    ]
    for (const [label, path, hd] of cases) {
      h.matched = []; h.origin = []
      const r = await call(path, hd)
      expect(h.matched, label).toEqual([])
      expect(r.headers.get('server-timing'), label).toBeNull()
      expect(h.origin.map((q) => q.url), label).toEqual([`https://eno.vn${path}`])
    }
    expect(h.store.size).toBe(0)
  })

  it('⛔ a payload past FRESH_TTL is never served — the origin answers, the copy is replaced, nothing is refreshed behind the reader', async () => {
    await rscCall('/c/rentals', NAV)
    const key = [...h.store.keys()][0]
    age(key, 301_000)
    h.origin = []; h.waits = []
    h.respond = withHeaders({}, '0:{"b":"build-1","f":["new"]}\n')
    const r = await rscCall('/c/rentals', NAV)
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    expect(await r.text()).toContain('"new"')
    expect(h.origin).toHaveLength(1)
    await Promise.all(h.waits)
    expect(h.origin).toHaveLength(1) // the reader's own fetch, and no refresh behind it
    expect(Number(h.store.get(key)!.headers.get('x-eno-stored'))).toBeGreaterThan(Date.now() - 60_000)
    // A signed-in reader is passed through instead, like any signed-in MISS: not the old copy, and nothing stored.
    age(key, 301_000)
    const pass = await rscCall('/c/rentals', NAV, { cookie: AUTH })
    expect(pass.headers.get('server-timing')).toContain('ecache;desc="PASS"')
    expect(Number(h.store.get(key)!.headers.get('x-eno-stored'))).toBeLessThan(Date.now() - 300_000)
  })

  it('⛔ nothing a reader sends reaches a stored payload — the review\'s eviction levers pass through and the copy stays', async () => {
    await rscCall('/c/rentals', NAV)
    const key = [...h.store.keys()][0]
    age(key, 301_000)
    const v = await nextRsc(NAV)
    for (const hd of [{ ...NAV, rsc: '0' }, { ...NAV, 'next-router-segment-prefetch': '0' }, { ...NAV, 'next-router-segment-prefetch': '' }]) {
      h.matched = []
      await call(`/c/rentals?_rsc=${v}`, hd)
      expect(h.matched, JSON.stringify(hd)).toEqual([])
    }
    await Promise.all(h.waits)
    expect(h.store.has(key)).toBe(true)
  })

  it('a STALE document refreshes without the reader\'s router headers — sent with a page request, they cannot turn the refresh into a payload and evict the page', async () => {
    h.respond = (req) => (req.headers.get('next-router-segment-prefetch') ? { html: PAYLOAD, headers: { 'content-type': 'text/x-component' } } : {})
    await call('/c/rentals')
    const key = [...h.store.keys()][0]
    age(key, 3_600_000)
    h.origin = []
    const r = await call('/c/rentals', { 'next-router-prefetch': '1', 'next-router-segment-prefetch': '/_tree', 'next-url': '/en', 'next-router-state-tree': TREE })
    expect(r.headers.get('x-eno-cache')).toBe('STALE')
    await Promise.all(h.waits)
    for (const name of ['rsc', 'next-router-prefetch', 'next-router-segment-prefetch', 'next-router-state-tree', 'next-url'])
      expect(h.origin[0].headers.get(name), name).toBeNull()
    const fresh = h.store.get(key)!
    expect(fresh.headers.get('content-type')).toContain('text/html')
    expect(Number(fresh.headers.get('x-eno-stored'))).toBeGreaterThan(Date.now() - 60_000)
  })

  it('signed in: a payload HIT is served, a MISS is PASS and never stored', async () => {
    const pass = await rscCall('/c/rentals', NAV, { cookie: AUTH })
    expect(pass.headers.get('server-timing')).toContain('ecache;desc="PASS"')
    expect(h.origin[0].headers.get('cookie')).toBe(AUTH)
    expect(h.store.size).toBe(0)
    await rscCall('/c/rentals', NAV)
    const hit = await rscCall('/c/rentals', NAV, { cookie: AUTH })
    expect(hit.headers.get('x-eno-cache')).toBe('HIT')
    expect(h.origin).toHaveLength(2)
  })

  it('fails open for a checked payload read like a page; an unchecked one never gets that far', async () => {
    const pass = vi.fn()
    const failOpen = { waitUntil: ctx.waitUntil, passThroughOnException: pass }
    await worker.fetch(new Request(`https://eno.vn/c/rentals?_rsc=${await nextRsc(NAV)}`, { headers: NAV }), {}, failOpen)
    expect(pass).toHaveBeenCalledTimes(1)
    await worker.fetch(new Request('https://eno.vn/c/rentals?_rsc=nope', { headers: NAV }), {}, failOpen)
    expect(pass).toHaveBeenCalledTimes(1)
  })
})

/**
 * ⛔ THE PAGE'S CHUNKS START AT THE FIRST PAINT (2026-11-04). The markup below is React's own shape, copied from a production
 * build; e2e/ci/crawler-html.spec.ts runs a real build through the same path in a browser, so a Next.js upgrade fails there.
 */
describe('edge Worker — chunks start at the first paint', () => {
  const BOOT_TAG = '<script src="/_next/static/chunks/boot.js" id="_R_" async=""></script>'
  const HINT = '<link rel="preload" as="script" fetchPriority="low" href="/_next/static/chunks/boot.js"/>'
  const CHUNK_A = '<script src="/_next/static/chunks/a.js" async=""></script>'
  const CHUNK_B = '<script src="/_next/static/chunks/b.js" async=""></script>'
  const POLYFILL = '<script src="/_next/static/chunks/poly.js" noModule=""></script>'
  const BODY = `</head><body><h1>Nhà cho thuê – ₫</h1><main>${'<p>card</p>'.repeat(50)}</main>${BOOT_TAG}<script>self.__next_f.push([1,"đ"])</script></body></html>`
  const page = (head = `${HINT}${CHUNK_A}${POLYFILL}${CHUNK_B}<title>Thuê nhà</title>`) => `<!DOCTYPE html><html lang="en"><head>${head}${BODY}`
  const loaderOf = (html: string) => /<script>(\(function\(s,d\).*?)<\/script><\/head>/.exec(html)?.[1]
  const srcsOf = (loader: string) => JSON.parse(/\}\)\((\[.*\]),0\)$/.exec(loader)![1]) as string[]
  const inPieces = (html: string, size: number) => {
    const bytes = new TextEncoder().encode(html)
    return new ReadableStream<Uint8Array>({
      start(c) {
        for (let i = 0; i < bytes.length; i += size) c.enqueue(bytes.slice(i, i + size))
        c.close()
      },
    })
  }

  it('takes the chunks out of the head, for the reader and the stored copy', async () => {
    h.respond = () => ({ html: page() })
    const html = await (await call(ADAPTIVE)).text()
    await Promise.all(h.waits)
    expect(html).not.toContain(CHUNK_A)
    expect(html).not.toContain(CHUNK_B)
    expect(srcsOf(loaderOf(html)!)).toEqual(['/_next/static/chunks/a.js', '/_next/static/chunks/b.js'])
    const again = await call(ADAPTIVE)
    expect(again.headers.get('x-eno-cache')).toBe('HIT')
    expect(await again.text()).toBe(html)
  })

  it('never moves the bootstrap: its place is the promise that the shell is parsed before hydration starts', async () => {
    h.respond = () => ({ html: page() })
    const html = await (await call(ADAPTIVE)).text()
    expect(html.indexOf(BOOT_TAG)).toBeGreaterThan(html.indexOf('</main>'))
    expect(srcsOf(loaderOf(html)!)).not.toContain('/_next/static/chunks/boot.js')
  })

  it('changes nothing else, byte for byte', async () => {
    h.respond = () => ({ html: page() })
    const html = await (await call(ADAPTIVE)).text()
    const loader = `<script>${loaderOf(html)}</script>`
    expect(html).toBe(page().replace(CHUNK_A, '').replace(CHUNK_B, '').replace('</head>', `${loader}</head>`))
    expect(html).toContain(POLYFILL)
    expect(html).toContain(HINT)
  })

  it('gives the same bytes however the origin cuts them, one byte at a time included', async () => {
    h.respond = () => ({ html: page() })
    const whole = await (await call(ADAPTIVE)).text()
    await Promise.all(h.waits)
    for (const size of [1, 2, 7, 64, 1024]) {
      h.store = new Map()
      h.respond = () => ({ html: inPieces(page(), size) })
      expect(await (await call(ADAPTIVE)).text(), `pieces of ${size}`).toBe(whole)
      await Promise.all(h.waits)
    }
  })

  it('leaves a document it does not recognise exactly as it came', async () => {
    const cases: Record<string, string> = {
      'no chunks in the head': page(`${HINT}<title>x</title>`),
      'chunks in another shape': page(`${HINT}<script async src="/_next/static/chunks/a.js"></script>`),
      'somebody else\'s script': page('<script src="https://example.com/x.js" async=""></script>'),
      'no head at all': '<html><body>x</body></html>',
      empty: '',
    }
    for (const [name, html] of Object.entries(cases)) {
      h.store = new Map()
      h.respond = () => ({ html })
      expect(await (await call(ADAPTIVE)).text(), name).toBe(html)
      await Promise.all(h.waits)
    }
  })

  it('passes on a head that runs past the limit unchanged, however it arrives', async () => {
    const html = `<html><head>${CHUNK_A}${'<meta name="x"/>'.repeat(5000)}</head><body>x</body></html>`
    for (const body of [inPieces(html, 1024), html]) {
      h.store = new Map()
      h.respond = () => ({ html: body })
      expect(await (await call(ADAPTIVE)).text()).toBe(html)
      await Promise.all(h.waits)
    }
  })

  it('leaves the document alone when the text </head><body sits inside an inline script', async () => {
    const html = page(`${CHUNK_A}<script>var a="</head><body";</script>`)
    h.respond = () => ({ html })
    expect(await (await call(ADAPTIVE)).text()).toBe(html)
  })

  it('is not fooled by the text </head> inside an inline script', async () => {
    const inline = '<script>var a="</head>";</script>'
    h.respond = () => ({ html: page(`${inline}${CHUNK_A}`) })
    const html = await (await call(ADAPTIVE)).text()
    expect(html).toContain(inline)
    expect(html).not.toContain(CHUNK_A)
    expect(srcsOf(loaderOf(html)!)).toEqual(['/_next/static/chunks/a.js'])
  })

  describe('when the origin connection fails', () => {
    const bytes = new TextEncoder().encode(page())
    const breaksAfter = (n: number) => {
      let sent = false
      return new ReadableStream<Uint8Array>({
        pull(c) {
          if (sent) return c.error(new Error('connection reset'))
          sent = true
          c.enqueue(bytes.slice(0, n))
        },
      })
    }
    const within = <T,>(p: Promise<T>) => Promise.race([p, new Promise<never>((_, no) => setTimeout(() => no(new Error('HUNG')), 1000))])

    for (const [where, n] of [['inside the head', 40], ['after the head', bytes.length - 40]] as const) {
      it(`${where}: the reader gets a failed body, not a wait, and nothing is stored`, async () => {
        // The real cache.put() reads the whole body before it stores anything.
        vi.stubGlobal('caches', {
          default: {
            match: async () => undefined,
            delete: async () => false,
            put: async (req: Request, res: Response) => { const body = await res.text(); h.store.set(req.url, new Response(body, res)) },
          },
        })
        h.respond = () => ({ html: breaksAfter(n) })
        const r = await call(ADAPTIVE)
        await expect(within(r.text())).rejects.toThrow('connection reset')
        const settled = await within(Promise.allSettled(h.waits))
        expect(settled.length).toBeGreaterThan(0)
        expect(h.store.size).toBe(0)
      })
    }
  })

  it('drops the origin length, which no longer describes the body', async () => {
    h.respond = () => ({ html: page(), headers: { 'content-length': String(new TextEncoder().encode(page()).length) } })
    const r = await call(ADAPTIVE)
    expect(r.headers.get('content-length')).toBeNull()
    await r.text()
  })

  it('never touches a path the Worker hands back, or a page the origin will not share', async () => {
    const html = page()
    h.respond = () => ({ html })
    expect(await (await call('/listings/x1')).text()).toBe(html)
    h.respond = () => ({ html, headers: { 'cache-control': 'private, no-store' } })
    expect(await (await call(ADAPTIVE)).text()).toBe(html)
  })

  describe('the loader', () => {
    type Tag = { src: string; async: boolean }
    type Img = { complete: boolean; top: number; left: number; width?: number; lazy?: boolean; on: Record<string, () => void> }
    type Hooks = { paint?: (l: { getEntries: () => unknown[] }) => void; ready?: () => void; timers: Array<[() => void, number]>; frames: Array<() => void>; added: string[]; tags: Tag[]; imgs: Img[] }
    const A = ['/_next/static/chunks/a.js', '/_next/static/chunks/b.js']
    // An <img> at `top` px (the phone viewport is 412 × 800); `complete` = already loaded; `left` for a rail's cards.
    const img = (top: number, complete = false, width = 100, left = 10): Img => ({ complete, top, left, width, on: {} })
    const run = async (opts: { present?: string[]; noObserver?: boolean; visibility?: 'visible' | 'hidden'; entryTypes?: string[] | null; images?: Img[]; width?: number } = {}) => {
      const hooks: Hooks = { timers: [], added: [], tags: [], frames: [], imgs: opts.images ?? [] }
      const present = new Set(opts.present ?? [])
      const document = {
        querySelector: (sel: string) => (present.has(/src="([^"]+)"/.exec(sel)![1]) ? {} : null),
        createElement: () => ({ src: '', async: false }),
        head: { appendChild: (e: Tag) => { hooks.added.push(e.src); hooks.tags.push(e); present.add(e.src) } },
        addEventListener: (_: string, f: () => void) => { hooks.ready = f },
        visibilityState: opts.visibility,
        images: hooks.imgs.map((i) => ({
          get complete() { return i.complete },
          loading: i.lazy ? 'lazy' : 'auto',
          getBoundingClientRect: () => ({ top: i.top, bottom: i.top + 100, left: i.left, right: i.left + (i.width ?? 0), width: i.width }),
          addEventListener: (type: string, f: () => void) => { i.on[type] = f },
        })),
      }
      class Observer {
        // A modern browser lists `paint` unless a test says otherwise; `null` = no list at all (pre-2019 engines).
        static supportedEntryTypes = opts.entryTypes === null ? undefined : (opts.entryTypes ?? ['paint'])
        constructor(f: Hooks['paint']) {
          if (opts.noObserver) throw new Error('unsupported')
          hooks.paint = f
        }
        observe() {}
      }
      h.respond = () => ({ html: page() })
      h.store = new Map()
      const code = loaderOf(await (await call(ADAPTIVE)).text())!
      const width = opts.width ?? 412
      // The page's own breakpoint query (40rem at the default 16 px).
      const matchMedia = (q: string) => ({ matches: q === '(min-width: 40rem)' && width >= 640 })
      new Function('document', 'PerformanceObserver', 'setTimeout', 'requestAnimationFrame', 'innerHeight', 'innerWidth', 'matchMedia', code)(document, Observer, (f: () => void, ms: number) => { hooks.timers.push([f, ms]) }, (f: () => void) => { hooks.frames.push(f) }, 800, width, matchMedia)
      return hooks
    }
    /** The frame the loader asked for, then the task it queued after it. */
    const nextFrame = (hooks: Hooks) => {
      hooks.frames.shift()!()
      const [f, ms] = hooks.timers.at(-1)!
      expect(ms).toBe(0)
      f()
    }
    const painted = (hooks: Hooks) => hooks.paint!({ getEntries: () => [{}] })

    // ⛔ owner "try it" (2026-12-01): no phone paint hold, so a phone paints its header before its LCP photo. Chunks started at that
    // first paint were done before the photo and Lighthouse charged them to it. Now: first paint AND DOMContentLoaded, then every
    // <img> in view in, then the next frame.
    it('a visible tab: first paint AND DOMContentLoaded, then the photos in view, then the next frame — each chunk once, async', async () => {
      const inView = img(120), below = img(2400), loaded = img(300, true), hidden = img(200, false, 0), railPastEdge = img(120, false, 180, 420)
      const lazyInView = { ...img(150), lazy: true }
      const hooks = await run({ visibility: 'visible', images: [inView, below, loaded, hidden, railPastEdge, lazyInView] })
      painted(hooks)
      expect([hooks.added, hooks.frames.length]).toEqual([[], 0]) // the first screen may not be parsed yet
      hooks.ready!()
      expect([hooks.added, hooks.frames.length]).toEqual([[], 0]) // the photo in view is still loading
      expect(Object.keys(below.on)).toEqual([]) // not waited on: below the fold
      expect(Object.keys(hidden.on)).toEqual([]) // not waited on: no box (display:none)
      expect(Object.keys(railPastEdge.on)).toEqual([]) // not waited on: past the right edge
      expect(Object.keys(lazyInView.on)).toEqual([]) // not waited on: lazy (clipped, it may never load)
      inView.on.load()
      expect(hooks.added).toEqual([])
      nextFrame(hooks)
      expect(hooks.added).toEqual(A)
      expect(hooks.tags.every((t) => t.async)).toBe(true)
      painted(hooks)
      hooks.timers.forEach(([f]) => f())
      expect(hooks.added).toEqual(A)
    })

    it('DOMContentLoaded before the paint waits for the paint; a photo that fails counts as in', async () => {
      const a = img(10), b = img(500)
      const hooks = await run({ visibility: 'visible', images: [a, b] })
      hooks.ready!()
      expect(Object.keys(a.on)).toEqual([])
      painted(hooks)
      a.on.load()
      b.on.error()
      nextFrame(hooks)
      expect(hooks.added).toEqual(A)
    })

    it('no photo in view: the next frame after the paint and DOMContentLoaded', async () => {
      const hooks = await run({ visibility: 'visible', images: [img(1500)] })
      painted(hooks)
      hooks.ready!()
      nextFrame(hooks)
      expect(hooks.added).toEqual(A)
    })

    it('from 640 px: the next frame after the first paint — no DOMContentLoaded, no photos (the desktop keeps its #results hold)', async () => {
      const p = img(100)
      const hooks = await run({ visibility: 'visible', images: [p], width: 1350 })
      painted(hooks)
      expect(Object.keys(p.on)).toEqual([])
      nextFrame(hooks)
      expect(hooks.added).toEqual(A)
      hooks.ready!()
      expect(hooks.frames).toEqual([])
    })

    it('a HIDDEN tab (background, prerender) starts at DOMContentLoaded, waiting for no frame and no photo', async () => {
      const hooks = await run({ visibility: 'hidden', images: [img(10)] })
      hooks.ready!()
      expect(hooks.frames).toEqual([])
      hooks.timers.at(-1)![0]()
      expect(hooks.added).toEqual(A)
    })

    it('a browser without paint entries (no list, or no `paint` in it) counts DOMContentLoaded as painted', async () => {
      for (const entryTypes of [null, ['navigation', 'resource']]) {
        const p = img(50)
        const hooks = await run({ visibility: 'visible', entryTypes, images: [p] })
        expect(hooks.paint).toBeUndefined()
        hooks.ready!()
        p.on.load()
        nextFrame(hooks)
        expect(hooks.added).toEqual(A)
      }
    })

    it('a document that stalls still starts, on the 2.5 s timer — photos or not', async () => {
      const hooks = await run({ visibility: 'visible', images: [img(10)] })
      expect(hooks.timers.map(([, ms]) => ms)).toEqual([2500])
      painted(hooks)
      hooks.ready!()
      hooks.timers[0][0]()
      expect(hooks.added).toEqual(A)
    })

    it('a browser without the observer starts at once', async () => {
      expect((await run({ noObserver: true })).added).toEqual(A)
    })

    it('never adds a chunk the bootstrap has already asked for', async () => {
      const hooks = await run({ present: [A[0]] })
      hooks.timers[0][0]()
      expect(hooks.added).toEqual([A[1]])
    })
  })
})

/**
 * ora AGENT-TRAFFIC REPORT — minimal, no personal data (owner, 2026-11-15). Pinned: off without the key; only a public page
 * load by a signed-out reader reports; the event carries exactly the listed fields; the reader's response is untouched;
 * /__ora/status answers the installation check.
 */
describe('edge Worker — ora report (minimal)', () => {
  const ENV = { ORA_INGEST_KEY: 'k-test', ORA_DOMAIN_ID: 'dom-1' }
  const callEnv = (path: string, headers: Record<string, string> = {}, env: Record<string, string> = ENV) =>
    worker.fetch(new Request(`https://eno.vn${path}`, { headers }), env, ctx) as Promise<Response>
  const ingests = () => h.origin.filter((r) => r.url.startsWith('https://ingest.ora.ai/'))
  const drain = async () => { await vi.advanceTimersByTimeAsync(4_000); await Promise.all(h.waits) }
  /** Every event sent, in order — one ingest request per counted page view. */
  const sentEvents = async () => Promise.all(ingests().map(async (r) => JSON.parse((await r.clone().text()).trim())))

  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    // The shared stub expects a Request; the reporter calls fetch(url, init) — normalise both, and answer ingest with 202.
    vi.stubGlobal('fetch', async (input: Request | string, init?: RequestInit) => {
      const req = typeof input === 'string' ? new Request(input, init) : input
      h.origin.push(req)
      if (req.url.startsWith('https://ingest.ora.ai/')) return new Response(null, { status: 202 })
      const variant = langVariantFor(new RequestCookies(req.headers).get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
      return originResponse(await h.respond(req), variant)
    })
  })
  afterEach(async () => { await drain(); vi.useRealTimers() })

  it('/__ora/status answers ora\'s installation check, with or without the key — and never reaches the origin', async () => {
    const on = await (await callEnv('/__ora/status')).json()
    expect(on).toEqual({ reporting: true, domainId: 'dom-1' })
    const off = await (await callEnv('/__ora/status', {}, {})).json()
    expect(off).toEqual({ reporting: false, domainId: null })
    expect(h.origin).toHaveLength(0)
  })

  it('without the key nothing is reported', async () => {
    await callEnv('/', {}, { ORA_DOMAIN_ID: 'dom-1' })
    await drain()
    expect(ingests()).toHaveLength(0)
  })

  it('a signed-out page load of a public page reports EXACTLY the listed fields — no query, no IP, no cookie, no visitor id', async () => {
    const res = await callEnv('/c/rentals?utm_source=chatgpt.com&q=secret', {
      'user-agent': 'GPTBot/1.2', referer: 'https://chatgpt.com/c/abc?x=1', 'cf-ipcountry': 'VN', 'cf-connecting-ip': '203.0.113.9',
      'sec-fetch-dest': 'document', cookie: 'lang=en',
    })
    expect(res.status).toBe(200)
    await drain()
    expect(ingests()).toHaveLength(1)
    const req = ingests()[0]
    expect(req.method).toBe('POST')
    expect(req.headers.get('authorization')).toBe('Bearer k-test')
    const event = JSON.parse((await req.text()).trim())
    expect(Object.keys(event).sort()).toEqual(['cc', 'durMs', 'host', 'id', 'method', 'path', 'referer', 'status', 'ts', 'ua'])
    expect(event).toMatchObject({ host: 'eno.vn', path: '/c/*', method: 'GET', status: 200, ua: 'GPTBot', referer: 'chatgpt.com', cc: 'VN' })
    expect(JSON.stringify(event)).not.toMatch(/203\.0\.113\.9|secret|utm_source|lang=en/)
  })

  it('reports nothing for a signed-in reader, a private page, an RSC payload, a sub-resource or a prefetch', async () => {
    await callEnv('/', { cookie: 'sb-abc-auth-token=x' })
    await callEnv('/dashboard')
    await callEnv('/', { 'sec-fetch-dest': 'image' })
    await callEnv('/', { 'sec-purpose': 'prefetch' })
    await drain()
    expect(ingests()).toHaveLength(0)
  })

  it('never reports the forum\'s zone, which the same Worker serves', async () => {
    await worker.fetch(new Request('https://www.eno.forum/', { headers: { 'sec-fetch-dest': 'document' } }), ENV, ctx)
    await drain()
    expect(ingests()).toHaveLength(0)
  })

  it('⛔ nothing free-text: a known agent by its NAME only; any other browser — Sec-Fetch headers or not — is "browser"', async () => {
    const nav = { 'sec-fetch-mode': 'navigate', 'sec-fetch-dest': 'document' }
    await callEnv('/', { ...nav, 'user-agent': 'Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 Version/18.1 Safari/605.1.15' })
    await callEnv('/c/jobs', { ...nav, 'user-agent': 'Mozilla/5.0 (Macintosh) Chrome/141.0 Safari/537.36 ChatGPT-Atlas/1.2' })
    // An old iPhone sends no Sec-Fetch headers at all (Safari < 16.4): still only "browser" (commit gate, opus).
    await callEnv('/', { 'user-agent': 'Mozilla/5.0 (iPhone; CPU iPhone OS 15_7 like Mac OS X) Version/15.6 Mobile/15E148 Safari/604.1' })
    await callEnv('/', { 'user-agent': 'Mozilla/5.0 CustomerDevice/alice-123' })
    await callEnv('/', { 'user-agent': 'ChatGPT-alice123/1.0' }) // an identifier riding an agent's name: the name only
    await callEnv('/', { 'user-agent': 'curl/8.4.0' })
    await callEnv('/', { 'user-agent': 'NotGPTBot/1.0' }) // a name inside another word is not that agent
    await callEnv('/', { 'user-agent': 'Mozilla/5.0 Custom/CometaryBrowser' })
    await drain()
    const events = await sentEvents()
    expect(events.map((e) => e.ua)).toEqual(['browser', 'ChatGPT-Atlas', 'browser', 'browser', 'ChatGPT', 'other', 'other', 'browser'])
    for (const e of events) expect(e.ts).toMatch(/:00\.000Z$/)
  })

  it('⛔ the page is a KIND of page from a fixed list, never its address — a redirect, /vi and a 404 included', async () => {
    h.respond = (req) => {
      const p = new URL(req.url).pathname
      if (p.startsWith('/c/nope')) return { status: 404 }
      if (p.endsWith('/')) return { status: 308, headers: { location: p.slice(0, -1) } }
      return {}
    }
    await callEnv('/sellers/nguyen-van-a', { 'user-agent': 'GPTBot/1.0' })
    await callEnv('/vi/sellers/nguyen-van-a', { 'user-agent': 'GPTBot/1.0' })
    await callEnv('/c/alice@example.com/', { 'user-agent': 'GPTBot/1.0' }) // a redirect (308)
    await callEnv('/c/nope-alice@example.com', { 'user-agent': 'GPTBot/1.0' })
    await callEnv('/c/rentals', { 'user-agent': 'GPTBot/1.0' })
    await callEnv('/vi', { 'user-agent': 'GPTBot/1.0' })
    await callEnv('/privacy', { 'user-agent': 'GPTBot/1.0' })
    await drain()
    expect((await sentEvents()).map((e) => e.path)).toEqual(['/sellers/*', '/vi/sellers/*', '/c/*', '(none)', '/c/*', '/vi', '/privacy'])
  })

  it('the country is Cloudflare\'s two-character code or nothing', async () => {
    await callEnv('/', { 'user-agent': 'GPTBot/1.0', 'cf-ipcountry': 'alice@example.com' })
    await drain()
    expect((await sentEvents())[0].cc).toBeUndefined()
  })

  it('the referring site is a known AI or search site by name, otherwise "other" — never a subdomain, an IP or localhost', async () => {
    await callEnv('/', { 'user-agent': 'GPTBot/1.0', referer: 'https://www.google.com/search?q=x' })
    await callEnv('/', { 'user-agent': 'GPTBot/1.0', referer: 'https://alice123.customer.example/p' })
    await callEnv('/', { 'user-agent': 'GPTBot/1.0', referer: 'http://198.51.100.7/x' })
    await callEnv('/', { 'user-agent': 'GPTBot/1.0' })
    await drain()
    const events = await sentEvents()
    expect(events.map((e) => e.referer)).toEqual(['google.com', 'other', 'other', undefined])
  })

  it('/__ora/status answers on eno.vn only — the forum\'s zone passes through', async () => {
    const res = await worker.fetch(new Request('https://www.eno.forum/__ora/status'), ENV, ctx)
    expect(res.headers.get('content-type')).not.toBe('application/json')
  })

  it('⛔ an ingest that fails never touches the page; it is retried once after 3 s, then given up — no shared state', async () => {
    const answers = [503, 0, 202, 202] // 0 = the network fails
    vi.stubGlobal('fetch', async (input: Request | string, init?: RequestInit) => {
      const req = typeof input === 'string' ? new Request(input, init) : input
      h.origin.push(req)
      if (req.url.startsWith('https://ingest.ora.ai/')) {
        const code = answers.shift() ?? 202
        if (code === 0) throw new TypeError('network down')
        return new Response(null, { status: code })
      }
      return originResponse(await h.respond(req), 'en')
    })
    const res = await callEnv('/privacy')
    expect(res.status).toBe(200)
    expect(await res.text()).toContain('<html')
    await drain()
    expect(ingests()).toHaveLength(2) // the send (503) and its one retry (network down): that view is not counted
    await callEnv('/terms') // the next view is its own send, untouched by the last one's failure
    await drain()
    expect(ingests()).toHaveLength(3)
    expect((await sentEvents())[2].path).toBe('/terms')
  })
})

/**
 * ⛔ THE SHARED TIER (speed loop round 3, 2026-12-21 — the Worker's header). `caches.default` is one data centre's; on an
 * anonymous document MISS the Worker also asks the zone cache through fetch() (Tiered Cache) at the key's URL + `__t=1`, and
 * serves whichever of tier and origin is first AND usable. Pinned here: it is off without the exact binding; it never touches
 * signed-in readers, RSC or the forum; the tier request carries the variant and no session; a tier copy is served only as a
 * HIT, inside SWR_TTL, storable for the key; the origin's answer behind a tier serve refreshes this data centre; a gone page
 * leaves a GONE MARK that stops the next reader here from being handed the tier's old copy; no key collides with another.
 * The stub below is Cloudflare's behaviour as documented (cacheTtlByStatus keeps a 200; a HIT says cf-cache-status + Age) —
 * the live check after the owner's deploy is rum_daily state TIER (see the header).
 */
describe('edge Worker — the shared tier (speed loop round 3)', () => {
  const ON = { EDGE_TIER: 'on' }
  type TierEntry = { body: string; headers: Record<string, string>; age?: string; status?: string }
  const T = {
    calls: [] as { url: string; headers: Headers; cf: unknown }[],
    store: new Map<string, TierEntry>(),
    delay: 0,
    originDelay: 30,
    throws: false,
    drained: false,
    cancelled: false,
  }
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))
  // A tier request is the one the Worker sends WITH `cf` cache settings; a reader's own `?__t=1` is just a query.
  const isTier = (init?: { cf?: unknown }) => init?.cf !== undefined
  /** Every waitUntil, including those started by other waitUntils, has settled. */
  const settle = async () => {
    for (let n = -1; n !== h.waits.length; ) {
      n = h.waits.length
      await Promise.allSettled(h.waits)
    }
  }
  const callT = (path: string, headers: Record<string, string> = {}, env: Record<string, string> = ON, host = 'eno.vn') =>
    worker.fetch(new Request(`https://${host}${path}`, { headers }), env, ctx) as Promise<Response>
  const vi_ = { 'content-type': 'text/html; charset=utf-8', 'content-language': 'vi', 'cache-control': 's-maxage=21600' }
  const tierCopy = (over: Partial<TierEntry> = {}): TierEntry => ({ body: '<html lang="vi">TIER COPY</html>', headers: { ...vi_ }, age: '120', ...over })

  beforeEach(() => {
    T.calls = []; T.store = new Map(); T.delay = 0; T.originDelay = 30; T.throws = false; T.drained = false; T.cancelled = false
    vi.stubGlobal('fetch', async (input: Request | string, init?: { cf?: unknown }) => {
      const req = typeof input === 'string' ? new Request(input) : input
      if (isTier(init)) {
        T.calls.push({ url: req.url, headers: req.headers, cf: init?.cf })
        if (T.throws) throw new TypeError('tier down')
        if (T.delay) await sleep(T.delay)
        const e = T.store.get(req.url)
        if (e) {
          return new Response(e.body, { headers: { ...e.headers, 'cf-cache-status': e.status ?? 'HIT', ...(e.age === undefined ? {} : { age: e.age }) } })
        }
        // A tier MISS goes on to the origin with the TIER's headers, and keeps a 200 (cacheTtlByStatus).
        const variant = langVariantFor(new RequestCookies(req.headers).get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
        const o = originResponse(await h.respond(req), variant)
        const text = await o.text()
        if (o.status === 200) T.store.set(req.url, { body: text, headers: Object.fromEntries(o.headers), age: '0' })
        const bytes = new TextEncoder().encode(text)
        const body = new ReadableStream<Uint8Array>({
          pull(c) { c.enqueue(bytes); c.close(); T.drained = true },
          cancel() { T.cancelled = true },
        })
        return new Response(body, { status: o.status, headers: { ...Object.fromEntries(o.headers), 'cf-cache-status': 'MISS' } })
      }
      h.origin.push(req)
      if (T.originDelay) await sleep(T.originDelay)
      const variant = langVariantFor(new RequestCookies(req.headers).get(LANG_COOKIE)?.value, req.headers.get('accept-language'))
      return originResponse(await h.respond(req), variant)
    })
  })

  it('is OFF without the exact binding: no tier request, the MISS is exactly what it was', async () => {
    for (const env of [{}, { EDGE_TIER: 'yes' }, { EDGE_TIER: 'ON' }, { EDGE_TIER: 'off' }] as Record<string, string>[]) {
      h.store.clear()
      const r = await callT('/terms', { 'accept-language': 'vi' }, env)
      expect(r.headers.get('x-eno-cache'), JSON.stringify(env)).toBe('MISS')
      expect(r.headers.get('x-eno-tier'), JSON.stringify(env)).toBeNull()
    }
    await settle()
    expect(T.calls).toEqual([])
  })

  it('asks the tier at the KEY plus `__t=1`, with the variant pinned, no session, nothing conditional — and the TTL and tag the deploy purge needs', async () => {
    await callT('/c/rentals?q=x&fbclid=IwAR9&utm_source=zalo', {
      'accept-language': 'vi-VN,vi;q=0.9', cookie: 'lang=vi; theme=dark; _ga=GA1.1', 'if-none-match': '"abc"', authorization: 'Basic x',
    })
    await settle()
    expect(T.calls).toHaveLength(1)
    const [t] = T.calls
    expect(t.url).toBe('https://eno.vn/c/rentals?q=x&__k=vi&__t=1')
    expect(t.headers.get('cookie')).toBe('lang=vi')
    expect(t.headers.get('accept-language')).toBe('vi')
    for (const name of ['if-none-match', 'if-modified-since', 'authorization', 'range', 'rsc', 'next-url']) expect(t.headers.get(name), name).toBeNull()
    expect(t.cf).toEqual({
      cacheEverything: true,
      cacheTtlByStatus: { '200': 900, '201-299': -1, '300-399': -1, '400-499': -1, '500-599': -1 },
      cacheTags: ['eno-html'],
    })
    // The reader's own request still reaches the origin whole, as every MISS did.
    expect(h.origin.map((q) => q.url)).toEqual(['https://eno.vn/c/rentals?q=x&fbclid=IwAR9&utm_source=zalo'])
  })

  it('TIER_TTL is 30 min, far under SWR_TTL, and each tier keeps a copy HALF of it — two tiers never pass TIER_TTL (gate 2026-12-21)', async () => {
    const { readFileSync } = await import('node:fs')
    const src = readFileSync(new URL('../../infra/cloudflare/eno-html-edge-cache.js', import.meta.url), 'utf8')
    expect(src).toMatch(/const SWR_TTL = 21600;/)
    expect(src).toMatch(/const TIER_TTL = 1800;/)
    expect(src).toMatch(/"200": TIER_TTL \/ 2,/)
  })

  it('an English reader (any non-vi language) is keyed and asked as English', async () => {
    await callT('/terms', { 'accept-language': 'ko,vi' }) // ko is a live language: the variant is en
    await settle()
    expect(T.calls.at(-1)!.url).toBe('https://eno.vn/terms?__k=en&__t=1')
    expect(T.calls.at(-1)!.headers.get('cookie')).toBe('lang=en')
    expect(T.calls.at(-1)!.headers.get('accept-language')).toBe('en')
  })

  it('the tier answers first: the reader gets its copy at once, marked TIER, with the reader\'s headers — and the origin refreshes this data centre behind it', async () => {
    T.store.set('https://eno.vn/terms?__k=vi&__t=1', tierCopy())
    const r = await callT('/terms', { 'accept-language': 'vi' })
    expect(r.headers.get('x-eno-cache')).toBe('TIER')
    expect(r.headers.get('x-eno-tier')).toBe('hit')
    expect(await r.text()).toBe('<html lang="vi">TIER COPY</html>')
    expect(r.headers.get('server-timing')).toBe('ecache;desc="TIER"') // no origin wait to report
    expect(r.headers.get('cache-control')).toBe('public, max-age=300, s-maxage=300')
    for (const name of ['age', 'cf-cache-status', 'cache-tag', 'cloudflare-cdn-cache-control']) expect(r.headers.get(name), name).toBeNull()
    expect(Number(r.headers.get('x-eno-age'))).toBeGreaterThanOrEqual(120)
    await settle()
    // The origin's answer (the reader's own request) is now this data centre's copy: the next reader HITs it.
    expect(h.origin).toHaveLength(1)
    const next = await callT('/terms', { 'accept-language': 'vi' })
    expect(next.headers.get('x-eno-cache')).toBe('HIT')
    expect(await next.text()).toBe('<html lang="vi">x</html>')
    expect(T.calls).toHaveLength(1)
  })

  it('the origin answers first: the reader gets the origin\'s MISS, as before, and a tier copy that lands later is let go', async () => {
    T.store.set('https://eno.vn/terms?__k=vi&__t=1', tierCopy())
    T.delay = 80
    T.originDelay = 5
    const r = await callT('/terms', { 'accept-language': 'vi' })
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    expect(r.headers.get('x-eno-tier')).toBe('skip')
    expect(await r.text()).toBe('<html lang="vi">x</html>')
    expect(r.headers.get('server-timing')).toMatch(/origin;dur=\d+/)
    await settle()
  })

  it('a tier MISS is read to the end behind the reader, so the tier fill completes; the reader gets the origin\'s answer', async () => {
    T.originDelay = 30
    const r = await callT('/terms', { 'accept-language': 'vi' })
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    expect(r.headers.get('x-eno-tier')).toBe('miss')
    await settle()
    expect(T.drained).toBe(true)
    expect(T.cancelled).toBe(false)
    expect(T.store.has('https://eno.vn/terms?__k=vi&__t=1')).toBe(true)
    // …and a reader in another data centre (an empty cache here) is answered from it.
    h.store.clear()
    const other = await callT('/terms', { 'accept-language': 'vi' })
    expect(other.headers.get('x-eno-cache')).toBe('TIER')
    expect(other.headers.get('x-eno-tier')).toBe('hit')
    await settle()
  })

  it('⛔ a tier copy that would not be allowed into this cache is never served — the reader waits for the origin', async () => {
    const refused: [string, TierEntry, string][] = [
      ['wrong language', tierCopy({ headers: { ...vi_, 'content-language': 'en' } }), 'stale'],
      ['private', tierCopy({ headers: { ...vi_, 'cache-control': 'private, no-store' } }), 'stale'],
      ['no s-maxage', tierCopy({ headers: { ...vi_, 'cache-control': 'public, max-age=60' } }), 'stale'],
      ['not html', tierCopy({ headers: { ...vi_, 'content-type': 'text/x-component' } }), 'stale'],
      ['sets a cookie', tierCopy({ headers: { ...vi_, 'set-cookie': 'a=1; Path=/' } }), 'stale'],
      ['older than TIER_TTL (30 min)', tierCopy({ age: '1801' }), 'stale'],
      ['an unreadable Age', tierCopy({ age: '1e3' }), 'stale'],
      ['served stale by Cloudflare', tierCopy({ status: 'STALE' }), 'stale'],
      ['revalidating', tierCopy({ status: 'UPDATING' }), 'stale'],
      ['expired (went to the origin)', tierCopy({ status: 'EXPIRED' }), 'miss'],
    ]
    for (const [why, entry, state] of refused) {
      h.store.clear()
      T.store.set('https://eno.vn/terms?__k=vi&__t=1', entry)
      const r = await callT('/terms', { 'accept-language': 'vi' })
      expect(r.headers.get('x-eno-cache'), why).toBe('MISS')
      expect(r.headers.get('x-eno-tier'), why).toBe(state)
      expect(await r.text(), why).toBe('<html lang="vi">x</html>')
      await settle()
    }
  })

  it('a tier copy without an Age is served with no age claimed (stamp 0 = stale), bounded by TIER_TTL', async () => {
    T.store.set('https://eno.vn/terms?__k=vi&__t=1', tierCopy({ age: undefined }))
    const r = await callT('/terms', { 'accept-language': 'vi' })
    expect(r.headers.get('x-eno-cache')).toBe('TIER')
    expect(r.headers.get('x-eno-age')).toBeNull()
    await settle()
  })

  it('a tier that throws costs the reader nothing', async () => {
    T.throws = true
    const r = await callT('/terms', { 'accept-language': 'vi' })
    expect(r.status).toBe(200)
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    expect(r.headers.get('x-eno-tier')).toBe('miss')
    await settle()
  })

  it('⛔ never for a signed-in reader, an RSC request, a markdown request or the forum zone', async () => {
    T.store.set('https://eno.vn/terms?__k=vi&__t=1', tierCopy())
    const pass = await callT('/terms', { 'accept-language': 'vi', cookie: 'sb-x-auth-token=abc' })
    expect(pass.headers.get('server-timing')).toContain('ecache;desc="PASS"')
    expect(pass.headers.get('x-eno-tier')).toBeNull()
    await callT('/terms', { 'accept-language': 'vi', rsc: '1' })
    await callT('/terms', { 'accept-language': 'vi', accept: 'text/markdown' })
    const forum = await callT('/', { 'accept-language': 'vi' }, ON, 'www.eno.forum')
    expect(forum.headers.get('x-eno-cache')).toBe('MISS')
    await settle()
    expect(T.calls).toEqual([])
  })

  it('⛔ a GONE page: a reader here may get the tier\'s old copy, the origin\'s 404 behind it marks it gone, and later readers here are not handed it again', async () => {
    T.store.set('https://eno.vn/terms?__k=vi&__t=1', tierCopy())
    h.respond = () => ({ status: 404 })
    const first = await callT('/terms', { 'accept-language': 'vi' })
    expect(first.headers.get('x-eno-cache')).toBe('TIER') // the accepted exposure: until the mark lands, inside TIER_TTL
    await settle()
    expect([...h.store.keys()]).toEqual(['https://eno.vn/terms?__k=vi&__g=1'])
    const second = await callT('/terms', { 'accept-language': 'vi' })
    expect(second.status).toBe(404)
    expect(second.headers.get('x-eno-cache')).toBeNull()
    expect(second.headers.get('x-eno-tier')).toBe('gone')
    expect(T.calls).toHaveLength(1) // the gone mark kept the second reader away from the tier
    await settle()
  })

  it('⛔ the origin says gone FIRST (a near data centre): the mark is still written, so the tier cannot win the next race', async () => {
    T.store.set('https://eno.vn/terms?__k=vi&__t=1', tierCopy())
    T.delay = 80
    T.originDelay = 5
    h.respond = () => ({ status: 410 })
    expect((await callT('/terms', { 'accept-language': 'vi' })).status).toBe(410)
    await settle()
    expect(h.store.has('https://eno.vn/terms?__k=vi&__g=1')).toBe(true)
    T.delay = 0
    T.originDelay = 30
    expect((await callT('/terms', { 'accept-language': 'vi' })).status).toBe(410)
    expect(T.calls).toHaveLength(1)
    await settle()
  })

  it('a page that went private is marked too (it would evict today), and so is a moved one; a 5xx, a 403 or a wrong-language 200 is not', async () => {
    for (const [o, marked] of [
      [{ headers: { 'cache-control': 'private, no-store' } }, true],
      [{ status: 308, headers: { location: '/x' } }, true],
      [{ status: 503 }, false],
      [{ status: 403 }, false],
    ] as [Origin, boolean][]) {
      h.store.clear()
      T.store.clear()
      h.respond = () => o
      await callT('/terms', { 'accept-language': 'vi' })
      await settle()
      expect(h.store.has('https://eno.vn/terms?__k=vi&__g=1'), JSON.stringify(o)).toBe(marked)
    }
    // The origin answering the other language describes the request, not the document: no mark.
    h.store.clear()
    vi.stubGlobal('fetch', async (input: Request | string, init?: { cf?: unknown }) => {
      if (isTier(init)) return new Response('x', { status: 503, headers: { 'cf-cache-status': 'MISS' } })
      return originResponse({}, 'en')
    })
    await callT('/terms', { 'accept-language': 'vi' })
    await settle()
    expect(h.store.has('https://eno.vn/terms?__k=vi&__g=1')).toBe(false)
  })

  it('our warm-up refills the tier behind a HIT and a STALE; a reader does not, and a gone page is never put back', async () => {
    const WARM = { 'accept-language': 'vi', 'user-agent': 'eno-edge-warm/1' }
    const tier = 'https://eno.vn/terms?__k=vi&__t=1'
    const now = Date.now()
    await callT('/terms', WARM)
    await settle()
    T.store.clear(); T.calls = []
    expect((await callT('/terms', { 'accept-language': 'vi' })).headers.get('x-eno-cache')).toBe('HIT')
    await settle()
    expect(T.calls).toHaveLength(0)
    expect((await callT('/terms', WARM)).headers.get('x-eno-cache')).toBe('HIT')
    await settle()
    expect(T.store.has(tier)).toBe(true)
    T.store.clear()
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    expect((await callT('/terms', WARM)).headers.get('x-eno-cache')).toBe('STALE')
    await settle()
    expect(T.store.has(tier)).toBe(true)
    T.store.clear(); T.calls = []
    vi.spyOn(Date, 'now').mockReturnValue(now + 700_000)
    h.respond = () => ({ status: 404 })
    await callT('/terms', WARM)
    await settle()
    expect(T.calls).toHaveLength(0)
    await callT('/terms', { ...WARM }, {})
    await settle()
    expect(T.calls, 'tier off').toHaveLength(0)
  })

  it('the stale refresh that evicts a gone page also marks it — with the tier on only; off, it only deletes, as before', async () => {
    for (const [env, marked] of [[ON, true], [{}, false]] as [Record<string, string>, boolean][]) {
      h.store.clear()
      T.store.clear()
      vi.restoreAllMocks()
      h.respond = () => ({})
      const now = Date.now()
      await callT('/terms', { 'accept-language': 'vi' }, env)
      await settle()
      expect(h.store.has('https://eno.vn/terms?__k=vi')).toBe(true)
      vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
      h.respond = () => ({ status: 404 })
      expect((await callT('/terms', { 'accept-language': 'vi' }, env)).headers.get('x-eno-cache')).toBe('STALE')
      await settle()
      expect(h.store.has('https://eno.vn/terms?__k=vi'), JSON.stringify(env)).toBe(false)
      expect(h.store.has('https://eno.vn/terms?__k=vi&__g=1'), JSON.stringify(env)).toBe(marked)
    }
  })

  it('⛔ the stale refresh writes the gone mark BEFORE it deletes the copy — no moment where a reader here could race the tier unmarked', async () => {
    const ops: string[] = []
    vi.stubGlobal('caches', {
      default: {
        match: async (req: Request) => { const r = h.store.get(req.url); return r ? r.clone() : undefined },
        put: async (req: Request, res: Response) => { ops.push(`put ${req.url}`); h.store.set(req.url, res.clone()) },
        delete: async (req: Request) => { ops.push(`delete ${req.url}`); return h.store.delete(req.url) },
      },
    })
    const now = Date.now()
    await callT('/terms', { 'accept-language': 'vi' })
    await settle()
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    h.respond = () => ({ status: 404 })
    ops.length = 0
    expect((await callT('/terms', { 'accept-language': 'vi' })).headers.get('x-eno-cache')).toBe('STALE')
    await settle()
    expect(ops).toEqual(['put https://eno.vn/terms?__k=vi&__g=1', 'delete https://eno.vn/terms?__k=vi'])
  })

  it('⛔ a gone mark that fails to write still lets the stale refresh delete the gone copy', async () => {
    vi.stubGlobal('caches', {
      default: {
        match: async (req: Request) => { const r = h.store.get(req.url); return r ? r.clone() : undefined },
        put: async (req: Request, res: Response) => {
          if (req.url.endsWith('&__g=1')) throw new Error('quota')
          h.store.set(req.url, res.clone())
        },
        delete: async (req: Request) => h.store.delete(req.url),
      },
    })
    const now = Date.now()
    await callT('/terms', { 'accept-language': 'vi' })
    await settle()
    expect(h.store.has('https://eno.vn/terms?__k=vi')).toBe(true)
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    h.respond = () => ({ status: 404 })
    expect((await callT('/terms', { 'accept-language': 'vi' })).headers.get('x-eno-cache')).toBe('STALE')
    await settle()
    expect(h.store.has('https://eno.vn/terms?__k=vi')).toBe(false)
  })

  it('a gone mark lives TIER_TTL (30 min), the longest a tier copy can still be served — not the 6 h stale window', async () => {
    const now = Date.now()
    await callT('/terms', { 'accept-language': 'vi' })
    await settle()
    vi.spyOn(Date, 'now').mockReturnValue(now + 301_000)
    h.respond = () => ({ status: 404 })
    await callT('/terms', { 'accept-language': 'vi' })
    await settle()
    const mark = h.store.get('https://eno.vn/terms?__k=vi&__g=1')
    expect(mark?.headers.get('cache-control')).toBe('public, s-maxage=1800')
  })

  it('a gone mark never answers a reader, and a page that comes back is stored again', async () => {
    h.store.set('https://eno.vn/terms?__k=vi&__g=1', new Response(null, { headers: { 'x-eno-stored': String(Date.now()) } }))
    const r = await callT('/terms', { 'accept-language': 'vi' })
    expect(r.headers.get('x-eno-cache')).toBe('MISS')
    expect(await r.text()).toBe('<html lang="vi">x</html>')
    await settle()
    expect(T.calls).toEqual([])
    expect((await callT('/terms', { 'accept-language': 'vi' })).headers.get('x-eno-cache')).toBe('HIT')
  })

  it('⛔ no key collides: a reader\'s own `__t`, `__g` or `__k` stays in the query BEFORE the key\'s, so it can never name a tier URL or a gone mark', async () => {
    for (const q of ['?__t=1', '?__g=1', '?__k=en&__t=1', '?__k=vi&__g=1']) {
      h.store.clear()
      T.calls = []
      await callT(`/terms${q}`, { 'accept-language': 'vi' })
      await settle()
      const keys = [...h.store.keys()]
      expect(keys, q).toHaveLength(1)
      expect(keys[0], q).toMatch(/__k=vi$/)
      expect(T.calls[0].url, q).toBe(`${keys[0]}&__t=1`)
    }
  })
})
