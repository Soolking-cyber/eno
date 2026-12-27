import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import type { SiteFacts } from '@/lib/site-facts'
import { GUIDES, guideBlurb, guideLabel, guidePath } from '@/lib/guides/registry'
import { liveTools } from '@/lib/tools/content'

/**
 * /llms.txt is the file agents read to decide who this site is. It used to live in `public/`,
 * which is copied into BOTH builds verbatim — so eno.forum introduced itself to every agent as
 * "eno.vn is a trusted classifieds marketplace". These tests exist so it cannot regress to that.
 *
 * ⚠️ THE MARKETPLACE BODY READS LIVE COUNTS (src/lib/site-facts.ts), mocked here: the tests below
 * fix the shelf and assert what the document may and may not claim about it. The real module is
 * kept for everything but the database read, so CITY_KEYS/inCity are the production ones.
 */
const h = vi.hoisted(() => ({ facts: null as SiteFacts | null, calls: 0 }))
vi.mock('@/lib/site-facts', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/lib/site-facts')>()),
  loadSiteFacts: async () => {
    h.calls++
    return h.facts
  },
}))

const load = async () => {
  vi.resetModules()
  return { ...(await import('@/lib/llms-txt')), ...(await import('./route')) }
}

// Each test re-imports the route after resetModules, and the marketplace body now pulls in the
// taxonomy and the Prisma client (behind the mocked loader): a cold first import under a loaded full
// suite exceeded the 5s default once. Generous rather than flaky.
vi.setConfig({ testTimeout: 30_000 })

beforeEach(() => {
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  h.facts = null
  h.calls = 0
})
afterEach(() => { vi.unstubAllEnvs() })

const bodyOf = async () => {
  const { GET } = await load()
  return await GET().text()
}
/** /llms-full.txt — the root index with every guide inline. */
const fullBodyOf = async () => {
  const { fullLlms } = await load()
  return await fullLlms().text()
}

/**
 * ⛔ EVERY URL IN THE DOCUMENT, AS AN AGENT OR A LINK CHECKER WOULD CUT IT OUT.
 *
 * "Also at https://eno.vn/api/v1/openapi.json." was harvested as `…/openapi.json.` — with the full
 * stop — and probed as a 404 (2026-09-27). A markdown link's closing `)` is syntax, so link targets
 * are taken from inside `[…](…)`; everything left over that starts with a scheme or a root-relative
 * `/` is a BARE token, cut at whitespace exactly as a naive tokenizer would.
 */
function urlTokens(body: string): { links: string[]; bare: string[] } {
  const links: string[] = []
  const prose = body.replace(/\[[^\]\n]*\]\(([^)\s]*)\)/g, (_m, href: string) => {
    links.push(href)
    return ' '
  })
  const bare = [...prose.matchAll(/(?:^|[\s(])((?:https?:\/\/|\/)[^\s]*)/g)].map((m) => m[1])
  return { links, bare }
}
const GLUED = /[.,;:!?)\]'"]$/

const expectNoGluedPunctuation = (body: string) => {
  const { links, bare } = urlTokens(body)
  expect(links.length, 'no markdown links found — this check has gone vacuous').toBeGreaterThan(10)
  for (const href of links) expect(href, `link target ${href}`).not.toMatch(GLUED)
  for (const token of bare) expect(token, `bare URL "${token}" ends in punctuation`).not.toMatch(GLUED)
}

const cats = (m: Record<string, number>) => m
/**
 * The shelf as measured on 2026-09-27 (public API, `facets.category` / `facets.province`): every
 * rental in Ho Chi Minh City, a handful of listings in Hanoi and Da Nang (jobs), and nothing at all in
 * property, moving-sale or vehicles › motorbike. `tickets-travel` and `services` are in it on purpose:
 * their TAXONOMY descriptions carry services vocabulary, and the body must not borrow them.
 */
const MEASURED: SiteFacts = {
  live: 103_966,
  linked: 101_000,
  homeFeed: 2_500,
  motorbikes: 0,
  byCategory: cats({
    electronics: 63_932, rentals: 25_502, 'furniture-appliances': 6_308, sports: 5_591, 'fashion-beauty': 1_184,
    services: 447, 'books-stationery': 422, 'baby-kids': 380, vehicles: 100, jobs: 39, 'hobbies-sports': 26,
    'tickets-travel': 17, 'food-drink': 17, pets: 1, teachers: 1,
  }),
  byCity: {
    hcmc: cats({ electronics: 63_900, rentals: 25_502, 'furniture-appliances': 6_308, jobs: 29, services: 447 }),
    hanoi: cats({ electronics: 263, jobs: 6 }),
    daNang: cats({ jobs: 4 }),
  },
}

describe('/llms.txt on the services edition', () => {
  beforeEach(() => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'services')
    h.facts = MEASURED
  })

  it('never lists the rent tools, which 404 on this edition', async () => {
    const body = await bodyOf()
    expect(body).not.toContain('## Tools')
    expect(body).not.toContain('rent-affordability-calculator')
    expect(body).not.toContain('eno.vn/tools')
  })

  it('⛔ never names eno.vn\'s npm package or registry records on the other edition', async () => {
    const body = await bodyOf()
    expect(body).not.toContain('eno-vn-mcp')
    expect(body).not.toContain('vn.eno/search')
    expect(body).not.toContain('vn.eno/commerce')
  })

  it('⛔ never links eno.vn\'s agent-skills repo (or any GitHub account)', async () => {
    const body = await bodyOf()
    expect(body).not.toContain('eno-agent-skills')
    expect(body).not.toContain('github.com/')
  })
})

describe('/llms.txt on the marketplace', () => {
  beforeEach(() => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
    h.facts = MEASURED
  })

  it('lists the hand-built tools under Tools, then the hub; the tools eno Reach wrote one by one in the full file only', async () => {
    // The last hand-built tool (RENT_TOOL_SLUGS' order): the hub follows it.
    const converter = '](https://eno.vn/hcmc-rent-check): How a rent compares with what similar homes in the same district ask.'
    const toolUrls = (body: string) => [...new Set([...body.matchAll(/https:\/\/eno\.vn\/tools\/([a-z0-9-]+)/g)].map((m) => m[1]))].sort()
    const [root, full] = [await bodyOf(), await fullBodyOf()]
    for (const body of [root, full]) {
      expect(body).toContain('## Tools\n\n- [Rent affordability calculator](https://eno.vn/rent-affordability-calculator): ')
      for (const s of ['move-in-cost-calculator', 'rental-cost-comparison', 'vietnamese-price-converter', 'hcmc-rent-check']) expect(body).toContain(`](https://eno.vn/${s}): `)
    }
    // The root keeps under its 30,000 characters however many tools Reach writes: the hand-built ones, then the hub, never one line per tool.
    expect(root).toContain(`${converter}\n- [All tools](https://eno.vn/tools): `)
    expect(toolUrls(root)).toEqual([])
    // The full file lists every tool the registry has live (none when eno.vn first ships), between the four and the hub.
    const live = liveTools()
    expect(full).toContain([converter, ...live.map(({ spec }) => `- [${spec.title.en}](https://eno.vn/tools/${spec.slug}): ${spec.description.en}`), '- [All tools](https://eno.vn/tools): '].join('\n'))
    expect(toolUrls(full)).toEqual(live.map(({ spec }) => spec.slug).sort())
  })

  it('links the Schema Map: since 2026-11-19 the only place it is advertised (robots.txt dropped its `schemamap:` line for Lighthouse)', async () => {
    expect(await bodyOf()).toContain('- [Schema Map](https://eno.vn/schemamap.xml) — NLWeb Schema Feeds')
  })

  it('links eno.vn\'s agent-skills repo and its skills.sh page (ora: a repo counts once the site links it)', async () => {
    const body = await bodyOf()
    expect(body).toContain('- [Agent skills](https://github.com/eno-vn/eno-agent-skills)')
    expect(body).toContain('[skills.sh](https://skills.sh/eno-vn/eno-agent-skills)')
  })

  it('links the npm package and THE registry record of the one server (ora mcp-registry-listed: "link the registry entry or package")', async () => {
    const body = await bodyOf()
    expect(body).toContain('- [npm package eno-vn-mcp](https://www.npmjs.com/package/eno-vn-mcp)')
    // One server since 2026-11-23 (owner): vn.eno/commerce; the two records it replaces are deprecated and linked nowhere.
    expect(body).toContain('- [MCP Registry entry vn.eno/commerce](https://registry.modelcontextprotocol.io/v0.1/servers/vn.eno%2Fcommerce/versions/latest)')
    expect(body).not.toContain('vn.eno/search')
    expect(body).not.toContain('vn.eno/partner-api')
    const { MCP_NPM_PACKAGE } = await import('@/lib/mcp-registry')
    const pkg = JSON.parse((await import('node:fs')).readFileSync('packages/eno-vn-mcp/package.json', 'utf8'))
    expect(MCP_NPM_PACKAGE).toBe(pkg.name)
  })

  it('names the docs MCP server, after the one promoted server (owner 2026-11-24; ora "Product + docs MCP coverage")', async () => {
    const body = await bodyOf()
    const main = body.indexOf('eno Agentic Commerce, the MCP server')
    const docs = body.indexOf('- [Docs MCP server](')
    expect(main).toBeGreaterThan(-1)
    expect(docs).toBeGreaterThan(main)
    expect(body).toMatch(/\/api\/mcp\/docs`, a separate read-only server/)
  })

  it('⛔ NAMES eno.vn, NOT THE OTHER EDITION', async () => {
    const body = await bodyOf()
    expect(body).toContain('# eno.vn')
    expect(body).not.toContain('# eno.forum')
  })

  it('⛔ SERVES NO SERVICES VOCABULARY', async () => {
    // ⚠️ WHAT THIS DOES AND DOES NOT PROVE. It proves the runtime gate picks the marketplace body
    // and that no services word is inlined in this route — both mutation-verified. It does NOT
    // prove the build-time stub works: vitest does not apply next.config.ts's alias, so
    // `@/lib/edition-services-copy` here is the REAL module, not the stub. Only a grep of
    // `.next/static` on a marketplace build shows whether the string reached the artifact, which
    // is why eno-deploy.sh reads the built image rather than trusting a suite.
    const body = (await bodyOf()).toLowerCase()
    // ⚠️ 'paypal' BELONGS HERE AND WAS MISSING. CLAUDE.md's licensing boundary names three
    // surfaces — visa, itinerary AND PayPal — and the first version of this list carried two.
    // A PayPal mention added to MARKETPLACE_BODY would have passed a suite that looks like it
    // guards the boundary.
    for (const word of ['e-visa', 'evisa', 'visa', 'itinerary', 'paypal', 'passport', 'hộ chiếu', 'thị thực']) {
      expect(body, `"${word}" must not appear in the marketplace llms.txt`).not.toContain(word)
    }
  })

  it('answers the audit finding: a when-to-use section exists and is specific', async () => {
    const body = await bodyOf()
    expect(body).toContain('## When to use this site')
    // Generic marketing does not read as guidance — the section must also say when NOT to.
    expect(body).toContain('Do not use eno.vn for:')
  })

  it('points agents at the contact trust anchor', async () => {
    expect(await bodyOf()).toContain('https://eno.vn/contact')
  })

  it('is served as plain text, not HTML', async () => {
    const { GET } = await load()
    expect(GET().headers.get('content-type')).toContain('text/plain')
  })

  it('⛔ glues no punctuation to a URL — with facts and without', async () => {
    const withFacts = await bodyOf()
    // The regression itself, named: the mirror of the spec is a link now, never "…openapi.json."
    expect(withFacts).not.toContain('/api/v1/openapi.json.')
    expect(withFacts).toContain('[/api/v1/openapi.json](https://eno.vn/api/v1/openapi.json)')
    expectNoGluedPunctuation(withFacts)
    h.facts = null
    expectNoGluedPunctuation(await bodyOf())
    // …and the files the index sends agents to: the full document and both section files (commit gate, opus).
    expectNoGluedPunctuation(await fullBodyOf())
    const { marketplaceGuidesBody, teachGuidesBody } = await load()
    expectNoGluedPunctuation(marketplaceGuidesBody())
    expectNoGluedPunctuation(teachGuidesBody())
  })

  it('the URL check catches the defect it exists for (not vacuous)', () => {
    const bad = '- [Spec](https://eno.vn/openapi.json) — also at https://eno.vn/api/v1/openapi.json.\n- see (https://eno.vn/regulations).\n- read /api/v1/status, then'
    const { bare } = urlTokens(bad)
    expect(bare.filter((t) => GLUED.test(t))).toEqual([
      'https://eno.vn/api/v1/openapi.json.',
      'https://eno.vn/regulations).',
      '/api/v1/status,',
    ])
  })

  describe('⛔ the 2026-09-27 false facts stay gone', () => {
    it('sends housing to /c/rentals and never to /c/property', async () => {
      const body = await bodyOf()
      expect(body).toContain('[Rentals](https://eno.vn/c/rentals)')
      expect(body).not.toContain('/c/property')
    })

    it('promises housing only where rentals exist — Ho Chi Minh City, not Hanoi or Da Nang', async () => {
      const body = await bodyOf()
      expect(body).toContain('- Someone needs somewhere to live in Ho Chi Minh City:')
      // The city's own price data sits in the same line as where to find a home.
      expect(body).toMatch(/Start at \[Rentals\]\(https:\/\/eno\.vn\/c\/rentals\)\. For what rent costs in Ho Chi Minh City by district and size, see the \[HCMC Rent Index\]\(https:\/\/eno\.vn\/hcmc-rent-index\)/)
      // Hanoi and Da Nang may be NAMED (with their real counts), but never as places with housing.
      expect(body).not.toMatch(/live in [^\n]*(Hanoi|Da Nang)/)
      expect(body).toContain('Hanoi 269 (rentals: 0)')
      expect(body).toContain('Da Nang 4 (rentals: 0)')
    })

    it('advertises no motorbikes and no moving sales while there are none', async () => {
      const body = await bodyOf()
      // The one exception is the guide index naming the HCMC motorbike-RENTAL hub by its own URL
      // (src/lib/expat-guides.ts, 2026-09-29): a registry line, not a claim about for-sale stock, and
      // the hub itself goes noindex when it has nothing live. The two Teach in Vietnam guides about getting around
      // and the licence are the same kind of line (2026-10-11). So is a guide a person approved (src/lib/guides, 2026-11-05),
      // matched as the whole line the registry writes, so no other wording can ride along with its link. Everything else stays banned.
      const approved = new Set(GUIDES.map((e) => `- [${guideLabel(e)}](https://eno.vn${guidePath(e)}): ${guideBlurb(e)}`))
      const claims = body.split('\n').filter((l) => !approved.has(l) && !/\]\(https:\/\/eno\.vn\/(motorbike-rental-ho-chi-minh-city|thue-xe-may-tphcm|teach-in-vietnam\/(getting-around-ho-chi-minh-city|motorbike-licence-in-vietnam-for-foreigners))\)/.test(l)).join('\n')
      expect(claims).not.toMatch(/motorbike/i)
      expect(body).not.toMatch(/moving[ -]sale/i)
    })

    it('no longer tells agents to avoid new goods (57,074 new electronics were live)', async () => {
      expect(await bodyOf()).not.toMatch(/new-goods retail/)
    })

    it('says posting is currently free, and where that is written down', async () => {
      const body = await bodyOf()
      expect(body).toContain('Browsing and posting are currently free.')
      expect(body).toContain('see Article 8 of the [Operating Regulations](https://eno.vn/regulations) and [pricing.md](https://eno.vn/pricing.md).')
    })

    it('says linked listings link to their source instead of implying in-app chat for all', async () => {
      const body = await bodyOf()
      expect(body).toContain('101,000 of 103,966 live listings are linked from source sites')
      // The home feed's own count (in-app-listing.ts), never live − linked: the "Buy at <shop>" rows are left out too (2026-12-27).
      expect(body).toContain("The home page's default feed shows only listings dealt on eno.vn: it leaves out linked listings and the shops whose items are bought on the shop's own site, so the count it shows is 2,500, not 103,966.")
      // "Partner" means a signed agreement since 2026-10-01; no linked source is called one (review P2).
      expect(body).not.toMatch(/partner sites?\b/i)
      expect(body).toContain('links to the original posting')
    })

    // ⛔ The owner removed "enquiries and viewings are handled there, not by eno" on 2026-09-25, and a linked listing has its
    // own page. (The renters' availability check this file also stated was removed on 2026-11-25: it is never claimed again.)
    it('never says a linked listing is handled at, or opens on, its source — nor claims the removed availability check', async () => {
      const body = await bodyOf()
      expect(body).not.toMatch(/enquiries go there|answered on the site|opens? on the site (it|they) came from/)
      expect(body).not.toMatch(/checks availability|availability check/i)
    })

    it('claims no price on every listing, and dates its counts', async () => {
      const body = await bodyOf()
      expect(body).not.toContain('Every listing shows its asking price')
      expect(body).toMatch(/counts are as of \d{4}-\d{2}-\d{2} \d{2}:\d{2} ICT \(\d{2}:\d{2} UTC\)\. eno\.vn builds this file on every request from counts at most 10 minutes old; a copy dated earlier than that came from a cache, so fetch it again\./)
    })
  })

  // Owner 2026-12-08: an agent read "54 jobs" when there were 18. The file was ISR for a day and edge-cached for a week; the
  // first visitor after a quiet spell got the old copy. Now it is built per request and a CDN may keep it five minutes.
  describe('live counts, never a stale day-old copy', () => {
    it('/llms.txt and /llms-full.txt are force-dynamic, with no revalidate window', async () => {
      const index = await import('./route')
      const full = await import('../md/llms-full/route')
      for (const mod of [index, full] as Record<string, unknown>[]) {
        expect(mod.dynamic).toBe('force-dynamic')
        expect(mod.revalidate).toBeUndefined()
      }
    })

    it('says a CDN may keep them five minutes, never the section files\' day and week', async () => {
      const { LLMS_LIVE_HEADERS, LLMS_HEADERS, llmsIndexResponse, fullLlms } = await load()
      expect(LLMS_LIVE_HEADERS['cache-control']).toBe('no-cache')
      expect(llmsIndexResponse().headers.get('cache-control')).toBe(LLMS_LIVE_HEADERS['cache-control'])
      expect(fullLlms().headers.get('cache-control')).toBe(LLMS_LIVE_HEADERS['cache-control'])
      expect(LLMS_HEADERS['cache-control']).toContain('s-maxage=86400')
    })

    it('stamps the counts in Vietnam time to the minute, with UTC beside it', async () => {
      const { countsStamp } = await load()
      expect(countsStamp(Date.UTC(2026, 11, 8, 6, 42, 30))).toBe('2026-12-08 13:42 ICT (06:42 UTC)')
      // Past 17:00 UTC it is already the next day in Vietnam.
      expect(countsStamp(Date.UTC(2026, 11, 8, 17, 5))).toBe('2026-12-09 00:05 ICT (17:05 UTC)')
    })
  })

  it('lists only categories with stock, with their live counts, largest first', async () => {
    const body = await bodyOf()
    const section = body.split('## Categories')[1].split('## Guides')[0]
    // Second-hand focus (2026-10-03): the electronics left are used stock.
    expect(section).toContain('- [Electronics](https://eno.vn/c/electronics): second-hand phones, laptops, cameras and accessories — 63,932 live listings.')
    expect(section.indexOf('/c/electronics')).toBeLessThan(section.indexOf('/c/rentals'))
    // One listing is "1 live listing", not "1 live listings".
    expect(section).toMatch(/\/c\/teachers\)[^\n]* — 1 live listing\.\n?/)
    expect(section).not.toContain(' — 1 live listings')
    expect(section).not.toContain('/c/moving-sale')
    expect(section).not.toContain('/c/community-events')
  })

  // ⛔ SECOND-HAND FOCUS, 2026-10-03: the retired shelves are not offered — pets, books and hobbies are out of every
  // browse surface (src/lib/retired-categories.ts) — and the services blurb no longer names the AppleCare+/Samsung
  // Care+ plans that were CellphoneS products. Vehicles is a shelf again (owner, 2026-10-17), listed like any other.
  it('lists no retired shelf, whatever its count, and no device protection plans', async () => {
    const section = (await bodyOf()).split('## Categories')[1].split('## Guides')[0]
    for (const slug of ['pets', 'books-stationery', 'hobbies-sports']) expect(section, slug).not.toContain(`/c/${slug})`)
    expect(section).toContain('/c/vehicles)')
    expect(section).toContain('- [Services](https://eno.vn/c/services): eSIMs, SIM cards and expat services')
    expect(section).not.toMatch(/protection plan/i)
  })

  // Bun on macOS reads the SYSTEM ICU (78.1 measured 2026-12-21), which names zh-Hans "Chinese, Simplified"; Bun on Linux (the
  // server, CI) bundles ICU 79 and Node bundles its own, and both say "Simplified Chinese". The text is pinned to what the server
  // prints, so a Mac running Bun cannot judge it: CI does.
  it.skipIf(process.platform === 'darwin' && !!process.versions.bun)('names every interface language in English, and says listings are translated only into some', async () => {
    const body = await bodyOf()
    expect(body).toContain(
      '- Languages: the interface is available in English, Vietnamese, Simplified Chinese, Traditional Chinese, Korean, Japanese, Russian, Khmer, Malay, Thai, French, Hindi, Filipino, Indonesian, Lao, German, Polish, Tamil, Spanish, Burmese, Turkish, Arabic and Hebrew.',
    )
    expect(body).toContain('The interface is available in 23 languages. Listings posted since 2 December 2026 are machine-translated into all 23 as well.')
    expect(body).toContain('chat is machine-translated, and listings posted since 2 December 2026 are in all of them too.')
    expect(body).not.toMatch(/\b11\b[^\n]{0,20}(of them|languages)/)
  })

  it('states the operator only from the registry, and only once registered', async () => {
    const { COMPANY, OPERATOR_REGISTERED } = await import('@/lib/site-legal')
    const body = await bodyOf()
    if (OPERATOR_REGISTERED) {
      expect(body).toContain(`${COMPANY.nameEn} (${COMPANY.name}), business registration no. ${COMPANY.erc}`)
    } else {
      expect(body).not.toContain(COMPANY.erc)
    }
  })

  it('⛔ the root stays a navigation index under 30,000 characters and points at the guide files (ora.ai, 2026-11-15)', async () => {
    h.facts = MEASURED // with the live counts, the size production serves (commit gate, opus)
    expect((await bodyOf()).length).toBeLessThan(30_000)
    h.facts = null
    const body = await bodyOf()
    expect(body.length).toBeLessThan(30_000)
    expect(body).toContain('(https://eno.vn/guides/llms.txt)')
    expect(body).toContain('(https://eno.vn/llms-full.txt)')
    const { marketplaceGuidesBody } = await load()
    const [{ MARKETPLACE_GUIDES }, { PHONE_GUIDES }] = await Promise.all([import('@/lib/expat-guides'), import('@/lib/phone-guides')])
    const guidesFile = marketplaceGuidesBody()
    expect(guidesFile.startsWith('# ')).toBe(true)
    for (const g of [...MARKETPLACE_GUIDES, ...PHONE_GUIDES]) expect(guidesFile).toContain(`[${g.label}](https://eno.vn/${g.slug})`)
    // The full file is the index with the guides inline: every line of the index's other sections is in it.
    const full = await fullBodyOf()
    expect(full.length).toBeGreaterThan(body.length)
    expect(full.split('## For developers and agents')[1]).toBe(body.split('## For developers and agents')[1])
  })

  it('the three new files answer: /llms-full.txt, /guides/llms.txt and /teach-in-vietnam/llms.txt (whenever the index links it)', async () => {
    vi.resetModules()
    const [full, guides, teach, { GET }] = await Promise.all([
      import('../md/llms-full/route'), import('../md/llms-guides/route'), import('../md/llms-teach/route'), import('./route'),
    ])
    const fullRes = full.GET()
    expect(fullRes.status).toBe(200)
    expect(fullRes.headers.get('content-type')).toBe('text/plain; charset=utf-8')
    expect((await fullRes.text()).startsWith('# eno.vn')).toBe(true)
    const g = guides.GET()
    expect(g.status).toBe(200)
    expect(await g.text()).toContain('## Guides')
    const index = await GET().text()
    const t = teach.GET()
    // Always linked, always 200 (commit gate, codex + opus: the index and the file sit in separate caches, so a
    // "linked only when released" rule could link a cached 404) — an empty library says so in the file instead.
    expect(index).toContain('(https://eno.vn/teach-in-vietnam/llms.txt)')
    expect(t.status).toBe(200)
  })

  it('lists every marketplace and phone guide (in /llms-full.txt), marks the Vietnamese ones, and each one has a page', async () => {
    const [{ MARKETPLACE_GUIDES }, { PHONE_GUIDES }] = await Promise.all([import('@/lib/expat-guides'), import('@/lib/phone-guides')])
    const body = await fullBodyOf()
    const guides = body.split('## Guides')[1].split('## For developers and agents')[0]
    for (const g of [...MARKETPLACE_GUIDES, ...PHONE_GUIDES]) {
      expect(guides).toContain(`[${g.label}](https://eno.vn/${g.slug})${g.lang === 'vi' ? ' (Vietnamese)' : ''}: `)
      // ⛔ A GUIDE ADVERTISED TO AGENTS MUST RESOLVE. The registries have no existence test of their
      // own for marketplace guides, and a page.tsx is what makes the slug a route on this edition.
      expect(existsSync(join(process.cwd(), 'src/app/[lang]', g.slug, 'page.tsx')), `${g.slug} has no page.tsx`).toBe(true)
    }
  })

  /**
   * eno.vn's own data, each page with its file (d1-spec §13: the Rent Index CSV was missing here): an agent asked for HCMC
   * rents, or for what a teacher keeps after rent, should find the open files without scraping a page.
   */
  it('lists the MCP server page, the versioning policy and the API catalogue under developers, each a real route', async () => {
    const body = await bodyOf()
    const dev = body.split('## For developers and agents')[1]
    expect(dev).toContain('[eno Agentic Commerce, the MCP server](https://eno.vn/developers/mcp)')
    expect(dev).toContain('[Versioning and deprecation policy](https://eno.vn/developers/versioning)')
    expect(dev).toContain('[API catalogue](https://eno.vn/.well-known/api-catalog)')
    expect(dev).toContain('[eno-vn CLI](https://eno.vn/developers/cli)')
    for (const page of ['developers/mcp', 'developers/cli', 'developers/versioning']) {
      expect(existsSync(join(process.cwd(), 'src/app/[lang]', page, 'page.tsx')), page).toBe(true)
    }
    expect(existsSync(join(process.cwd(), 'src/app/api/well-known/api-catalog/route.ts'))).toBe(true)
  })

  it('links the sandbox-only OpenAPI document under developers, a real route (2026-12-10: the full one is past a fetch tool\'s cut)', async () => {
    const dev = (await bodyOf()).split('## For developers and agents')[1]
    expect(dev).toContain('[Sandbox OpenAPI](https://eno.vn/api/v1/sandbox/openapi.json)')
    expect(existsSync(join(process.cwd(), 'src/app/api/v1/sandbox/openapi.json/route.ts'))).toBe(true)
  })

  it('lists the data pages and both CSVs under Data feeds, each as a link', async () => {
    const body = await bodyOf()
    const feeds = body.split('## Data feeds')[1].split('## Notes')[0]
    for (const href of [
      'https://eno.vn/hcmc-rent-index', 'https://eno.vn/hcmc-rent-index.csv',
      'https://eno.vn/hcmc-teacher-cost-pay-index', 'https://eno.vn/hcmc-teacher-cost-pay-index.csv',
    ]) expect(feeds).toContain(`](${href})`)
    expect(feeds).toContain('[HCMC Teacher Cost & Pay Index](https://eno.vn/hcmc-teacher-cost-pay-index) — monthly editions')
  })

  it('follows the shelf: a city, a motorbike or a moving sale appears the day stock does', async () => {
    h.facts = {
      ...MEASURED,
      motorbikes: 3,
      byCategory: { ...MEASURED.byCategory, 'moving-sale': 2 },
      byCity: { ...MEASURED.byCity, hanoi: { ...MEASURED.byCity.hanoi, rentals: 12 } },
    }
    const body = await bodyOf()
    expect(body).toContain('- Someone needs somewhere to live in Ho Chi Minh City or Hanoi:')
    expect(body).toContain('a motorbike')
    expect(body).toContain('[Moving sales](https://eno.vn/c/moving-sale)')
  })

  it('names how trust works, and that a person decides a report (AI content check 2026-11-29)', async () => {
    const body = await bodyOf()
    expect(body).toContain('- [How trust works](https://eno.vn/trust):')
    expect(body).toContain('how a report opens a private case that a person on eno\'s team decides')
  })

  it('⚠️ WITHOUT FACTS IT SAYS LESS, NEVER SOMETHING FALSE', async () => {
    h.facts = null
    const body = await bodyOf()
    expect(h.calls).toBe(1)
    // No count-dependent claim survives an outage…
    expect(body).not.toContain('- Where:')
    expect(body).not.toContain('live listings')
    expect(body).not.toContain('Someone needs somewhere to live')
    expect(body).not.toContain('For what rent costs')
    expect(body).not.toContain('/c/property')
    expect(body).toContain('- Browse every category from the [home page](https://eno.vn/).')
    // …and the facts that do not depend on stock are all still there.
    expect(body).toContain('Browsing and posting are currently free.')
    expect(body).toContain('## Guides')
    expect(body).toContain('Do not use eno.vn for:')
  })

  it('stops saying "free" the moment the fee flag does', async () => {
    vi.doMock('@/lib/site-identity', async (importOriginal) => ({
      ...(await importOriginal<typeof import('@/lib/site-identity')>()),
      POSTING_IS_FREE: false,
    }))
    try {
      const body = await bodyOf()
      expect(body).not.toMatch(/free/i)
    } finally {
      vi.doUnmock('@/lib/site-identity')
    }
  })
})

describe('/llms.txt on the services edition', () => {
  beforeEach(() => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'services')
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://www.eno.forum')
    h.facts = MEASURED
  })

  it('⛔ INTRODUCES ITSELF AS eno.forum — the bug this route was created to fix', async () => {
    const body = await bodyOf()
    expect(body).toContain('# eno.forum')
    expect(body).not.toContain('# eno.vn')
  })

  it('⛔ LINKS ONLY TO ITS OWN ORIGIN, never the marketplace', async () => {
    // A stale https://eno.vn/... link here would hand agents to the other licensed entity.
    const body = await bodyOf()
    expect(body).not.toMatch(/https:\/\/eno\.vn/)
  })

  it('⛔ glues no punctuation to a URL', async () => {
    expectNoGluedPunctuation(await bodyOf())
  })

  it('makes no stock claim and reads no counts — the marketplace facts are not its facts', async () => {
    const body = await bodyOf()
    expect(h.calls).toBe(0)
    expect(body).not.toContain('live listings')
  })

  it('lists its own guides only — never the forum copies of the marketplace guides', async () => {
    const [{ EXPAT_GUIDES, MARKETPLACE_GUIDES }, { PHONE_GUIDES }] = await Promise.all([import('@/lib/expat-guides'), import('@/lib/phone-guides')])
    const body = await bodyOf()
    for (const g of EXPAT_GUIDES) expect(body).toContain(`[${g.label}](https://www.eno.forum/${g.slug}): ${g.blurb}`)
    for (const g of [...MARKETPLACE_GUIDES, ...PHONE_GUIDES]) expect(body).not.toContain(`/${g.slug})`)
  })

  it('names neither data page: the Rent Index and the Teacher Cost & Pay Index are marketplace only', async () => {
    const body = await bodyOf()
    expect(body).not.toContain('hcmc-rent-index')
    expect(body).not.toContain('hcmc-teacher-cost-pay-index')
  })

  it('⛔ claims nothing is free — POSTING_IS_FREE is the marketplace\'s rule, not this edition\'s', async () => {
    // eno.forum sells paid services and its /about carries no Cost row (about-page.test.tsx).
    expect(await bodyOf()).not.toMatch(/\bfree\b/i)
  })
})
