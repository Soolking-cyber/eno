import { describe, expect, it } from 'vitest'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join } from 'node:path'
import {
  FOLDER_LANGS, INDEXED_FOLDERS, LIVE_FOLDERS, VI_PILOT_MARKETPLACE, alternateSet, folderIndexed, folderOf, folderPath, hasFolderTwin,
  hasIndexedFolderTwin, hreflangOf, indexedFolderTwins, localizedHref, pinnedRoute, viPilotFor, type FolderLang, type ViPilot,
} from './lang-pinned'
import { FOLDER_NOINDEX, folderIndexing, langAlternatesFor } from './lang-alternates'
import { articleFolderEntries, langUrlEntries } from './sitemap'
import { phoneGuideAlternates } from './phone-guide-alternates'
import { folderSitemapEntries, folderSitemapFile } from '@/app/sitemaps/[file]/folder'

/**
 * ⛔ ONLY THE TOP-CLICKED FOLDER LANGUAGES ARE OFFERED TO SEARCH (owner 2026-12-21: "index only top clicked ones translations top 3, when
 * that done top 5 etc." — lang-pinned.ts INDEXED_FOLDERS). Every other live folder still renders and links, but is `noindex, follow`,
 * in no sitemap and in no hreflang. Run on the marketplace's lists with every translation complete, so each folder has every copy and
 * only INDEXED_FOLDERS decides.
 */
const MARKET: ViPilot = { ...VI_PILOT_MARKETPLACE, folderMissing: {} }
const O = 'https://eno.vn'
const NOT_INDEXED = LIVE_FOLDERS.filter((l) => !INDEXED_FOLDERS.includes(l))
/** Every family a folder copies: the home, a category, a district, help, schools, the tools and data pages. */
const TWIN_PATHS = ['/', '/c/rentals', '/c/rentals/district-1', '/c/furniture-appliances', '/help', '/help/help-how-to-post', '/schools', '/schools/jane-doe-123',
  '/schools/awards/2026', '/hcmc-rent-index', '/rent-affordability-calculator', '/tools', '/tools/vnd-usd-converter', '/robusta-coffee-price-vietnam']

describe('INDEXED_FOLDERS', () => {
  it('is Russian, Arabic, French, in that order: the top three folders by clicks, every one live', () => {
    expect(INDEXED_FOLDERS).toEqual(['ru', 'ar', 'fr'])
    for (const l of INDEXED_FOLDERS) expect(LIVE_FOLDERS, l).toContain(l)
    expect(INDEXED_FOLDERS as readonly string[]).not.toContain('en')
    expect(INDEXED_FOLDERS as readonly string[]).not.toContain('vi')
    expect(VI_PILOT_MARKETPLACE.indexedFolders).toEqual(INDEXED_FOLDERS)
    // The forum has no folders, so none indexed.
    expect(viPilotFor(true, ['/'], [], [], [], ['ru'], {}, ['ru']).indexedFolders).toEqual([])
  })

  it('folderIndexed: a live folder in the list; never a live one outside it, nor a listed one that is not live', () => {
    for (const l of INDEXED_FOLDERS) expect(folderIndexed(l, MARKET), l).toBe(true)
    for (const l of NOT_INDEXED) expect(folderIndexed(l, MARKET), l).toBe(false)
    expect(NOT_INDEXED).toHaveLength(LIVE_FOLDERS.length - 3)
    expect(folderIndexed('ru', { ...MARKET, folders: ['ko'] })).toBe(false)
    expect(folderIndexed('ru', { ...MARKET, indexedFolders: undefined })).toBe(false)
  })
})

describe('a live folder outside INDEXED_FOLDERS (Korean, and every other): still a page, never offered to search', () => {
  it('still renders for everyone at the same URL, and its pages still link within it', () => {
    expect(pinnedRoute('/ko/c/rentals', MARKET)).toEqual({ variant: 'ko', internalPath: '/c/rentals' })
    expect(pinnedRoute('/zh-hant', MARKET)).toEqual({ variant: 'zh-hant', internalPath: '/' })
    expect(localizedHref('/c/rentals', 'ko', MARKET)).toBe('/ko/c/rentals')
    expect(hasFolderTwin('/c/rentals', 'ko', MARKET)).toBe(true)
    expect(hasIndexedFolderTwin('/c/rentals', 'ko', MARKET)).toBe(false)
  })

  it('its head is noindex, follow, keeps its own canonical and everything else, and declares no hreflang', () => {
    const twin = langAlternatesFor('/c/rentals', 'ko', undefined, O, MARKET)!
    expect(twin.canonical).toBe(`${O}/ko/c/rentals`)
    const md = {
      title: '임대', description: 'd', robots: { 'max-image-preview': 'large' } as const, pagination: { next: `${O}/ko/c/rentals?page=2` },
      alternates: { canonical: twin.canonical, languages: twin.languages, types: { 'text/markdown': '/x.md' } }, openGraph: { url: twin.canonical },
    }
    const out = folderIndexing('ko', md, MARKET)
    expect(out).toEqual({ ...md, robots: { index: false, follow: true }, alternates: { canonical: `${O}/ko/c/rentals`, types: { 'text/markdown': '/x.md' } } })
    expect(out.robots).toBe(FOLDER_NOINDEX)
    // A head without alternates, the folder spelled as a segment or as a code: the same rule.
    expect(folderIndexing('zh-hant', { title: 't' }, MARKET)).toEqual({ title: 't', robots: { index: false, follow: true } })
    expect(folderIndexing('zh-Hant', { title: 't' }, MARKET)).toEqual({ title: 't', robots: { index: false, follow: true } })
    // A page's own noindex is never loosened (a 404's, an unlisted guide's nofollow): kept as it is, and still no hreflang.
    expect(folderIndexing('ko', { robots: { index: false } }, MARKET).robots).toEqual({ index: false })
    expect(folderIndexing('ko', { robots: { index: false, follow: false }, alternates: { canonical: '/ko/x', languages: { en: '/x' } } }, MARKET))
      .toEqual({ robots: { index: false, follow: false }, alternates: { canonical: '/ko/x' } })
    // An index rule of its own, whatever its extra keys, is replaced.
    expect(folderIndexing('ko', { robots: { index: true, follow: true, googleBot: { index: true } } }, MARKET).robots).toEqual({ index: false, follow: true })
    for (const l of NOT_INDEXED) expect(folderIndexing(folderOf(l), md, MARKET).robots, l).toEqual({ index: false, follow: true })
  })

  it('no alternate set names it: no head in any language, no sitemap entry, no article', () => {
    for (const path of TWIN_PATHS) {
      const urls = (set: Record<string, string> | null | undefined) => Object.entries(set ?? {}).flatMap(([k, v]) => [k, v])
      const named: string[] = [...urls(alternateSet(path, (p) => `${O}${p}`, MARKET))]
      for (const seg of ['en', 'vi', ...LIVE_FOLDERS.map(folderOf)]) {
        const t = langAlternatesFor(path, seg, undefined, O, MARKET)
        named.push(...urls(folderIndexing(seg, { alternates: t }, MARKET).alternates?.languages as Record<string, string> | undefined))
      }
      named.push(...langUrlEntries(O, path, '', MARKET))
      for (const l of NOT_INDEXED) {
        expect(named.filter((s) => s.includes(`${O}${folderPath(l, path)}`) || s === hreflangOf(l)), `${l} ${path}`).toEqual([])
      }
      for (const l of INDEXED_FOLDERS) expect(named.join(' '), `${l} ${path}`).toContain(`${O}${folderPath(l, path)}`)
    }
    const phone = phoneGuideAlternates('vat-refund-phone-vietnam', MARKET).languages!
    expect(Object.keys(phone)).toEqual(['en', 'vi-VN', 'ru', 'fr', 'ar', 'x-default'])
    expect(articleFolderEntries(O, '/guides/rent-prices', '', MARKET)).toEqual(['ru', 'fr', 'ar'].map((l) => `  <url><loc>${O}/${l}/guides/rent-prices</loc></url>\n`))
    expect(indexedFolderTwins('/teach-in-vietnam/some-guide', MARKET)).toEqual(['ru', 'fr', 'ar'])
  })

  it('no sitemap lists its URLs, and its own sitemap file answers empty', () => {
    const entries = langUrlEntries(O, '/c/rentals', '', MARKET)
    expect(entries.map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])).toEqual([`${O}/c/rentals`, `${O}/vi/c/rentals`, `${O}/ru/c/rentals`, `${O}/fr/c/rentals`, `${O}/ar/c/rentals`])
    for (const e of entries) expect(e.match(/xhtml:link/g)).toHaveLength(6)
    expect(folderSitemapFile('ko.xml', MARKET)).toBe('ko')
    expect(folderSitemapEntries(entries, 'ko', O, MARKET)).toEqual([])
    expect(folderSitemapEntries(entries, 'ru', O, MARKET).map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])).toEqual([`${O}/ru/c/rentals`])
  })
})

describe('an indexed folder, English and Vietnamese: exactly as before', () => {
  const md = { title: 't', robots: { 'max-image-preview': 'large' } as const, alternates: { canonical: '/ru/c/rentals', languages: { en: '/c/rentals' } } }

  it('their heads come back untouched, the same object', () => {
    for (const seg of ['ru', 'ar', 'fr', 'en', 'vi']) expect(folderIndexing(seg, md, MARKET), seg).toBe(md)
    // Not a folder at all (a storefront handle, a stray segment): untouched.
    expect(folderIndexing('kopi', md, MARKET)).toBe(md)
  })

  it('an indexed folder\'s page is canonical at itself and lists every indexed version, itself included', () => {
    const t = langAlternatesFor('/c/rentals', 'ru', undefined, O, MARKET)!
    expect(t.canonical).toBe(`${O}/ru/c/rentals`)
    expect(Object.keys(t.languages)).toEqual(['en', 'vi-VN', 'ru', 'fr', 'ar', 'x-default'])
    expect(langAlternatesFor('/c/rentals', 'en', undefined, O, MARKET)).toEqual({ canonical: `${O}/c/rentals`, languages: t.languages })
    expect(langAlternatesFor('/c/rentals', 'vi', undefined, O, MARKET)).toEqual({ canonical: `${O}/vi/c/rentals`, languages: t.languages })
  })

  it('widening is appending: with every live folder indexed, the set is the full one it was before the rule', () => {
    const all: ViPilot = { ...MARKET, indexedFolders: LIVE_FOLDERS }
    expect(Object.keys(alternateSet('/c/rentals', (p) => p, all)!)).toEqual(['en', 'vi-VN', ...LIVE_FOLDERS.map(hreflangOf), 'x-default'])
  })
})

/**
 * ⛔ EVERY LANGUAGE-FOLDER TEMPLATE PASSES ITS HEAD THROUGH folderIndexing — against the real route tree (as lang-pinned.test.ts walks
 * it), not a list of guesses: a page route whose path has a folder copy in some language must call it, or call a shared head helper that
 * does (each helper's own suite runs it on a folder page), or re-export the head of a page that does (a category's `~p` pages).
 * ⚠️ A SOURCE CHECK: it sees the call, not that the call is last. folderIndexing's note says why last matters.
 */
describe('every language-folder template routes its head through folderIndexing', () => {
  const APP = 'src/app/[lang]'
  /** The shared heads that end in folderIndexing, by the module that defines them. */
  const HELPERS: Record<string, string> = {
    toolPageMetadata: 'src/components/marketplace/rent-tool-page.tsx',
    rentToolMetadata: 'src/components/marketplace/rent-tool-page.tsx',
    libraryHubMetadata: 'src/components/marketplace/library-guide.tsx',
    libraryGuideMetadata: 'src/components/marketplace/library-guide.tsx',
    phoneGuideFolderMetadata: 'src/components/marketplace/phone-guide.tsx',
  }
  /** A family route with no head of its own: it only redirects (to the open year, in the page's own language). */
  const REDIRECT_ONLY = ['schools/awards']
  const ALL_COMPLETE: ViPilot = { ...MARKET, folders: FOLDER_LANGS }

  const routes = (() => {
    const out: { route: string; sample: string; file: string }[] = []
    const walk = (dir: string, segs: string[]) => {
      for (const name of readdirSync(dir)) {
        const full = join(dir, name)
        if (statSync(full).isDirectory()) { walk(full, [...segs, name]); continue }
        if (name !== 'page.tsx') continue
        // `[x]` → a slug a family accepts (a curated help answer's shape, which FOLDER_EXCLUDE keeps); `~p/[page]` is the page above it.
        const parts = segs.filter((s) => !/^\(.*\)$/.test(s) && s !== '~p' && s !== '[page]')
        const sample = '/' + parts.map((s) => (s === '[year]' ? '2026' : s.startsWith('[') ? 'help-sample' : s)).join('/')
        out.push({ route: segs.join('/'), sample: sample === '/' ? '/' : sample.replace(/\/$/, ''), file: full })
      }
    }
    walk(APP, [])
    return out
  })()
  const folderRoutes = routes.filter((r) => FOLDER_LANGS.some((l: FolderLang) => hasFolderTwin(r.sample, l, ALL_COMPLETE)))

  /** Does this page's head end in folderIndexing — itself, through a helper, or through the page it re-exports? */
  const routed = (file: string): boolean => {
    const src = readFileSync(file, 'utf8')
    if (/\bfolderIndexing\(/.test(src)) return true
    if (Object.keys(HELPERS).some((h) => new RegExp(`\\b${h}\\(`).test(src))) return true
    const from = /^import [^\n]*\bgenerateMetadata\b[^\n]* from '(\.[^']+)'$/m.exec(src)?.[1]
    return !!from && /\bexport\s*\{\s*generateMetadata\s*\}/.test(src) && routed(join(dirname(file), `${from}.tsx`))
  }

  it('finds every family: the home, categories and districts (and their pages 2+), help, schools, tools, data pages, guides, phone guides', () => {
    const names = folderRoutes.map((r) => r.route)
    for (const r of ['(home)', 'c/[category]/(index)', 'c/[category]/(index)/~p/[page]', 'c/[category]/[district]', 'c/[category]/[district]/~p/[page]', 'help', 'help/[id]',
      'schools', 'schools/[slug]', 'schools/awards/[year]', 'hcmc-rent-index', 'tools', 'tools/[slug]', 'rent-affordability-calculator', 'robusta-coffee-price-vietnam',
      'guides', 'guides/[slug]', 'teach-in-vietnam/[slug]', 'best-place-to-buy-iphone-vietnam']) expect(names, r).toContain(r)
    expect(names.length).toBeGreaterThan(40)
  })

  it.each(folderRoutes.map((r) => [r.route, r.file]))('%s', (route, file) => {
    if (REDIRECT_ONLY.includes(route)) {
      const src = readFileSync(file, 'utf8')
      expect(src).not.toMatch(/\bgenerateMetadata\b|\bexport const metadata\b/)
      expect(src).toMatch(/\bredirect\(/)
      return
    }
    expect(routed(file), `${file}: return its head through folderIndexing(lang, …) (src/lib/lang-alternates.ts)`).toBe(true)
  })

  it('each shared head helper ends in folderIndexing, and so does the ucp host\'s page (its folders are on another host)', () => {
    for (const [name, file] of Object.entries(HELPERS)) {
      const src = readFileSync(file, 'utf8')
      expect(src, `${file} defines ${name}`).toMatch(new RegExp(`export (?:async )?function ${name}\\b`))
      expect(src, file).toMatch(/\bfolderIndexing\(/)
    }
    expect(readFileSync(`${APP}/ucp/page.tsx`, 'utf8')).toMatch(/\bfolderIndexing\(seg,/)
  })
})
