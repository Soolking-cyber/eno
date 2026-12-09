import { beforeAll, describe, expect, it } from 'vitest'

/**
 * Pins the agent-facing 404 contract: the markdown body, and the rewrite wiring that is the only
 * thing deciding whether that body can ever reach a browser.
 *
 * ── WHY THE REWRITE HALF IS TESTED HERE AND NOT JUST THE HANDLER ────────────────────────────────
 * The handler is trivial and the wiring is where every dangerous mistake lives. Three of them are
 * silent — no build error, no log line, nothing a click-through would show:
 *   1. the wildcard drifting out of `fallback` into `beforeFiles`/`afterFiles`, which turns real
 *      pages into 404s for markdown-accepting clients;
 *   2. the `has` clause being dropped or re-typed, which serves markdown to browsers;
 *   3. the three existing negotiated paths (`/`, `/privacy`, `/terms`) being displaced.
 * All three are assertions about `next.config.ts`, so that is what this file reads.
 *
 * ⚠️ NEXT.CONFIG.TS THROWS ON IMPORT UNDER VITEST UNLESS `NEXT_PUBLIC_APP_URL` IS SET, and that is
 * the config working as designed, not a test-harness wart. vitest.config.ts pins
 * `NEXT_PUBLIC_ENO_EDITION: 'services'` and deliberately does NOT pin `NEXT_PUBLIC_APP_URL`
 * (service-jsonld.test.ts asserts the absent-host case), while next.config.ts refuses to build once
 * an edition is declared without a matching host. So the env is stubbed here, in the file that
 * needs it, rather than in the shared config — the pattern vitest.config.ts's own comment
 * prescribes.
 */
type RewriteEntry = {
  source: string
  destination: string
  has?: { type: string; key: string; value: string }[]
}
type Rewrites = { beforeFiles: RewriteEntry[]; afterFiles: RewriteEntry[]; fallback: RewriteEntry[] }

let rewrites: Rewrites
let config: { env?: Record<string, string> }

beforeAll(async () => {
  // `www.eno.forum` is the host next.config.ts demands for the 'services' edition vitest pins.
  // Nothing below asserts on a host, so this value only has to satisfy the guard.
  process.env.NEXT_PUBLIC_APP_URL = 'https://www.eno.forum'
  // ⚠️ AND THE SUPABASE ORIGIN, FOR THE SAME REASON AND NO OTHER. next.config.ts now THROWS when
  // NEXT_PUBLIC_SUPABASE_URL is absent, because that value is baked into the CSP and
  // images.remotePatterns at build time and a build without it ships a page whose sign-in, chat,
  // uploads and photos are all blocked by the browser — it used to fall back to the retired
  // Supabase Cloud project, which failed silently. This file is the only test that imports the
  // build config, so it is the only one that has to satisfy that guard.
  // ⛔ DO NOT "FIX" A FUTURE FAILURE HERE BY SOFTENING THE THROW IN next.config.ts. The guard is
  // the point; satisfying it in the one test that inspects the config is the cheap side.
  process.env.NEXT_PUBLIC_SUPABASE_URL = 'https://sb.eno.vn'
  const mod = (await import('../../../../next.config')) as { default: { rewrites: () => Promise<Rewrites>; env?: Record<string, string> } }
  rewrites = await mod.default.rewrites()
  config = mod.default
})

/**
 * ⚠️ COMPILED EXACTLY AS NEXT COMPILES IT — anchored, case-SENSITIVE, no flags. Read from the
 * installed runtime (node_modules/next/dist/shared/lib/router/utils/prepare-destination.js,
 * `matchHas`): `const matcher = new RegExp(`^${hasItem.value}$`)`. Testing the pattern with `i`, or
 * unanchored, would pass while production behaved differently — which is the whole failure mode
 * this file exists to prevent.
 */
const compileAccept = (value: string) => new RegExp(`^${value}$`)

const markdownHas = (entry: RewriteEntry | undefined) => {
  expect(entry).toBeDefined()
  expect(entry!.has).toHaveLength(1)
  expect(entry!.has![0]).toMatchObject({ type: 'header', key: 'accept' })
  return entry!.has![0].value
}

describe('the llms.txt family reaches its handlers (ora.ai, 2026-11-15)', () => {
  /**
   * ⛔ /guides and /teach-in-vietnam are PAGE paths, so their nested llms.txt must (1) skip the proxy — its page matcher
   * excludes every dotted path, or the proxy rewrites them into [lang] and they 404 — and (2) be rewritten in afterFiles,
   * which Next evaluates before any dynamic route, to their md/ handlers. Pinned against the real config and matcher.
   */
  it('⛔ the .md twin rewrite: this edition\'s own content pages only, after every named .md file', () => {
    const at = rewrites.afterFiles.findIndex((r) => r.destination === '/md/twin?p=:p')
    expect(at).toBeGreaterThan(-1)
    const source = rewrites.afterFiles[at].source
    // 'sellers' since 2026-11-16 and 'listings' since 2026-11-18 (owner): /<root>/<id> only, never a teacher's — the route checks.
    for (const ok of ['about', 'hcmc-rent-index', 'mua-dien-thoai-tra-gop', 'guides', 'developers', 'sellers', 'listings']) expect(source, ok).toMatch(new RegExp(`[:|]${ok}[|)]`))
    for (const no of ['admin', 'dashboard', 'messages', 'account', 'post', 'signin', 'api', 'brands', 'ask', 'concierge']) {
      expect(source, no).not.toMatch(new RegExp(`[:|]${no}[|)]`))
    }
    // The route's own allowlist is the same list, inlined at build (commit gate, opus).
    expect(config.env?.ENO_TWIN_ROOTS?.split(',')).toEqual(source.replace(/^\/:p\(\(\?:/, '').replace(/\)\(\?:.*$/, '').split('|'))
    for (const named of ['/index.md', '/agents.md', '/auth.md', '/pricing.md']) {
      expect(rewrites.afterFiles.findIndex((r) => r.source === named), named).toBeLessThan(at)
    }
  })

  it('afterFiles maps each dotted file to its md/ handler, and the proxy never sees them', async () => {
    const pairs = rewrites.afterFiles.map((r) => [r.source, r.destination])
    expect(pairs).toEqual(expect.arrayContaining([
      ['/llms-full.txt', '/md/llms-full'],
      ['/guides/llms.txt', '/md/llms-guides'],
      ['/teach-in-vietnam/llms.txt', '/md/llms-teach'],
    ]))
    const { config } = await import('@/proxy')
    const page = new RegExp(`^${config.matcher[1]}$`)
    for (const path of ['/llms.txt', '/llms-full.txt', '/guides/llms.txt', '/teach-in-vietnam/llms.txt']) expect(page.test(path), path).toBe(false)
    // …while the page paths themselves still go to the proxy (and so into [lang]).
    for (const path of ['/guides', '/teach-in-vietnam']) expect(page.test(path), path).toBe(true)
  })

  it('/mcp is /developers/mcp (2026-11-18), like /docs: the proxy sends it into [lang], afterFiles maps it there', async () => {
    expect(rewrites.afterFiles.map((r) => [r.source, r.destination])).toContainEqual(['/:lang(en|vi)/mcp', '/:lang/developers/mcp'])
    const { config } = await import('@/proxy')
    expect(new RegExp(`^${config.matcher[1]}$`).test('/mcp')).toBe(true)
    const { isReservedHandle } = await import('@/lib/handle-format')
    expect(isReservedHandle('mcp')).toBe(true) // no shop can be shadowed by it
  })
})

describe('404 markdown negotiation — rewrite wiring', () => {
  it('routes unmatched paths to /md/not-found from the fallback group only', () => {
    expect(rewrites.fallback).toHaveLength(1)
    expect(rewrites.fallback[0]).toMatchObject({ source: '/:path*', destination: '/md/not-found' })
  })

  /**
   * ⛔ THE LOAD-BEARING ASSERTION. `fallback` is the last route group Next evaluates — after the
   * filesystem AND after dynamic routes — so a `/:path*` source there cannot shadow a real page.
   * The same source in either earlier group would 404 every real page for markdown-accepting
   * clients (`beforeFiles`) or shadow every dynamic segment including `src/app/[lang]/[handle]`
   * (`afterFiles`). Nothing in the type system stops someone moving the entry, so this does.
   */
  it('never puts a wildcard source in beforeFiles or afterFiles', () => {
    for (const entry of [...rewrites.beforeFiles, ...rewrites.afterFiles]) {
      expect(entry.source).not.toBe('/:path*')
      expect(entry.source).not.toMatch(/^\/:[A-Za-z]+\*$/)
    }
  })

  /**
   * The three per-path negotiations that shipped first. They must stay in `beforeFiles` — they are
   * real pages, so an `afterFiles`/`fallback` entry for them would never once fire (see the comment
   * at the head of `rewrites()`), silently.
   */
  /**
   * ⛔ THE CATEGORY AND DISTRICT PAGES NEGOTIATE TOO (2026-12-10, src/app/md/category): every shape the proxy renders them at —
   * their `?page=N` is the hidden `~p/N` (src/lib/category-pages.ts) — in beforeFiles (real pages), to path params, and NEVER
   * /c/teachers. Run through Next's own source matcher and destination compiler, not read as strings.
   */
  it('the category pages and their ~p pages go to /md/category, never /c/teachers, never a folder', async () => {
    const { getPathMatch } = await import('next/dist/shared/lib/router/utils/path-match')
    const { prepareDestination } = await import('next/dist/shared/lib/router/utils/prepare-destination')
    const rules = rewrites.beforeFiles.filter((r) => r.destination.startsWith('/md/category/'))
    expect(rules).toHaveLength(4)
    for (const r of rules) expect(markdownHas(r)).toBe(markdownHas(rewrites.beforeFiles.find((x) => x.destination === '/md/home')))
    const to = (path: string) => {
      for (const r of rules) {
        const params = getPathMatch(r.source, { strict: true, removeUnnamedParams: true })(path)
        if (params) return prepareDestination({ appendParamsToQuery: true, destination: r.destination, params, query: {} }).parsedDestination.pathname
      }
      return null
    }
    expect(to('/en/c/jobs')).toBe('/md/category/en/jobs')
    expect(to('/en/c/jobs/~p/2')).toBe('/md/category/en/jobs/~p/2')
    expect(to('/vi/c/rentals/d2')).toBe('/md/category/vi/rentals/d2')
    expect(to('/vi/c/rentals/d2/~p/13')).toBe('/md/category/vi/rentals/d2/~p/13')
    for (const no of ['/en/c/teachers', '/en/c/teachers/d7', '/en/c/teachers/~p/2', '/ko/c/jobs', '/en/c/jobs/a/b', '/en/c', '/en/listings/x']) expect(to(no), no).toBeNull()
  })

  it('leaves the /, /privacy and /terms negotiation intact and in beforeFiles', () => {
    const pairs = rewrites.beforeFiles.map((r) => [r.source, r.destination])
    expect(pairs).toEqual(
      expect.arrayContaining([
        // `/:lang(en|vi)` because the proxy has already rewritten the page path into the hidden
        // language segment by the time beforeFiles runs (measured on Next 16.3.1).
        ['/:lang(en|vi)', '/md/home'],
        ['/:lang(en|vi)/privacy', '/md/privacy'],
        ['/:lang(en|vi)/terms', '/md/terms'],
      ]),
    )
  })

  /**
   * ⚠️ ONE MATCHER, NOT FOUR. The Accept pattern carries two codex-caught parser bugs' worth of
   * history (a bare `.*` that matched `application/nottext/markdown`; a missing token boundary that
   * matched `text/markdown-preview`) plus a q=0 refusal case. A second hand-rolled copy is a second
   * place for those to come back, so identity is asserted rather than behaviour-per-entry.
   */
  // Eight since 2026-12-10: the category and district pages and their `~p` pages (src/app/md/category).
  it('reuses the identical Accept matcher on all eight negotiated entries', () => {
    const values = [
      ...rewrites.beforeFiles.filter((r) => r.destination.startsWith('/md/')),
      ...rewrites.fallback,
    ].map(markdownHas)
    expect(values).toHaveLength(8)
    expect(new Set(values).size).toBe(1)
  })
})

describe('404 markdown negotiation — Accept matcher', () => {
  /**
   * The cases the matcher's own comment in next.config.ts claims to satisfy, made executable.
   * They were verified by hand when the pattern was written and had no test behind them; a regex
   * this dense with lookaheads is exactly the kind that a "small tidy-up" breaks invisibly.
   *
   * ⚠️ EVERY REFUSAL CASE MATTERS AS MUCH AS EVERY ACCEPT CASE. A false positive here does not
   * degrade gracefully — it serves markdown to a real browser, which is the catastrophic direction
   * this whole feature is fenced against.
   */
  const ACCEPTS = [
    'text/markdown',
    'text/markdown, text/html;q=0.9',
    'TEXT/MARKDOWN',
    'text/markdown; charset=utf-8',
    'text/x-markdown',
    'application/markdown',
    'text/html;q=0.8, text/markdown;q=0.9',
    // q=0.9 is not a refusal — the `(?![0-9.])` tail exists because `0` once matched the leading
    // zero of `0.9` and refused a client that had ASKED for markdown.
    'text/markdown;q=0.9',
    'text/markdown;q=0.000001',
    // A later range's q=0 refuses THAT range, not markdown.
    'text/markdown, text/html;q=0',
  ]

  const REFUSES = [
    // Chrome's real Accept string, and Safari's.
    'text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7',
    'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8',
    '*/*',
    'text/html',
    'application/json',
    // Explicit refusals of markdown itself, including one hiding behind another parameter.
    'text/markdown;q=0',
    'text/markdown;q=0.0',
    'text/markdown; charset=utf-8; q=0, text/html',
    // Not a request for any media type we serve — the token must end at ; , whitespace or EOL...
    'text/markdown-preview',
    'text/markdownextra',
    // ...and must begin at the start of the header or just after a comma.
    'application/nottext/markdown',
  ]

  it.each(ACCEPTS)('serves markdown for %j', (header) => {
    const value = markdownHas(rewrites.fallback[0])
    expect(compileAccept(value).test(header)).toBe(true)
  })

  it.each(REFUSES)('does NOT serve markdown for %j', (header) => {
    const value = markdownHas(rewrites.fallback[0])
    expect(compileAccept(value).test(header)).toBe(false)
  })
})

describe('404 markdown body', () => {
  const load = async () => {
    const { GET } = await import('./route')
    const res = await GET()
    return { res, body: await res.text() }
  }

  /**
   * ⛔ 404, NOT 200. A `fallback` rewrite is served IN PLACE, so this handler's status is the status
   * of the unknown URL. A 200 would turn every unmatched path into a soft-404 — the one thing the
   * 2026-08-23 agent audit confirmed the site was already getting right.
   */
  it('answers 404', async () => {
    const { res } = await load()
    expect(res.status).toBe(404)
  })

  /**
   * ⛔ `no-store` IS THE SAFETY MECHANISM. These bytes are served from the SAME URL as an HTML
   * page, so any shared cache that stored them under that key would go on to serve markdown to
   * browsers. `Vary: Accept` is the honest statement of what varies and is measured by the
   * acceptmarkdown scanner. See the comment in ../markdown-response.ts.
   */
  it('carries the markdown-response header contract verbatim', async () => {
    const { res } = await load()
    expect(res.headers.get('content-type')).toBe('text/markdown; charset=utf-8')
    expect(res.headers.get('cache-control')).toBe('no-store')
    expect(res.headers.get('vary')).toBe('Accept')
    // ⛔ Deliberately absent: the same handler shape serves negotiated responses from real page
    // URLs, so `x-robots-tag: noindex` here would be a noindex on those pages. `Disallow: /md/` in
    // src/app/robots.txt/route.ts is what handles the directly-fetchable duplicate.
    expect(res.headers.get('x-robots-tag')).toBeNull()
  })

  /**
   * What the audit actually asked for: "a short markdown body (site map links, where to look next)
   * so agents can recover". Asserted as PATH SUFFIXES, never as absolute URLs — vitest deliberately
   * leaves NEXT_PUBLIC_APP_URL unpinned, so the origin differs between a clean run and a shell that
   * has exported the repo .env, and a host assertion here would be a gate that disagrees with CI.
   */
  it('offers the recovery entry points and the three machine-readable indexes', async () => {
    const { body } = await load()
    expect(body.startsWith('# ')).toBe(true)
    for (const path of ['/sitemap.xml', '/llms.txt', '/openapi.json', '/brands', '/help', '/contact']) {
      expect(body).toContain(`${path})`)
    }
  })

  it('stays short enough to be worth an agent reading in full', async () => {
    const { body } = await load()
    expect(body.length).toBeLessThan(2000)
  })

  /**
   * ⛔ THE LICENSING BOUNDARY. This file compiles into BOTH editions, and eno.vn is a licensed
   * Vietnamese marketplace that may not show, link to or describe visa, itinerary or PayPal
   * surfaces. A "where to look next" list is the most tempting place to widen — and the response
   * that exists to say a path is absent is the worst possible place to reveal that those paths
   * exist somewhere. Per-deployment discovery is what sitemap.xml and llms.txt are for.
   *
   * ⚠️ vitest pins the SERVICES edition, so this test runs against the build that is ALLOWED to
   * name those surfaces — which is exactly why it is worth having: it fails on copy that a
   * marketplace-only assertion would let through.
   */
  it('names no services surface on either edition', async () => {
    const { body } = await load()
    expect(body).not.toMatch(/visa|itinerar|paypal/i)
  })
})

/**
 * ⛔ The MCP server's sign-in discovery (2026-11-14, found live): a rewrite whose destination carried `?path=api/mcp` never
 * reached the handler (a route handler does not see a rewrite's destination query), so MCP clients were told the resource
 * was /api/v1 and refused to sign in. The handler's own test passed because it built the query by hand. Pinned HERE, the
 * one file that reads the build config: the MCP document is reached by PATH, before the catch-all, at a route that exists.
 */
describe('OAuth protected-resource discovery — rewrite wiring', () => {
  it('/.well-known/oauth-protected-resource/api/mcp goes to its own route by path, ahead of the catch-all', async () => {
    const { existsSync } = await import('node:fs')
    const { join } = await import('node:path')
    for (const group of [rewrites.beforeFiles, rewrites.afterFiles]) {
      const i = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/api/mcp')
      if (i < 0) continue
      const dest = group[i].destination
      expect(dest).toBe('/api/well-known/oauth-protected-resource/mcp')
      expect(dest).not.toContain('?')
      expect(existsSync(join(process.cwd(), 'src/app', dest, 'route.ts'))).toBe(true)
      const catchAll = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/:path*')
      expect(catchAll).toBeGreaterThan(i)
      return
    }
    throw new Error('no rewrite for /.well-known/oauth-protected-resource/api/mcp')
  })

  it('/.well-known/oauth-protected-resource/api/mcp/chatgpt goes to its own route by path, ahead of the catch-all', async () => {
    const { existsSync } = await import('node:fs')
    const { join } = await import('node:path')
    for (const group of [rewrites.beforeFiles, rewrites.afterFiles]) {
      const i = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/api/mcp/chatgpt')
      if (i < 0) continue
      const dest = group[i].destination
      expect(dest).toBe('/api/well-known/oauth-protected-resource/mcp-chatgpt')
      expect(dest).not.toContain('?')
      expect(existsSync(join(process.cwd(), 'src/app', dest, 'route.ts'))).toBe(true)
      const catchAll = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/:path*')
      expect(catchAll).toBeGreaterThan(i)
      return
    }
    throw new Error('no rewrite for /.well-known/oauth-protected-resource/api/mcp/chatgpt')
  })

  it('/.well-known/oauth-protected-resource/api/mcp/ads goes to its own route by path, ahead of the catch-all', async () => {
    const { existsSync } = await import('node:fs')
    const { join } = await import('node:path')
    for (const group of [rewrites.beforeFiles, rewrites.afterFiles]) {
      const i = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/api/mcp/ads')
      if (i < 0) continue
      const dest = group[i].destination
      expect(dest).toBe('/api/well-known/oauth-protected-resource/mcp-ads')
      expect(dest).not.toContain('?')
      expect(existsSync(join(process.cwd(), 'src/app', dest, 'route.ts'))).toBe(true)
      const catchAll = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/:path*')
      expect(catchAll).toBeGreaterThan(i)
      return
    }
    throw new Error('no rewrite for /.well-known/oauth-protected-resource/api/mcp/ads')
  })

  it('/.well-known/oauth-protected-resource/api/mcp/pilot goes to its own route by path, ahead of the catch-all', async () => {
    const { existsSync } = await import('node:fs')
    const { join } = await import('node:path')
    for (const group of [rewrites.beforeFiles, rewrites.afterFiles]) {
      const i = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/api/mcp/pilot')
      if (i < 0) continue
      const dest = group[i].destination
      expect(dest).toBe('/api/well-known/oauth-protected-resource/mcp-pilot')
      expect(existsSync(join(process.cwd(), 'src/app', dest, 'route.ts'))).toBe(true)
      expect(group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/:path*')).toBeGreaterThan(i)
      return
    }
    throw new Error('no rewrite for /.well-known/oauth-protected-resource/api/mcp/pilot')
  })

  it('the BARE /.well-known/oauth-protected-resource goes to the origin document, ahead of the catch-all', async () => {
    // RFC 9728 §3.1: no path suffix = the resource with no path. The `:path*` catch-all also matches zero segments and
    // would answer /api/v1 (2026-11-16: isitagentready.com failed that as a resource mismatch).
    const { existsSync } = await import('node:fs')
    const { join } = await import('node:path')
    for (const group of [rewrites.beforeFiles, rewrites.afterFiles]) {
      const i = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource')
      if (i < 0) continue
      expect(group[i].destination).toBe('/api/well-known/oauth-protected-resource/origin')
      expect(existsSync(join(process.cwd(), 'src/app', group[i].destination, 'route.ts'))).toBe(true)
      const catchAll = group.findIndex((r) => r.source === '/.well-known/oauth-protected-resource/:path*')
      expect(catchAll).toBeGreaterThan(i)
      return
    }
    throw new Error('no rewrite for /.well-known/oauth-protected-resource')
  })

  it('/.well-known/openai-apps-challenge answers the exact token as plain text (OpenAI domain check)', async () => {
    const { existsSync } = await import('node:fs')
    const { join } = await import('node:path')
    const r = rewrites.afterFiles.find((x) => x.source === '/.well-known/openai-apps-challenge')
    expect(r?.destination).toBe('/api/well-known/openai-apps-challenge')
    expect(existsSync(join(process.cwd(), 'src/app', r!.destination, 'route.ts'))).toBe(true)
    const { GET } = await import('@/app/api/well-known/openai-apps-challenge/route')
    const res = GET()
    expect(res.headers.get('content-type')).toMatch(/^text\/plain/)
    // The exact token the portal shows, alone: no JSON, no list, no newline (a route file may export only handlers).
    expect(await res.text()).toBe('gcgUUJR1ts4EcPNBG7j_hby4gX4Ll0LmJp9S7artM5g')
  })

  it('/.well-known/muse-challenge/<token> answers exactly "muse-challenge=<token>" as plain text (Muse domain check)', async () => {
    const r = rewrites.afterFiles.find((x) => x.source.startsWith('/.well-known/muse-challenge/'))
    expect(r?.destination).toBe('/api/well-known/muse-challenge')
    const token = r!.source.split('/').pop()
    expect(token).toMatch(/^[0-9a-f]{64}$/)
    const { GET } = await import('@/app/api/well-known/muse-challenge/route')
    const res = GET()
    expect(res.headers.get('content-type')).toMatch(/^text\/plain/)
    expect(await res.text()).toBe(`muse-challenge=${token}`)
  })

  it('no well-known rewrite hands its handler a destination query', () => {
    for (const r of [...rewrites.beforeFiles, ...rewrites.afterFiles]) {
      if (r.source.startsWith('/.well-known/oauth-')) expect(r.destination).not.toContain('?')
    }
  })
})
