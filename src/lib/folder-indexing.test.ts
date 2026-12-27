import { describe, expect, it } from 'vitest'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join } from 'node:path'
import {
  FOLDER_LANGS, INDEXED_FOLDERS as ALL_INDEXED, LIVE_FOLDERS, VI_PILOT_MARKETPLACE, alternateSet, folderIndexed, folderOf, folderPath, hasFolderTwin,
  hasIndexedFolderTwin, hreflangOf, indexedFolderTwins, localizedHref, pinnedRoute, viPilotFor, type FolderLang, type ViPilot,
} from './lang-pinned'
import { FOLDER_GOOGLE_NOINDEX, folderIndexing, langAlternatesFor } from './lang-alternates'
import { SITE_ROBOTS } from './site-robots'
import { articleFolderEntries, langUrlEntries } from './sitemap'
import { phoneGuideAlternates } from './phone-guide-alternates'
import { RENT_FROZEN_PATHS } from '@/app/sitemaps/pages.xml/build'
import { BING_FOLDERS_FILE, bingFolderEntries, folderSitemapEntries, folderSitemapFile } from '@/app/sitemaps/[file]/folder'

/**
 * ⛔ ONLY THE TOP-CLICKED FOLDER LANGUAGES ARE OFFERED TO SEARCH (owner 2026-12-21: "index only top clicked ones translations top 3, when
 * that done top 5 etc." — lang-pinned.ts INDEXED_FOLDERS). Every other live folder still renders and links, but is `noindex, follow`
 * for Googlebot, in no sitemap Google reads and in no hreflang; other engines may index it, and Bing reads its own list of it
 * (owner 2026-12-21, evening). Run on the marketplace's lists with every translation complete, so each folder has every copy and
 * only INDEXED_FOLDERS decides.
 */
/** The switch part-way, as it was before every folder was opened (owner 2026-12-27): what keeps a folder out of Google must still work. */
const INDEXED_FOLDERS: readonly FolderLang[] = ['ru', 'ar', 'fr', 'de', 'es', 'ko']
const MARKET: ViPilot = { ...VI_PILOT_MARKETPLACE, folderMissing: {}, indexedFolders: INDEXED_FOLDERS }
const O = 'https://eno.vn'
const NOT_INDEXED = LIVE_FOLDERS.filter((l) => !INDEXED_FOLDERS.includes(l))
/** The head a folder Google may not index gets: Googlebot's noindex, the sitewide preview, nothing for any other engine. */
const GOOGLE_ONLY = { 'max-image-preview': 'large', googleBot: { index: false, follow: true } }
/** Every family a folder copies: the home, a category, a district, help, schools, the tools and data pages. */
const TWIN_PATHS = ['/', '/c/rentals', '/c/rentals/district-1', '/c/furniture-appliances', '/help', '/help/help-how-to-post', '/schools', '/schools/jane-doe-123',
  '/schools/awards/2026', '/hcmc-rent-index', '/rent-affordability-calculator', '/tools', '/tools/vnd-usd-converter', '/robusta-coffee-price-vietnam']

describe('INDEXED_FOLDERS', () => {
  it('is every live folder (owner 2026-12-27), in the order they were let in', () => {
    expect(ALL_INDEXED.slice(0, 6)).toEqual(INDEXED_FOLDERS)
    expect([...ALL_INDEXED].sort()).toEqual([...LIVE_FOLDERS].sort())
    for (const l of INDEXED_FOLDERS) expect(LIVE_FOLDERS, l).toContain(l)
    expect(INDEXED_FOLDERS as readonly string[]).not.toContain('en')
    expect(INDEXED_FOLDERS as readonly string[]).not.toContain('vi')
    expect(VI_PILOT_MARKETPLACE.indexedFolders).toEqual(ALL_INDEXED)
    // The forum has no folders, so none indexed.
    expect(viPilotFor(true, ['/'], [], [], [], ['ru'], {}, ['ru']).indexedFolders).toEqual([])
  })

  it('folderIndexed: a live folder in the list; never a live one outside it, nor a listed one that is not live', () => {
    for (const l of INDEXED_FOLDERS) expect(folderIndexed(l, MARKET), l).toBe(true)
    for (const l of NOT_INDEXED) expect(folderIndexed(l, MARKET), l).toBe(false)
    expect(NOT_INDEXED).toHaveLength(LIVE_FOLDERS.length - INDEXED_FOLDERS.length)
    expect(folderIndexed('ru', { ...MARKET, folders: ['tr'] })).toBe(false)
    expect(folderIndexed('ru', { ...MARKET, indexedFolders: undefined })).toBe(false)
  })
})

describe('a live folder outside INDEXED_FOLDERS (Turkish, and every other): still a page, never offered to search', () => {
  it('still renders for everyone at the same URL, and its pages still link within it', () => {
    expect(pinnedRoute('/tr/c/rentals', MARKET)).toEqual({ variant: 'tr', internalPath: '/c/rentals' })
    expect(pinnedRoute('/zh-hant', MARKET)).toEqual({ variant: 'zh-hant', internalPath: '/' })
    expect(localizedHref('/c/rentals', 'tr', MARKET)).toBe('/tr/c/rentals')
    expect(hasFolderTwin('/c/rentals', 'tr', MARKET)).toBe(true)
    expect(hasIndexedFolderTwin('/c/rentals', 'tr', MARKET)).toBe(false)
  })

  it('its head is noindex, follow for Googlebot alone, keeps its own canonical and everything else, and declares no hreflang', () => {
    const twin = langAlternatesFor('/c/rentals', 'tr', undefined, O, MARKET)!
    expect(twin.canonical).toBe(`${O}/tr/c/rentals`)
    const md = {
      title: 'Kiralık', description: 'd', robots: { 'max-image-preview': 'large' } as const, pagination: { next: `${O}/tr/c/rentals?page=2` },
      alternates: { canonical: twin.canonical, languages: twin.languages, types: { 'text/markdown': '/x.md' } }, openGraph: { url: twin.canonical },
    }
    const out = folderIndexing('tr', md, MARKET)
    expect(out).toEqual({ ...md, robots: GOOGLE_ONLY, alternates: { canonical: `${O}/tr/c/rentals`, types: { 'text/markdown': '/x.md' } } })
    expect(out.robots).toBe(FOLDER_GOOGLE_NOINDEX)
    // A head without alternates, the folder spelled as a segment or as a code: the same rule.
    expect(folderIndexing('zh-hant', { title: 't' }, MARKET)).toEqual({ title: 't', robots: GOOGLE_ONLY })
    expect(folderIndexing('zh-Hant', { title: 't' }, MARKET)).toEqual({ title: 't', robots: GOOGLE_ONLY })
    // A page's own noindex is never loosened (a 404's, an unlisted guide's nofollow): kept as it is, and still no hreflang.
    expect(folderIndexing('tr', { robots: { index: false } }, MARKET).robots).toEqual({ index: false })
    expect(folderIndexing('tr', { robots: { index: false, follow: false }, alternates: { canonical: '/tr/x', languages: { en: '/x' } } }, MARKET))
      .toEqual({ robots: { index: false, follow: false }, alternates: { canonical: '/tr/x' } })
    // An index rule of its own, whatever its extra keys, is replaced.
    expect(folderIndexing('tr', { robots: { index: true, follow: true, googleBot: { index: true } } }, MARKET).robots).toEqual(GOOGLE_ONLY)
    for (const l of NOT_INDEXED) expect(folderIndexing(folderOf(l), md, MARKET).robots, l).toEqual(GOOGLE_ONLY)
  })

  it('Google is kept out and every other engine let in: no index or follow rule for all engines, Googlebot\'s noindex, follow', () => {
    // No `index`/`follow` key: Next writes `<meta name="robots" content="max-image-preview:large">`, so Bing (and any engine but Google)
    // reads the default, index; Google obeys the stricter `<meta name="googlebot" content="noindex, follow">`.
    expect(FOLDER_GOOGLE_NOINDEX).toEqual(GOOGLE_ONLY)
    expect(FOLDER_GOOGLE_NOINDEX).not.toHaveProperty('index')
    expect(FOLDER_GOOGLE_NOINDEX).not.toHaveProperty('follow')
    expect(FOLDER_GOOGLE_NOINDEX['max-image-preview']).toBe(SITE_ROBOTS['max-image-preview'])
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
    expect(Object.keys(phone)).toEqual(['en', 'vi-VN', 'ru', 'ko', 'fr', 'de', 'es', 'ar', 'x-default'])
    expect(articleFolderEntries(O, '/guides/rent-prices', '', MARKET)).toEqual(['ru', 'ko', 'fr', 'de', 'es', 'ar'].map((l) => `  <url><loc>${O}/${l}/guides/rent-prices</loc></url>\n`))
    expect(indexedFolderTwins('/teach-in-vietnam/some-guide', MARKET)).toEqual(['ru', 'ko', 'fr', 'de', 'es', 'ar'])
  })

  it('no sitemap lists its URLs, and its own sitemap file answers empty', () => {
    const entries = langUrlEntries(O, '/c/rentals', '', MARKET)
    expect(entries.map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])).toEqual([`${O}/c/rentals`, `${O}/vi/c/rentals`, ...['ru', 'ko', 'fr', 'de', 'es', 'ar'].map((l) => `${O}/${l}/c/rentals`)])
    for (const e of entries) expect(e.match(/xhtml:link/g)).toHaveLength(9)
    expect(folderSitemapFile('tr.xml', MARKET)).toBe('tr')
    expect(folderSitemapEntries(entries, 'tr', O, MARKET)).toEqual([])
    expect(folderSitemapEntries(entries, 'ru', O, MARKET).map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])).toEqual([`${O}/ru/c/rentals`])
  })

  it('⛔ the rent index freezes in every live folder: IndexNow reads Bing\'s list too, and unfrozen copies would read as removed', () => {
    for (const l of LIVE_FOLDERS) for (const p of ['/c/rentals/', '/hcmc-rent-index']) expect(RENT_FROZEN_PATHS).toContain(folderPath(l, p))
  })

  it('Bing\'s own list (bing-folders.xml) holds its copy of every plain URL, with the lastmod, and nothing Google may index', () => {
    const lm = '<lastmod>2026-12-20</lastmod>'
    const entries = [...langUrlEntries(O, '/c/rentals', lm, MARKET), ...langUrlEntries(O, '/', '', MARKET), `  <url><loc>${O}/guides/rent-prices</loc></url>\n`]
    const locs = bingFolderEntries(entries, O, MARKET).map((e) => /<loc>([^<]+)<\/loc>/.exec(e)![1])
    // From the plain URLs only — never from the `/vi` twin or an indexed folder's copy (those are in the entries too).
    expect(locs).toEqual([
      ...NOT_INDEXED.map((l) => `${O}${folderPath(l, '/c/rentals')}`),
      ...NOT_INDEXED.map((l) => `${O}${folderPath(l, '/')}`),
      ...NOT_INDEXED.map((l) => `${O}${folderPath(l, '/guides/rent-prices')}`),
    ])
    for (const l of [...INDEXED_FOLDERS, 'vi']) expect(locs.filter((u) => u.startsWith(`${O}/${l}/`) || u === `${O}/${l}`), l).toEqual([])
    expect(bingFolderEntries(entries, O, MARKET)[0]).toBe(`  <url><loc>${O}${folderPath(NOT_INDEXED[0], '/c/rentals')}</loc>${lm}</url>\n`)
    // A folder without its copy (FOLDER_MISSING) is left out, as its own sitemap would leave it; another host is ignored.
    const missing: ViPilot = { ...MARKET, folderMissing: { tr: ['/c/rentals'] } }
    expect(hasFolderTwin('/c/rentals', 'tr', missing)).toBe(false)
    expect(bingFolderEntries(entries, O, missing).some((e) => e.includes(`${O}/tr/c/rentals<`))).toBe(false)
    expect(bingFolderEntries(['  <url><loc>https://example.com/c/rentals</loc></url>\n'], O, MARKET)).toEqual([])
    // With every folder indexed, Bing's list is empty: everything is in pages.xml.
    expect(bingFolderEntries(entries, O, { ...MARKET, indexedFolders: LIVE_FOLDERS })).toEqual([])
  })

  it('Bing\'s list is named nowhere Google reads: not robots.txt, not the sitemap index', () => {
    expect(BING_FOLDERS_FILE).toBe('bing-folders.xml')
    expect(readFileSync('src/app/robots.txt/route.ts', 'utf8')).not.toContain('bing-folders')
    expect(readFileSync('src/app/sitemap.xml/build.ts', 'utf8')).not.toContain('bing-folders')
    expect(readFileSync('src/app/sitemap.xml/build.ts', 'utf8')).not.toContain('BING_FOLDERS_FILE')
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
    expect(Object.keys(t.languages)).toEqual(['en', 'vi-VN', 'ru', 'ko', 'fr', 'de', 'es', 'ar', 'x-default'])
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
