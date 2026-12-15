import { existsSync, readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { EXPAT_GUIDES, EXPAT_GUIDE_PATHS, expatGuidesExcept, guideDates, marketplaceGuideAlternates, MARKETPLACE_GUIDES, marketplaceGuidesExcept } from './expat-guides'
import { PHONE_GUIDES } from './phone-guides'

/**
 * THE ARRIVAL GUIDES — two guarantees that nothing else in the toolchain can check.
 *
 * ⚠️ ONE: THE ROUTES MUST BE SERVICES-ONLY, AND "IS IT `.svc.`?" IS A FILENAME QUESTION. Both guides
 * name the e-visa, evisa.gov.vn and the licensed partner in their prose, so on eno.vn — a licensed
 * sàn TMĐT that may not mention the service — the route must not exist. `pageExtensions` in
 * next.config.ts delivers that from the FILENAME alone, which means a rename from `page.svc.tsx` to
 * `page.tsx` ships the vocabulary in the licensed image while looking like a tidy-up in the diff.
 * scripts/edition-lint.mjs Rule B catches it from the other direction (the tree is in its list); this
 * catches it from the registry's, so removing either guard still leaves one.
 *
 * ⚠️ TWO: THE REGISTRY'S VALUES MUST STAY VOCABULARY-FREE. src/app/sitemaps/pages.xml/build.ts imports
 * `EXPAT_GUIDE_PATHS` and compiles on BOTH editions, so every string in this module lands in
 * eno.vn's server bundle. That is fine precisely because none of them says "visa" — and it stops
 * being fine the first time somebody writes a more descriptive blurb. The module header states the
 * rule; this is what makes it hold.
 */

// Comments legitimately discuss the service; only the VALUES are constrained.
const decomment = (s: string) => s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(^|[^:])\/\/.*$/gm, '$1')

describe('expat guides registry', () => {
  it('holds at least two guides, so nothing below passes vacuously', () => {
    expect(EXPAT_GUIDES.length).toBeGreaterThanOrEqual(2)
    expect(EXPAT_GUIDE_PATHS.length).toBe(EXPAT_GUIDES.length)
  })

  it.each(EXPAT_GUIDES.map((g) => [g.slug]))('%s is a FORUM-ONLY route (page.forum.svc.tsx)', (slug) => {
    const dir = `src/app/[lang]/${slug}`
    expect(
      existsSync(`${dir}/page.forum.svc.tsx`),
      `${dir}/page.forum.svc.tsx does not exist — the guide is in the registry and in the sitemap, but there is no route`,
    ).toBe(true)
    expect(
      existsSync(`${dir}/page.tsx`),
      `${dir}/page.tsx exists — a MARKETPLACE build would compile it, putting e-visa and partner vocabulary in the licensed image`,
    ).toBe(false)
  })

  it.each(EXPAT_GUIDES.map((g) => [g.slug, g]))('%s carries link text and a blurb', (_slug, guide) => {
    const g = guide as (typeof EXPAT_GUIDES)[number]
    expect(g.label).toBeTruthy()
    expect(g.blurb).toBeTruthy()
    // Anchor text is the payload — a bare URL or "read more" passes no signal.
    expect(g.label).not.toMatch(/^https?:|read more|click here/i)
  })

  it('no value in the module mentions the service, because the sitemap imports it on both editions', () => {
    const values = decomment(readFileSync('src/lib/expat-guides.ts', 'utf8'))
    expect(values, 'src/lib/expat-guides.ts leaks services vocabulary outside its comments').not.toMatch(
      /visa|passport|VietKite|PayPal|itinerary|thị thực|hộ chiếu/i,
    )
  })

  it('the sitemap submits the guides, and only on the services edition', () => {
    // /sitemap.xml became an index on 2026-09-24; every non-listing URL moved to this child.
    const sitemap = readFileSync('src/app/sitemaps/pages.xml/build.ts', 'utf8')
    // ⚠️ IMPORTED, NOT RETYPED — the same failure this registry exists to prevent. A sitemap that
    // hard-coded these two paths would silently stop covering the third guide.
    expect(sitemap).toMatch(/EXPAT_GUIDE_PATHS/)
    // ⚠️ THE EMISSION HAS TO SIT INSIDE AN `IS_SERVICES` BRANCH. These are `.svc.` routes, so
    // submitting them from eno.vn would be asking Google to index two 404s — and the sitemap is not
    // a passive document, it is the site actively requesting indexation.
    //
    // Checked by looking at the text immediately BEFORE the `for … of EXPAT_GUIDE_PATHS` loop rather
    // than by parsing: a brace-matching regex over this file is more likely to be wrong than the
    // code it checks. The window is small enough that only the loop's own guard can satisfy it.
    const loopAt = sitemap.indexOf('of EXPAT_GUIDE_PATHS')
    expect(loopAt, 'the sitemap imports EXPAT_GUIDE_PATHS but never iterates it').toBeGreaterThan(0)
    expect(sitemap.slice(Math.max(0, loopAt - 200), loopAt)).toContain('if (IS_SERVICES)')
  })

  it('excludes the current guide from its own related list', () => {
    const first = EXPAT_GUIDES[0].slug
    expect(expatGuidesExcept(first).map((g) => g.href)).not.toContain(`/${first}`)
    expect(expatGuidesExcept().length).toBe(EXPAT_GUIDES.length)
  })
})

describe('marketplace guide hreflang', () => {
  it('every pair is RECIPROCAL — a one-way pair is ignored by Google outright', () => {
    for (const g of MARKETPLACE_GUIDES) {
      if (!g.pair) continue
      const other = MARKETPLACE_GUIDES.find((x) => x.slug === g.pair)
      expect(other, `${g.slug} names pair ${g.pair}, which is not in the registry`).toBeTruthy()
      expect(other!.pair, `${other!.slug} does not point back at ${g.slug}`).toBe(g.slug)
      expect(g.lang, `${g.slug} has a pair but no lang`).toBeTruthy()
      expect(other!.lang, `${other!.slug} has a pair but no lang`).toBeTruthy()
      expect(other!.lang, `${g.slug} and ${other!.slug} are both ${g.lang}`).not.toBe(g.lang)
    }
  })

  it('both sides of a pair emit the SAME languages map', () => {
    // ⛔ THE POINT OF READING BOTH SIDES FROM ONE FUNCTION. Hand-written `alternates` in two page
    // files drift, and the drift is invisible: each page looks correct on its own.
    for (const g of MARKETPLACE_GUIDES) {
      if (!g.pair) continue
      const a = marketplaceGuideAlternates(g.slug)
      const b = marketplaceGuideAlternates(g.pair)
      expect(a.languages).toEqual(b.languages)
      expect(a.canonical).not.toBe(b.canonical)
    }
  })

  it('x-default points at the ENGLISH article, never the Vietnamese one', () => {
    // On a .vn domain, omitting x-default lets Google serve the Vietnamese page to everyone —
    // including the English-speaking audience this marketplace exists for.
    for (const g of MARKETPLACE_GUIDES) {
      if (!g.pair) continue
      const alt = marketplaceGuideAlternates(g.slug)
      expect(alt.languages!['x-default']).toBe(alt.languages!.en)
    }
  })

  it('an unpaired guide gets a bare canonical and NO languages map', () => {
    // Pointing a language at a page that does not exist is worse than declaring nothing.
    const unpaired = MARKETPLACE_GUIDES.find((g) => !g.pair)
    if (!unpaired) return
    const alt = marketplaceGuideAlternates(unpaired.slug)
    expect(alt.canonical).toBe(`/${unpaired.slug}`)
    expect('languages' in alt).toBe(false)
  })

  it('"Keep reading" never crosses languages', () => {
    for (const g of MARKETPLACE_GUIDES) {
      const lang = g.lang ?? 'en'
      for (const rel of marketplaceGuidesExcept(g.slug)) {
        const target = MARKETPLACE_GUIDES.find((x) => `/${x.slug}` === rel.href)!
        expect(target.lang ?? 'en', `${g.slug} links to ${target.slug} across languages`).toBe(lang)
      }
    }
  })
})

/**
 * ⛔ GUIDE DATES LIVE IN THE REGISTRY, AND THE PAGE READS THEM. Until 2026-09-29 every page typed its
 * own `published:` and none had an `updated:`, so thirteen guides rewritten on 2026-09-27 still told
 * Google `dateModified` = the day they first went up. A date in the registry is one the sitemap can
 * read too; a date in a page file is a second copy.
 */
describe('guide dates', () => {
  const ISO = /^\d{4}-\d{2}-\d{2}$/
  // ⚠️ "Today" in Vietnam (UTC+7), where the dates are written: a guide stamped with the local date
  // between 00:00 and 07:00 would otherwise read as a day in the future against UTC.
  const today = new Date(Date.now() + 7 * 3600_000).toISOString().slice(0, 10)
  const ALL = [
    ...EXPAT_GUIDES.map((g) => ({ g, file: `src/app/[lang]/${g.slug}/page.forum.svc.tsx` })),
    ...MARKETPLACE_GUIDES.map((g) => ({ g, file: `src/app/[lang]/${g.slug}/page.tsx` })),
    ...PHONE_GUIDES.map((g) => ({ g, file: `src/app/[lang]/${g.slug}/page.tsx` })),
  ]

  it('every slug is in exactly one registry, so guideDates() cannot pick the wrong entry', () => {
    const slugs = ALL.map(({ g }) => g.slug)
    expect(new Set(slugs).size).toBe(slugs.length)
  })

  it.each(ALL.map(({ g }) => [g.slug, g]))('%s: ISO dates, updated on or after published, none in the future', (_s, guide) => {
    const g = guide as (typeof ALL)[number]['g']
    expect(g.published).toMatch(ISO)
    expect(g.published <= today, `${g.slug} published ${g.published} is after today`).toBe(true)
    if (g.updated !== undefined) {
      expect(g.updated).toMatch(ISO)
      expect(g.updated >= g.published, `${g.slug} updated before it was published`).toBe(true)
      expect(g.updated <= today, `${g.slug} updated ${g.updated} is after today`).toBe(true)
    }
  })

  it.each(ALL.map(({ g, file }) => [g.slug, file]))('%s: the page reads its dates through guideDates(), never a typed date', (slug, file) => {
    const src = readFileSync(file, 'utf8')
    // A phone guide whose words are data (src/content/phone-guides, 2026-12-15) hands its slug to PhoneGuidePage, which spreads
    // guideDates(slug) itself (the next test): the page must name its own slug and type no date.
    if (/<PhoneGuidePage\b/.test(src)) {
      expect(src.match(/^const SLUG = '([a-z0-9-]+)'/m)?.[1], file).toBe(slug)
      expect([...src.matchAll(/<PhoneGuidePage\b[^>]*>/g)].every((m) => m[0].includes('slug={SLUG}')), `${file}: every PhoneGuidePage gets slug={SLUG}`).toBe(true)
      expect(decomment(src), `${file} still types a date of its own`).not.toMatch(/\b(published|updated):\s*'/)
      return
    }
    const call = src.match(/\.\.\.guideDates\((SLUG|'([a-z0-9-]+)')\)/)
    expect(call, `${file} does not spread guideDates(…) into its content`).not.toBeNull()
    // The argument must be THIS page's slug — a copied page that kept its source's slug would
    // otherwise publish the source's dates, and nothing else would notice.
    const arg = call![1] === 'SLUG' ? src.match(/^const SLUG = '([a-z0-9-]+)'/m)?.[1] : call![2]
    expect(arg).toBe(slug)
    expect(decomment(src), `${file} still types a date of its own`).not.toMatch(/\b(published|updated):\s*'/)
  })

  it('PhoneGuidePage reads the dates from the registry by the slug it is given, and a phone guide\'s JSON holds none', () => {
    const src = decomment(readFileSync('src/components/marketplace/phone-guide.tsx', 'utf8'))
    expect(src).toMatch(/\.\.\.guideDates\(slug\),/)
    expect(src).not.toMatch(/\b(published|updated):\s*'/)
    const schema = readFileSync('src/lib/phone-guides/schema.ts', 'utf8')
    expect(schema).toMatch(/\.strict\(\)\s*\.superRefine/)
    expect(decomment(schema)).not.toMatch(/\b(published|updated|lastChecked):/)
  })

  it('guideDates() returns the registry values, omits `updated` when there is none, and throws on an unknown slug', () => {
    const edited = ALL.find(({ g }) => g.updated)!.g
    expect(guideDates(edited.slug)).toEqual({ published: edited.published, updated: edited.updated })
    const untouched = ALL.find(({ g }) => !g.updated)!.g
    expect(guideDates(untouched.slug)).toEqual({ published: untouched.published })
    expect('updated' in guideDates(untouched.slug)).toBe(false)
    expect(() => guideDates('no-such-guide')).toThrow(/no guide registry/)
  })
})
