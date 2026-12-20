import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { ReactElement } from 'react'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import type { ArticleContent } from '@/components/marketplace/seo-article'
import { TEACH_GUIDES, guideDates, isLive, teachPath } from '@/lib/teach-guides/registry'
import { fitsDescription, fitsTitle } from '@/lib/meta-description'

/**
 * A guide page's robots meta (teacher visibility plan §3a item 16, Google Discover): every live guide allows a large image
 * preview, by the one directive that does (src/lib/teach-guides/robots.ts), and says nothing about index or follow — both
 * stay the default they were with no robots meta. A guide that is not live keeps its noindex 404. Its preview is its own
 * share card (item 16's other half, share-cards.ts). The page's chrome and renderer are stand-ins; the registry and the
 * guides are the real ones.
 */
const h = vi.hoisted(() => ({
  now: new Date('2026-10-18T05:00:00Z'),
  /** What districtLinksAsText answers, and the guides it was asked about. */
  empty: new Set<string>(),
  asked: [] as unknown[],
  /** The in-text link rule the page hands the guide body. */
  isLiveHref: null as ((href: string) => boolean) | null,
  /** The options the page hands the guide body. */
  sectionOpts: null as { figures?: boolean } | null,
}))
vi.mock('@/lib/teach-guides/request-clock', () => ({ requestNow: () => h.now }))
vi.mock('@/lib/teach-guides/district-links', () => ({
  districtLinksAsText: async (g: unknown) => {
    h.asked.push(g)
    return h.empty
  },
}))
vi.mock('@/components/marketplace/seo-article', () => ({ SeoArticle: () => null }))
vi.mock('@/components/marketplace/teach-guide-body', async () => ({
  // The real constant: the profile-button test below checks the value the pages actually share.
  TEACH_PROFILE_CTA: (await vi.importActual<typeof import('@/components/marketplace/teach-guide-body')>('@/components/marketplace/teach-guide-body')).TEACH_PROFILE_CTA,
  TeachKeyPoints: () => null,
  TeachDataLink: () => null,
  TeachNextStep: () => null,
  GuideFigure: () => null,
  teachGuideSections: (_g: unknown, isLiveHref: (href: string) => boolean, _lang: unknown, opts: { figures?: boolean }) => {
    h.isLiveHref = isLiveHref
    h.sectionOpts = opts
    return []
  },
}))

// The day every registered guide is live — the latest wave or re-approval day, as hub-page.test.tsx computes it.
const LIVE = new Date(`${TEACH_GUIDES.flatMap((e) => [e.published, e.reviewed ?? e.published]).sort().at(-1)}T05:00:00Z`)
// Before the first wave: no guide is live.
const BEFORE = new Date('2026-10-01T05:00:00Z')

// The first import pulls the registry and all 41 guides' content (parsed and digest-checked at load) — slow cold.
vi.setConfig({ testTimeout: 30_000 })

type Page = typeof import('./page')
let page: Page

beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  page = await import('./page')
})
// The edition is read once, at import; give the worker its environment back for the next file.
afterAll(() => {
  vi.unstubAllEnvs()
})

function metadata(slug: string, now: Date, lang = 'en') {
  h.now = now
  return page.generateMetadata({ params: Promise.resolve({ lang, slug }) })
}

describe('a guide page’s robots meta: max-image-preview:large, index and follow as they were', () => {
  it('every live guide allows a large image preview and states nothing else', async () => {
    const live = TEACH_GUIDES.filter((e) => isLive(e, LIVE))
    expect(live).toHaveLength(TEACH_GUIDES.length)
    for (const e of live) {
      const m = await metadata(e.slug, LIVE)
      expect(m.robots, e.slug).toEqual({ 'max-image-preview': 'large' })
      expect(m.alternates?.canonical, e.slug).toBe(teachPath(e.slug))
    }
  })

  it('the Vietnamese render carries the same metadata as the English one', async () => {
    const slug = TEACH_GUIDES[0].slug
    expect(await metadata(slug, LIVE, 'vi')).toEqual(await metadata(slug, LIVE, 'en'))
  })

  it('a guide before its release day, and a slug that is no guide, stay noindex 404s', async () => {
    expect((await metadata(TEACH_GUIDES[0].slug, BEFORE)).robots).toEqual({ index: false })
    expect((await metadata('no-such-guide', LIVE)).robots).toEqual({ index: false })
  })
})

describe('a guide previews as its own share card (plan §3a item 16, share-cards.ts)', () => {
  it('og:image is the guide’s 1200x630 card — url, size and alt — and twitter:image the same card', async () => {
    for (const e of TEACH_GUIDES) {
      const m = await metadata(e.slug, LIVE)
      const url = `/og/teach-in-vietnam/${e.slug}/1200x630.png`
      expect(m.openGraph?.images, e.slug).toEqual([{ url, width: 1200, height: 630, alt: `${e.label} — Teach in Vietnam, eno.vn` }])
      expect(m.twitter?.images, e.slug).toEqual([{ url, alt: `${e.label} — Teach in Vietnam, eno.vn` }])
    }
  })

  it('the page hands the Article JSON-LD its card in Google’s three shapes, 16x9, 4x3, 1x1 (seo-article.image.test.tsx makes them absolute)', async () => {
    h.now = LIVE
    const slug = TEACH_GUIDES[0].slug
    const el = (await page.default({ params: Promise.resolve({ lang: 'en', slug }) })) as ReactElement<{ content: ArticleContent }>
    expect(el.props.content.image).toEqual(['1200x675', '1200x900', '1200x1200'].map((s) => `/og/teach-in-vietnam/${slug}/${s}.png`))
  })
})

describe('a person is named only with a current approval on record (gate 2026-12-21)', () => {
  it('a reviewed guide hands the article its approval day; one changed since its review, or never reviewed, hands none', async () => {
    h.now = LIVE
    for (const e of TEACH_GUIDES) {
      const el = (await page.default({ params: Promise.resolve({ lang: 'en', slug: e.slug }) })) as ReactElement<{ content: ArticleContent }>
      const want = e.reviewed && e.reviewed >= (guideDates(e).updated ?? '') ? e.reviewed : undefined
      expect(el.props.content.approved?.on, e.slug).toBe(want)
      if (want) expect(el.props.content.approved?.how, e.slug).toBe('/how-we-make-guides')
    }
  })
})

describe('within a search result, the share card whole (Seobility crawl 4, 2026-11-25: 26 titles past 580 px)', () => {
  it('every guide’s title and description fit a result; its share card keeps the full title and description', async () => {
    for (const e of TEACH_GUIDES) {
      const m = await metadata(e.slug, LIVE)
      const title = String(m.title)
      const description = String(m.description)
      expect(fitsTitle(title), e.slug).toBe(true)
      expect(fitsDescription(description), e.slug).toBe(true)
      const og = m.openGraph as { title: string; description: string }
      // The guide's title and the site's name exactly once: never doubled, never dropped.
      expect(og.title.split(' | eno.vn'), e.slug).toEqual([expect.any(String), ''])
      expect(og.title.startsWith(title.replace(/ \| eno\.vn$/, '')), e.slug).toBe(true)
      expect(og.description.length, e.slug).toBeGreaterThanOrEqual(description.replace(/…$/, '').length)
      expect(og.description.startsWith(description.replace(/…$/, '')), e.slug).toBe(true)
    }
  })
})

describe('in-text district links: only while the district page is at the indexing floor', () => {
  it('a district it answers renders as text, fragment or not; another district, a site page and a live guide stay links', async () => {
    h.now = LIVE
    h.empty = new Set(['/c/rentals/d2'])
    h.asked = []
    const slug = TEACH_GUIDES[0].slug
    await page.default({ params: Promise.resolve({ lang: 'en', slug }) })
    expect(h.asked).toHaveLength(1)
    const live = h.isLiveHref!
    expect([live('/c/rentals/d2'), live('/c/rentals/d2#rent')]).toEqual([false, false])
    expect([live('/c/rentals/d1'), live('/schools'), live(teachPath(TEACH_GUIDES[1].slug))]).toEqual([true, true, true])
  })
})

/**
 * The "Data" line (2026-10-21): the two guides the HCMC Teacher Cost & Pay Index restates — the salary guide's take-home
 * table, the cost-of-living guide's rents — link it under their key points; no other guide does. Component code only: the
 * guides' JSON, and so their review digests, are untouched.
 */
describe('the "Data" line under the key points', () => {
  type Lede = { props: { content: { ledeRow: { props: { children: unknown } } } } }
  const dataLinks = async (slug: string) => {
    h.now = LIVE
    const el = (await page.default({ params: Promise.resolve({ lang: 'en', slug }) })) as unknown as Lede
    return ([el.props.content.ledeRow.props.children].flat(2) as ({ props?: { href?: string; label?: string } } | false)[])
      .filter((k): k is { props: { href: string; label: string } } => !!k && k.props?.href === '/hcmc-teacher-cost-pay-index')
      .map((k) => k.props.label)
  }
  const D1_GUIDES = ['english-teacher-salary-in-vietnam', 'cost-of-living-in-ho-chi-minh-city-for-teachers']

  it.each(D1_GUIDES)('%s links the index, by its own name', async (slug) => {
    expect(await dataLinks(slug)).toEqual(['HCMC Teacher Cost & Pay Index'])
  })

  it('no other guide carries it', async () => {
    for (const e of TEACH_GUIDES.filter((g) => !D1_GUIDES.includes(g.slug))) expect(await dataLinks(e.slug), e.slug).toEqual([])
  })
})

describe('its pictures (owner, 2026-12-09), approved in Reach and carried by scripts/carry-page-pictures.mjs', () => {
  it('the body places each figure after its section; the share card stays the guide\'s own', async () => {
    h.now = LIVE
    await page.default({ params: Promise.resolve({ lang: 'en', slug: TEACH_GUIDES[0].slug }) })
    expect(h.sectionOpts?.figures).toBe(true)
    const m = await metadata(TEACH_GUIDES[0].slug, LIVE)
    expect(JSON.stringify(m.openGraph?.images)).toContain('/og/teach-in-vietnam/')
  })
})

describe('no layout above these pages sets an index rule', () => {
  // Next REPLACES a parent segment's `robots` with the page's own (it does not merge them), so a sitewide index rule added to
  // a layout later — a noindex for a preview host, a googleBot block — would silently skip the hub and every guide, which set
  // TEACH_ROBOTS. The ONE robots a layout may set is SITE_ROBOTS (src/lib/site-robots.ts, 2026-12-06), whose only key is the
  // preview directive TEACH_ROBOTS carries too, so the replacement loses nothing. Anything else fails here first (in any
  // segment above these pages, a layout added later included), so the two get merged.
  const app = fileURLToPath(new URL('../../../', import.meta.url))
  const layouts = ['', '[lang]/', '[lang]/teach-in-vietnam/', '[lang]/teach-in-vietnam/[slug]/']
    .flatMap((dir) => ['tsx', 'ts', 'jsx', 'js'].map((ext) => `${app}${dir}layout.${ext}`))
    .filter((f) => existsSync(f))
  it('the layouts above the hub and the guides are found', () => {
    expect(layouts.map((f) => f.slice(app.length))).toEqual(['[lang]/layout.tsx'])
  })
  it.each(layouts.map((f) => [f.slice(app.length), f]))('%s sets no robots but SITE_ROBOTS', (_, file) => {
    // Comments out, and the one import of the constant (its module path says "site-robots"), then every `robots` left
    // must be the key set to SITE_ROBOTS.
    // A layout that names SITE_ROBOTS must take it from that module, not declare its own (Opus, diff review). A source check
    // only: a value built in a helper the layout imports, or a key hidden on a line the comment stripping eats, is beyond it.
    const raw = readFileSync(file, 'utf8')
    const IMPORT = /^import \{ SITE_ROBOTS \} from ["']@\/lib\/site-robots["'];?$/m
    if (/\bSITE_ROBOTS\b/.test(raw)) expect(raw).toMatch(IMPORT)
    const code = raw.replace(/\/\*[\s\S]*?\*\/|\/\/.*$/gm, '').replace(IMPORT, '')
    expect(code).not.toMatch(/\b(?:const|let|var|function)\s+SITE_ROBOTS\b/)
    const uses = code.match(/\brobots\b[^,\n}]*/g) ?? []
    expect(uses.map((u) => u.trim()).filter((u) => !/^robots:\s*SITE_ROBOTS$/.test(u))).toEqual([])
  })
  it('SITE_ROBOTS is the preview directive alone, the same one TEACH_ROBOTS sets', async () => {
    const { SITE_ROBOTS } = await import('@/lib/site-robots')
    const { TEACH_ROBOTS } = await import('@/lib/teach-guides/robots')
    expect(SITE_ROBOTS).toEqual({ 'max-image-preview': 'large' })
    expect(TEACH_ROBOTS).toEqual(SITE_ROBOTS)
  })
})

/**
 * THE GUIDE'S WAY IN UNDER ITS KEY POINTS (UI climb 2026-11-09, phone UX hunt): every guide but the leaving checklist carries the
 * section's one brand button, the free teacher profile, where SeoArticle draws `cta` (under the lede row). Not repeated at the
 * end, where TeachNextStep already leads with the same profile.
 */
describe('the profile button under the key points', () => {
  const ctaOf = async (slug: string) => {
    h.now = LIVE
    const el = (await page.default({ params: Promise.resolve({ lang: 'en', slug }) })) as ReactElement<{ content: ArticleContent }>
    return el.props.content.cta
  }

  it('every guide but the leaving checklist carries it, without repeatAtEnd (TeachNextStep already closes on it)', async () => {
    for (const e of TEACH_GUIDES) {
      const cta = await ctaOf(e.slug)
      if (e.slug === 'leaving-vietnam-checklist-for-teachers') expect(cta, e.slug).toBeUndefined()
      // Exact: an added `repeatAtEnd: true` fails here.
      else expect(cta, e.slug).toEqual({ href: 'https://teacher.eno.vn', label: 'Make a free teacher profile' })
    }
  })

  it('a Vietnamese reader gets the same English button: the guide is an English article (content.lang), chrome and all', async () => {
    h.now = LIVE
    const slug = TEACH_GUIDES[0].slug
    const el = (await page.default({ params: Promise.resolve({ lang: 'vi', slug }) })) as ReactElement<{ content: ArticleContent }>
    expect(el.props.content.lang).toBe('en')
    expect(el.props.content.cta).toEqual(await ctaOf(slug))
  })

  it('the leaving checklist is a live guide (the exception names a real page)', () => {
    expect(TEACH_GUIDES.some((e) => e.slug === 'leaving-vietnam-checklist-for-teachers')).toBe(true)
  })
})
