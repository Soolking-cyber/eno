import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

/**
 * robots.txt is ~75 comment lines around 22 directives, and every line of it is SERVED — so a comment
 * is a public claim, and three of them were false (identity audit, 2026-09-27): Google-Extended
 * described as a search crawler, an AI Labyrinth "trap" that is switched off, and an unknown
 * directive called a "parse error" to Google. The corrections touched comments only.
 *
 * ⛔ THE FIRST TEST IS THE ONE THAT MATTERS: it pins every directive AND every blank line (a blank
 * line ends a group under RFC 9309), so a comment edit cannot quietly change what a crawler obeys.
 * Changing a rule means changing this list on purpose.
 */
const load = async () => {
  vi.resetModules()
  return import('./route')
}

beforeEach(() => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
})
afterEach(() => { vi.unstubAllEnvs() })

const bodyOf = async () => (await load()).GET().text()

describe('/robots.txt', () => {
  it('the training crawlers the owner allowed (2026-11-17) read the public pages under "User-agent: *", training yes', async () => {
    const body = await bodyOf()
    // ⛔ A NAMED AI CRAWLER LIVES IN THE "*" GROUP, NEVER IN A GROUP OF ITS OWN (2026-11-18): under RFC 9309 a crawler obeys
    // only its most specific group, so a group of its own would drop every Disallow below for it. The five named for the
    // agent-readiness scanners sit in the run of User-agent lines that opens with "*"; the others are not named at all.
    const named = ['GPTBot', 'ClaudeBot', 'ChatGPT-User', 'OAI-SearchBot', 'Claude-SearchBot', 'PerplexityBot', 'Google-Extended']
    expect(body).toMatch(new RegExp(`^User-agent: \\*\n${named.map((ua) => `User-agent: ${ua}\n`).join('')}Allow: /$`, 'm'))
    for (const ua of named) expect(body.match(new RegExp(`^User-agent: ${ua}$`, 'gm'))).toHaveLength(1)
    for (const ua of ['Bytespider', 'CCBot', 'Meta-ExternalAgent', 'anthropic-ai', 'Applebot-Extended']) expect(body).not.toMatch(new RegExp(`^User-agent: ${ua}$`, 'm'))
    expect(body).not.toContain('ai-train=no')
  })

  it('⛔ serves exactly these directives (comment edits never change them; the 2026-11-17 crawler change did, on purpose)', async () => {
    const rules = (await bodyOf()).split('\n').filter((l) => !l.startsWith('#'))
    expect(rules).toEqual([
      'User-agent: *',
      // Named for the agent-readiness scanners (2026-11-18), in this group, so with exactly its rules.
      'User-agent: GPTBot',
      'User-agent: ClaudeBot',
      'User-agent: ChatGPT-User',
      'User-agent: OAI-SearchBot',
      'User-agent: Claude-SearchBot',
      'User-agent: PerplexityBot',
      'User-agent: Google-Extended',
      'Allow: /',
      // Content Signals (2026-11-16): the file's existing policy as a preference — search and AI answers yes; training yes since 2026-11-17 (owner).
      'Content-Signal: search=yes, ai-input=yes, ai-train=yes',
      'Disallow: /admin',
      'Disallow: /api',
      'Allow: /api/v1/status',
      'Allow: /api/category-rails',
      'Allow: /api/home/cards',
      'Allow: /api/brand-logo/',
      'Allow: /api/mcp$',
      'Disallow: /md/',
      'Disallow: /disputes',
      'Disallow: /appeal',
      'Disallow: /reports',
      'Disallow: /unsubscribe',
      'Disallow: /*?_rsc=',
      'Disallow: /*&_rsc=',
      '',
      // The search engines (2026-12-07, owner "clean up that index page"): the rules above, generated, plus the home pages'
      // filter, search and map URLs — never in "*", where link-preview fetchers would lose shared filter links.
      'User-agent: Googlebot',
      'User-agent: Bingbot',
      'User-agent: Yeti',
      'Allow: /',
      'Content-Signal: search=yes, ai-input=yes, ai-train=yes',
      'Disallow: /admin',
      'Disallow: /api',
      'Allow: /api/v1/status',
      'Allow: /api/category-rails',
      'Allow: /api/home/cards',
      'Allow: /api/brand-logo/',
      'Allow: /api/mcp$',
      'Disallow: /md/',
      'Disallow: /disputes',
      'Disallow: /appeal',
      'Disallow: /reports',
      'Disallow: /unsubscribe',
      'Disallow: /*?_rsc=',
      'Disallow: /*&_rsc=',
      'Disallow: /?',
      'Disallow: /vi?',
      ...['ru', 'ko', 'fr', 'zh-hans', 'zh-hant', 'ja', 'km', 'ms', 'th', 'hi', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he'].map((f) => `Disallow: /${f}?`),
      // Links from outside (the group posts' UTM links) stay readable, so their canonical is seen.
      'Allow: /?utm_',
      '',
      // Diffbot and ImagesiftBot left this group 2026-11-25 (owner, after Seobility's AI-bot check): they read the public pages.
      'User-agent: img2dataset',
      'User-agent: Omgilibot',
      'Disallow: /',
      '',
      // Agentmap (2026-12-08, owner "add agentmap"): back once Lighthouse 13.7 safelisted it; points at the ARD catalogue.
      'Agentmap: https://eno.vn/.well-known/ai-catalog.json',
      // Back 2026-12-08 (owner: "add now", orank Schema Feeds), accepting PageSpeed SEO 92 until Lighthouse ships schemamap (#17617).
      'Schemamap: https://eno.vn/schemamap.xml',
      // The Vietnamese pages first (2026-11-27, owner — for Cốc Cốc, which reads sitemaps only from here): a subset of pages.xml.
      'Sitemap: https://eno.vn/sitemaps/vi.xml',
      'Sitemap: https://eno.vn/sitemap.xml',
      // The page sitemap, named directly (2026-10-18): a crawler that reads the index need not open it.
      'Sitemap: https://eno.vn/sitemaps/pages.xml',
      '',
    ])
  })

  it('the search engines get every "*" rule, plus only the home pages\' query URLs (2026-12-07)', async () => {
    const lines = (await bodyOf()).split('\n')
    const group = (opener: string) => {
      const at = lines.indexOf(opener)
      const out: string[] = []
      for (let i = at + 1; i < lines.length && lines[i] !== ''; i++) if (/^(Allow|Disallow|Content-Signal):/.test(lines[i])) out.push(lines[i])
      return out
    }
    const everyone = group('User-agent: Google-Extended')
    const engines = group('User-agent: Yeti')
    // A crawler obeys only its most specific group: dropping one "*" rule here would open it to Googlebot.
    expect(engines.slice(0, everyone.length)).toEqual(everyone)
    const extra = engines.slice(everyone.length)
    // Only a home page with a query: never a wildcard, so /_next/image?…&q=75, /c/…?… and /listings/…?… stay fetchable.
    for (const rule of extra) expect(rule).toMatch(/^(Disallow: \/([a-z-]+)?\?|Allow: \/\?utm_)$/)
    expect(extra).toContain('Disallow: /?')
    expect(extra).toContain('Disallow: /vi?')
    expect(extra).toContain('Disallow: /zh-hans?')
    // Link-preview fetchers and the AI crawlers keep "*": a shared /?utm_source=… link still previews. The only query rules there
    // are the RSC prefetch payloads (2026-12-10), which no link preview fetches.
    expect(everyone.filter((r) => r.includes('?') && !/^Disallow: \/\*[?&]_rsc=$/.test(r))).toEqual([])
  })

  it('names three sitemaps, the Vietnamese one first (2026-11-27)', async () => {
    const sitemaps = (await bodyOf()).split('\n').filter((l) => /^Sitemap:/i.test(l))
    expect(sitemaps).toEqual(['Sitemap: https://eno.vn/sitemaps/vi.xml', 'Sitemap: https://eno.vn/sitemap.xml', 'Sitemap: https://eno.vn/sitemaps/pages.xml'])
  })

  it('no longer makes the three false claims', async () => {
    const body = await bodyOf()
    // Google-Extended is a training + grounding control token, not a search/answer crawler.
    expect(body).not.toMatch(/\(OAI-SearchBot[^)]*Google-Extended/)
    expect(body).toContain('Google-Extended is named in the first group, with its rules, and it is not a search crawler')
    // AI Labyrinth was disabled on the eno.vn zone (read 2026-09-27), so the "traps" claim went. No
    // replacement claim either: this file is served on BOTH hosts, only one zone was read, and a
    // served comment advertising what is not enforced is an invitation.
    expect(body).not.toMatch(/AI Labyrinth/)
    expect(body).not.toMatch(/Nothing enforces/)
    // Google ignores an invalid line; only Lighthouse's validator fails the file.
    expect(body).not.toMatch(/PARSE ERROR to Google/)
    expect(body).not.toMatch(/BREAKS THE WHOLE FILE FOR GOOGLE/)
  })

  it('names only its own origin in the Sitemap line', async () => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'services')
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://www.eno.forum')
    const body = await bodyOf()
    expect(body).toContain('Sitemap: https://www.eno.forum/sitemaps/vi.xml')
    expect(body).toContain('Sitemap: https://www.eno.forum/sitemap.xml')
    expect(body).toContain('Sitemap: https://www.eno.forum/sitemaps/pages.xml')
    expect(body).toContain('Schemamap: https://www.eno.forum/schemamap.xml')
    expect(body).toContain('Agentmap: https://www.eno.forum/.well-known/ai-catalog.json')
    expect(body).not.toContain('https://eno.vn')
  })
})
