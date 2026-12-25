/**
 * ⛔ THE ENGLISH PHONE GUIDES' LANGUAGE-FOLDER COPIES (step 2 of the phone-guides plan, owner 2026-12-15) — shipped dark, then carried
 * (step 5, 2026-12-16: the translations a person approved in Reach, complete ones only).
 *
 * As committed: FOLDER_MISSING names, in every live folder, exactly the guides with no committed translation there; each of those folder
 * URLs answers 307 to English (lang-pinned.test.ts, proxy.lang-folders.test.ts), and every other one renders its language. The English
 * and Vietnamese pages name exactly the live copies in a folder Google may index (lang-pinned.ts INDEXED_FOLDERS, owner 2026-12-21) in
 * their hreflang, and the sitemap submits those copies only; a copy in any other live folder renders, `noindex, follow` for Googlebot.
 * Live, from a FIXTURE (a temporary directory; nothing is written under src/content/i18n): a complete translation makes its folder page
 * render in that language — the English JSON swapped, the folder's chrome words, `translationOf` the English page, none of the page
 * code's blocks — named in one reciprocal hreflang set and submitted in the sitemap; an incomplete one keeps the redirect.
 * The real pages, registry, guides and folder machinery; the page shell (header, footer, listing rail, ads) and the live-data blocks
 * are stand-ins that print their name, so a block that should not be there shows.
 * ⚠️ No date in a folder language is compared: CI's Node formats them differently (Intl).
 */
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { ReactElement } from 'react'
import type { Metadata } from 'next'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { folderMissing, renderMissing } from '../../../scripts/gen-folder-content.mjs'
import { leaves } from '../../../scripts/translate-content.mjs'
import { PHONE_GUIDE_REVIEWS } from '@/lib/phone-guide-reviews'
import type { ArticleContent } from './seo-article'

const h = vi.hoisted(() => ({ missing: null as null | Record<string, readonly string[]>, lang: 'en' }))
vi.mock('@/generated/folder-missing', async (orig) => {
  const real = await orig<typeof import('@/generated/folder-missing')>()
  return { get FOLDER_MISSING() { return h.missing ?? real.FOLDER_MISSING } }
})
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/adsense-slot', () => ({ AdSenseSlot: () => null }))
vi.mock('@/components/marketplace/seo-listing-rail', () => ({ SeoListingRail: () => 'STUB-LISTING-RAIL' }))
vi.mock('@/components/marketplace/iphone-price-list', () => ({ IphonePriceList: () => 'STUB-PRICE-LIST' }))
vi.mock('@/app/[lang]/hcmc-rent-index/cite-box', () => ({ CiteBox: () => 'STUB-CITE-BOX' }))
vi.mock('@/app/[lang]/iphone-18-vietnam/new-offers-block', () => ({ newIphoneOffers: async () => [{ stub: 'offer' }], NewIphoneBlock: () => 'STUB-NEW-IPHONE-BLOCK' }))
vi.mock('@/lib/iphone-prices', async (orig) => ({
  ...(await orig<typeof import('@/lib/iphone-prices')>()),
  loadIphonePrices: async () => ({ rows: [{ stub: 'price' }], computedAt: '2026-12-15T03:00:00.000Z' }),
}))
vi.mock('@/context/language-context', async (orig) => ({ ...(await orig<Record<string, unknown>>()), useLanguage: () => ({ lang: h.lang }) }))

vi.setConfig({ testTimeout: 60_000, hookTimeout: 180_000 })

const EN = PHONE_GUIDE_REVIEWS.filter((l) => l.lang === 'en').map((l) => l.slug)
const VI = PHONE_GUIDE_REVIEWS.filter((l) => l.lang === 'vi').map((l) => l.slug)
type PageModule = { default: (p: { params: Promise<{ lang: string }> }) => Promise<ReactElement>; generateMetadata?: (p: { params: Promise<{ lang: string }> }) => Promise<Metadata>; metadata?: Metadata }
const PAGES: Record<string, () => Promise<unknown>> = {
  'vat-refund-phone-vietnam': () => import('@/app/[lang]/vat-refund-phone-vietnam/page'),
  'hoan-thue-vat-mua-dien-thoai': () => import('@/app/[lang]/hoan-thue-vat-mua-dien-thoai/page'),
  'best-place-to-buy-iphone-vietnam': () => import('@/app/[lang]/best-place-to-buy-iphone-vietnam/page'),
  'mua-iphone-o-dau-uy-tin': () => import('@/app/[lang]/mua-iphone-o-dau-uy-tin/page'),
  'samsung-galaxy-buying-guide-vietnam': () => import('@/app/[lang]/samsung-galaxy-buying-guide-vietnam/page'),
  'mua-samsung-galaxy-dong-nao': () => import('@/app/[lang]/mua-samsung-galaxy-dong-nao/page'),
  'phone-instalments-vietnam': () => import('@/app/[lang]/phone-instalments-vietnam/page'),
  'mua-dien-thoai-tra-gop': () => import('@/app/[lang]/mua-dien-thoai-tra-gop/page'),
  'buying-a-used-iphone-vietnam': () => import('@/app/[lang]/buying-a-used-iphone-vietnam/page'),
  'kinh-nghiem-mua-iphone-cu': () => import('@/app/[lang]/kinh-nghiem-mua-iphone-cu/page'),
  'phones-under-10-million-vietnam': () => import('@/app/[lang]/phones-under-10-million-vietnam/page'),
  'dien-thoai-duoi-10-trieu': () => import('@/app/[lang]/dien-thoai-duoi-10-trieu/page'),
  'budget-5g-phones-vietnam': () => import('@/app/[lang]/budget-5g-phones-vietnam/page'),
  'dien-thoai-5g-gia-re': () => import('@/app/[lang]/dien-thoai-5g-gia-re/page'),
  'best-value-phones-vietnam': () => import('@/app/[lang]/best-value-phones-vietnam/page'),
  'dien-thoai-tam-trung-dang-mua': () => import('@/app/[lang]/dien-thoai-tam-trung-dang-mua/page'),
  'chinh-hang-vs-xach-tay-vietnam': () => import('@/app/[lang]/chinh-hang-vs-xach-tay-vietnam/page'),
  'iphone-chinh-hang-va-xach-tay': () => import('@/app/[lang]/iphone-chinh-hang-va-xach-tay/page'),
  'iphone-18-vs-iphone-17-vietnam': () => import('@/app/[lang]/iphone-18-vs-iphone-17-vietnam/page'),
  'co-nen-len-doi-iphone-18': () => import('@/app/[lang]/co-nen-len-doi-iphone-18/page'),
  'iphone-vs-samsung-vietnam': () => import('@/app/[lang]/iphone-vs-samsung-vietnam/page'),
  'nen-mua-iphone-hay-samsung': () => import('@/app/[lang]/nen-mua-iphone-hay-samsung/page'),
  'foldable-phones-vietnam': () => import('@/app/[lang]/foldable-phones-vietnam/page'),
  'dien-thoai-gap-nen-mua-loai-nao': () => import('@/app/[lang]/dien-thoai-gap-nen-mua-loai-nao/page'),
  'esim-vietnam-guide': () => import('@/app/[lang]/esim-vietnam-guide/page'),
  'esim-viettel-vinaphone-mobifone': () => import('@/app/[lang]/esim-viettel-vinaphone-mobifone/page'),
  'ipad-buying-guide-vietnam': () => import('@/app/[lang]/ipad-buying-guide-vietnam/page'),
  'mua-ipad-loai-nao-tot': () => import('@/app/[lang]/mua-ipad-loai-nao-tot/page'),
  'phone-warranty-repair-vietnam': () => import('@/app/[lang]/phone-warranty-repair-vietnam/page'),
  'bao-hanh-sua-chua-dien-thoai': () => import('@/app/[lang]/bao-hanh-sua-chua-dien-thoai/page'),
  'selling-your-phone-vietnam': () => import('@/app/[lang]/selling-your-phone-vietnam/page'),
  'ban-dien-thoai-cu-duoc-gia': () => import('@/app/[lang]/ban-dien-thoai-cu-duoc-gia/page'),
  'iphone-battery-replacement-vietnam': () => import('@/app/[lang]/iphone-battery-replacement-vietnam/page'),
  'thay-pin-iphone-o-dau': () => import('@/app/[lang]/thay-pin-iphone-o-dau/page'),
  'phone-accessories-vietnam': () => import('@/app/[lang]/phone-accessories-vietnam/page'),
  'phu-kien-dien-thoai-nen-mua': () => import('@/app/[lang]/phu-kien-dien-thoai-nen-mua/page'),
}

/**
 * The marketplace build with this FOLDER_MISSING (null = the committed one): every module fresh, so lang-pinned's lists are built from
 * it, and every page imported before the test reads a file.
 */
async function boot(missing: Record<string, readonly string[]> | null) {
  h.missing = missing
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  const pages: Record<string, PageModule> = {}
  for (const [slug, load] of Object.entries(PAGES)) pages[slug] = (await load()) as PageModule
  return {
    pages,
    lp: await import('@/lib/lang-pinned'),
    sitemap: await import('@/lib/sitemap'),
    phones: await import('@/lib/phone-guides'),
    guide: await import('./phone-guide'),
    server: await import('react-dom/server'),
    react: await import('react'),
  }
}
type Booted = Awaited<ReturnType<typeof boot>>

const params = (lang: string) => ({ params: Promise.resolve({ lang }) })
const metaOf = (m: Booted, slug: string, lang: string) => m.pages[slug].generateMetadata!(params(lang))
/** What the page renders for this `[lang]`: the component it returns, and SeoArticle's content under it. */
async function rendered(m: Booted, slug: string, lang: string) {
  const el = await m.pages[slug].default(params(lang))
  const article = (await (el.type as (p: unknown) => Promise<ReactElement<{ content: ArticleContent }>>)(el.props)) as ReactElement<{ content: ArticleContent }>
  return { el, content: article.props.content }
}
/** The page's HTML: function components called down to the first host element (SeoArticle's own <div>), then rendered. */
async function html(m: Booted, slug: string, lang: string): Promise<string> {
  h.lang = lang
  let n: unknown = await m.pages[slug].default(params(lang))
  while (m.react.isValidElement(n) && typeof n.type === 'function') n = await (n.type as (p: unknown) => unknown)(n.props)
  return m.server.renderToStaticMarkup(n as ReactElement)
}
const jsonLd = (s: string) => [...s.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)].map((x) => JSON.parse(x[1]) as Record<string, unknown>)

afterAll(() => {
  vi.unstubAllEnvs()
  vi.restoreAllMocks()
})

describe('as committed: a folder copy is live exactly where its translation is committed', () => {
  let m: Booted
  beforeAll(async () => { m = await boot(null) })
  const file = (lang: string, slug: string) => `src/content/i18n/${lang}/phone-guides/${slug}.json`
  const liveIn = (slug: string) => m.lp.LIVE_FOLDERS.filter((l) => existsSync(file(l, slug)))
  /** The live copies offered to search: in a folder Google may index (INDEXED_FOLDERS). The rest render, noindex. */
  const indexedIn = (slug: string) => liveIn(slug).filter((l) => m.lp.INDEXED_FOLDERS.includes(l))

  it('every committed file is an English guide\'s and complete, and the generated FOLDER_MISSING (up to date) names exactly the others in every live folder', () => {
    expect(readFileSync('src/generated/folder-missing.ts', 'utf8')).toBe(renderMissing())
    expect(EN).toHaveLength(18)
    for (const lang of readdirSync('src/content/i18n')) {
      const dir = `src/content/i18n/${lang}/phone-guides`
      for (const f of existsSync(dir) ? readdirSync(dir) : []) expect(EN, `${lang}/${f}`).toContain(f.replace(/\.json$/, ''))
    }
    let live = 0
    for (const lang of m.lp.LIVE_FOLDERS) for (const slug of EN) {
      const has = existsSync(file(lang, slug))
      if (has) live++
      expect(m.lp.VI_PILOT.folderMissing?.[lang]?.includes(`/${slug}`) ?? false, `${lang} ${slug}`).toBe(!has)
    }
    // The carry of 2026-12-16: 148 copies, 20 refused (their languages keep the redirect until Reach translates them again).
    expect(live).toBeGreaterThan(0)
  })

  it('each English page, its Vietnamese pair and the sitemap name exactly its indexed live copies, in one reciprocal hreflang set', async () => {
    for (const { slug, pair } of PHONE_GUIDE_REVIEWS.filter((l) => l.lang === 'en')) {
      // In order, each code with its own URL: en, vi-VN, every live copy Google may index (its hreflang: Filipino is `tl`), x-default.
      const want = [['en', `/${slug}`], ['vi-VN', `/${pair}`], ...indexedIn(slug).map((l) => [m.lp.hreflangOf(l), `/${m.lp.folderOf(l)}/${slug}`]), ['x-default', `/${slug}`]]
      const en = await metaOf(m, slug, 'en')
      const vi = m.pages[pair].metadata!
      for (const [name, head] of [['en', en], ['vi', vi]] as const) expect(Object.entries(head.alternates?.languages ?? {}), `${slug} ${name}`).toEqual(want)
      expect([en.alternates?.canonical, vi.alternates?.canonical]).toEqual([`/${slug}`, `/${pair}`])
      const entries = indexedIn(slug).map((l) => `  <url><loc>https://eno.vn/${m.lp.folderOf(l)}/${slug}</loc></url>\n`)
      expect([...m.sitemap.articleFolderEntries('https://eno.vn', `/${slug}`)].sort(), slug).toEqual(entries.sort())
      expect(m.sitemap.articleFolderEntries('https://eno.vn', `/${pair}`), pair).toEqual([])
    }
  })

  it('every live copy renders its committed words in the folder; a segment without one renders the English page and head, never a copy', async () => {
    for (const slug of EN) {
      const g = JSON.parse(readFileSync(`src/content/phone-guides/${slug}.json`, 'utf8')) as { h1: string; images?: { hero: { alt: string } } }
      for (const lang of liveIn(slug)) {
        const strings = (JSON.parse(readFileSync(file(lang, slug), 'utf8')) as { strings: Record<string, string> }).strings
        const { el, content } = await rendered(m, slug, lang)
        expect(el.type, slug).toBe(m.guide.PhoneGuideFolderPage)
        expect(content, `${lang} ${slug}`).toMatchObject({ lang, canonical: `/${m.lp.folderOf(lang)}/${slug}`, translationOf: `/${slug}`, h1: strings[g.h1] })
        if (g.images) {
          const kids = ([] as unknown[]).concat((content.ledeRow as ReactElement<{ children?: unknown }>).props.children).filter(Boolean) as ReactElement<{ pic?: { alt: string } }>[]
          expect(kids[0].props.pic?.alt, `${lang} ${slug}`).toBe(strings[g.images.hero.alt])
        }
      }
      const dark = m.lp.LIVE_FOLDERS.find((l) => !existsSync(file(l, slug)))
      if (dark) {
        expect(await metaOf(m, slug, dark), `${dark} ${slug}`).toEqual(await metaOf(m, slug, 'en'))
        expect((await rendered(m, slug, dark)).el.type, `${dark} ${slug}`).toBe(m.guide.PhoneGuidePage)
      }
    }
  })
})

describe('live, from a fixture translation (nothing committed): complete renders in the folder, incomplete keeps the redirect', () => {
  /**
   * Turkish: four guides complete — a live folder Google may NOT index (lang-pinned.ts INDEXED_FOLDERS), so they render, noindex. French:
   * the VAT guide complete, in a folder Google may index. Japanese: the VAT guide with every string but its title — incomplete.
   */
  const TR_DONE = ['vat-refund-phone-vietnam', 'best-place-to-buy-iphone-vietnam', 'buying-a-used-iphone-vietnam', 'budget-5g-phones-vietnam']
  const raw = (slug: string) => JSON.parse(readFileSync(`src/content/phone-guides/${slug}.json`, 'utf8')) as Record<string, unknown> & { title: string; h1: string; intro: string; eyebrow: string; sources?: { name: string; url: string }[]; sections: { id: string; title: string }[]; faqs: { q: string; a: string }[] }
  const translate = (slug: string, tag: string, drop: string[] = []) => Object.fromEntries([...leaves(raw(slug))].filter((t: string) => !drop.includes(t)).map((t: string) => [t, `${tag}${t}`]))
  const trChrome = (name: string) => (JSON.parse(readFileSync(`src/content/i18n/tr/article-chrome/${name}.json`, 'utf8')) as { strings: Record<string, string> }).strings
  let root = ''
  let FIX: Record<string, readonly string[]> = {}
  let m: Booted

  beforeAll(async () => {
    root = mkdtempSync(join(tmpdir(), 'phone-folders-'))
    const i18n = join(root, 'src/content/i18n')
    const put = (path: string, strings: Record<string, string>) => {
      const p = join(i18n, path)
      mkdirSync(join(p, '..'), { recursive: true })
      writeFileSync(p, JSON.stringify({ source: 'fixture', strings }, null, 1))
    }
    // The folders' real chrome words and card names; the phone guides' translations are the fixture's.
    for (const lang of ['tr', 'ja', 'fr']) cpSync(`src/content/i18n/${lang}/article-chrome`, join(i18n, lang, 'article-chrome'), { recursive: true })
    for (const slug of TR_DONE) put(`tr/phone-guides/${slug}.json`, translate(slug, 'tr:'))
    put('fr/phone-guides/vat-refund-phone-vietnam.json', translate('vat-refund-phone-vietnam', 'fr:'))
    put('ja/phone-guides/vat-refund-phone-vietnam.json', translate('vat-refund-phone-vietnam', 'ja:', [raw('vat-refund-phone-vietnam').title]))
    FIX = folderMissing(i18n) as Record<string, readonly string[]>
    m = await boot(FIX)
    // ⚠️ After every import: from here the server reads the translations from the fixture.
    vi.spyOn(process, 'cwd').mockReturnValue(root)
  })
  afterAll(() => {
    vi.restoreAllMocks()
    rmSync(root, { recursive: true, force: true })
  })

  it('the generator: a complete file takes its path off the folder\'s list; one without its title leaves it on; every other folder keeps all eight', () => {
    for (const slug of EN) expect(FIX.tr.includes(`/${slug}`), slug).toBe(!TR_DONE.includes(slug))
    for (const slug of EN) expect(FIX.fr.includes(`/${slug}`), slug).toBe(slug !== 'vat-refund-phone-vietnam')
    for (const slug of EN) expect(FIX.ja, slug).toContain(`/${slug}`)
    for (const lang of Object.keys(FIX).filter((l) => l !== 'tr' && l !== 'fr')) for (const slug of EN) expect(FIX[lang], `${lang} ${slug}`).toContain(`/${slug}`)
    // A Vietnamese pair is no source: never listed, never a folder path.
    for (const slug of VI) expect(Object.values(FIX).flat()).not.toContain(`/${slug}`)
  })

  it('the proxy\'s answer: the complete copy renders in its folder, the incomplete one goes to English (307)', () => {
    expect(m.lp.pinnedRoute('/tr/vat-refund-phone-vietnam')).toEqual({ variant: 'tr', internalPath: '/vat-refund-phone-vietnam' })
    expect(m.lp.pinnedRoute('/ja/vat-refund-phone-vietnam')).toEqual({ redirect: '/vat-refund-phone-vietnam', temporary: true })
    expect(m.lp.pinnedRoute('/tr/samsung-galaxy-buying-guide-vietnam')).toEqual({ redirect: '/samsung-galaxy-buying-guide-vietnam', temporary: true })
    expect(m.lp.pinnedRoute('/tr/hoan-thue-vat-mua-dien-thoai')).toBeNull()
  })

  it('one reciprocal hreflang set — the English page, its Vietnamese pair and the indexed copy, x-default English; the incomplete language and the noindex one not named', async () => {
    expect(m.lp.INDEXED_FOLDERS).toContain('fr')
    expect(m.lp.INDEXED_FOLDERS).not.toContain('tr')
    const set = { en: '/vat-refund-phone-vietnam', 'vi-VN': '/hoan-thue-vat-mua-dien-thoai', fr: '/fr/vat-refund-phone-vietnam', 'x-default': '/vat-refund-phone-vietnam' }
    const en = await metaOf(m, 'vat-refund-phone-vietnam', 'en')
    const vi = m.pages['hoan-thue-vat-mua-dien-thoai'].metadata!
    const fr = await metaOf(m, 'vat-refund-phone-vietnam', 'fr')
    const tr = await metaOf(m, 'vat-refund-phone-vietnam', 'tr')
    for (const [name, head] of [['en', en], ['vi', vi], ['fr', fr]] as const) {
      expect(head.alternates?.languages, name).toEqual(set)
      expect(Object.keys(head.alternates?.languages ?? {}), name).toEqual(['en', 'vi-VN', 'fr', 'x-default'])
    }
    expect([en.alternates?.canonical, vi.alternates?.canonical, fr.alternates?.canonical]).toEqual(['/vat-refund-phone-vietnam', '/hoan-thue-vat-mua-dien-thoai', '/fr/vat-refund-phone-vietnam'])
    expect(fr.robots).toBeUndefined() // an indexed copy's head sets no robots, as the English page's (the layout's preview directive applies)
    // The Turkish copy renders (complete), but Turkish is no folder Google may index: noindex, follow, its own URL as canonical, no hreflang.
    expect(tr.robots).toEqual({ 'max-image-preview': 'large', googleBot: { index: false, follow: true } })
    expect(tr.alternates).toEqual({ canonical: '/tr/vat-refund-phone-vietnam' })
    // The copy's head is in its language, and so is its share card, at its own URL.
    expect(String(tr.title)).toMatch(/^tr:VAT refund on a phone in Vietnam/)
    expect(String(tr.description)).toMatch(/^tr:How the Vietnamese airport VAT refund works/)
    expect(tr.openGraph).toMatchObject({ url: '/tr/vat-refund-phone-vietnam', type: 'article' })
    // A guide not translated there keeps the three; the Japanese segment is the English page.
    expect(Object.keys((await metaOf(m, 'samsung-galaxy-buying-guide-vietnam', 'en')).alternates?.languages ?? {})).toEqual(['en', 'vi-VN', 'x-default'])
    expect(await metaOf(m, 'vat-refund-phone-vietnam', 'ja')).toEqual(en)
  })

  it('the folder page: the English JSON in the language, the folder\'s chrome words, translationOf — and none of the page code\'s blocks', async () => {
    const g = raw('vat-refund-phone-vietnam')
    const { el, content } = await rendered(m, 'vat-refund-phone-vietnam', 'tr')
    expect(el.type).toBe(m.guide.PhoneGuideFolderPage)
    expect(content).toMatchObject({ lang: 'tr', canonical: '/tr/vat-refund-phone-vietnam', translationOf: '/vat-refund-phone-vietnam', h1: `tr:${g.h1}`, intro: `tr:${g.intro}`, eyebrow: `tr:${g.eyebrow}`, words: trChrome('chrome') })
    expect(content.sections.map((s) => s.title)).toEqual([...g.sections.map((s) => `tr:${s.title}`), trChrome('chrome').Sources])
    expect(content.faqs).toEqual(g.faqs.map((f) => ({ q: `tr:${f.q}`, a: `tr:${f.a}` })))
    // The sources are cited as written; nothing approved (no approval is on record, and any would be of the English).
    expect(content.citations).toEqual(g.sources)
    for (const k of ['approved', 'afterSections', 'jsonLd', 'railAfter', 'rail', 'promo', 'cta'] as const) expect(content, k).not.toHaveProperty(k)
    // A lede row only when the guide has its own (approved pictures: the hero, phone-guide.pictures.test.tsx), never the page code's.
    expect('ledeRow' in content).toBe(!!g.images)
    if (g.images) {
      // …and that row is the hero alone (no key points here, no page block): its own picture, its alt and caption in the language.
      const hero = (g.images as { hero: { id: string; alt: string; caption: string } }).hero
      const kids = ([] as unknown[]).concat((content.ledeRow as ReactElement<{ children?: unknown }>).props.children).filter(Boolean) as ReactElement<{ pic?: { id: string; alt: string; caption?: string } }>[]
      expect(kids).toHaveLength(1)
      expect(kids[0].props.pic).toMatchObject({ id: hero.id, alt: `tr:${hero.alt}`, caption: `tr:${hero.caption}` })
    }
    // Keep reading: the English guides with a copy in this folder only, at their folder addresses, under their names in the language —
    // the guide's own translation where its text holds the name, else the folder's card names.
    const cards = trChrome('cards')
    const { PHONE_GUIDES } = m.phones
    const want = ['best-place-to-buy-iphone-vietnam', 'buying-a-used-iphone-vietnam', 'budget-5g-phones-vietnam'].map((s) => {
      const e = PHONE_GUIDES.find((x) => x.slug === s)!
      const own = translate(s, 'tr:')
      return { href: `/tr/${s}`, label: own[e.label] ?? cards[e.label] ?? e.label, blurb: own[e.blurb] ?? cards[e.blurb] ?? e.blurb }
    })
    const byHref = (a: { href: string }, b: { href: string }) => a.href.localeCompare(b.href)
    expect([...content.related!].sort(byHref)).toEqual(want.sort(byHref))
    // Not one name or line left in English: each came from the guide's own file or the folder's cards.
    for (const r of content.related!) {
      const e = PHONE_GUIDES.find((x) => `/tr/${x.slug}` === r.href)!
      expect([r.label, r.blurb], r.href).not.toContain(e.label)
      expect([r.label, r.blurb], r.href).not.toContain(e.blurb)
    }
  })

  it('its HTML: Turkish JSON-LD naming the English original, links into the folder only where a copy exists, no rail, price list, new-iPhone block, cite box or Dataset', async () => {
    const page = await html(m, 'best-place-to-buy-iphone-vietnam', 'tr')
    const article = jsonLd(page).find((n) => n['@type'] === 'Article')!
    expect(article).toMatchObject({ inLanguage: 'tr', translationOfWork: { '@type': 'Article', inLanguage: 'en', url: 'https://eno.vn/best-place-to-buy-iphone-vietnam' }, mainEntityOfPage: { '@id': 'https://eno.vn/tr/best-place-to-buy-iphone-vietnam' } })
    expect(article).not.toHaveProperty('mainEntityOfPage.reviewedBy')
    expect(jsonLd(page).map((n) => n['@type'])).not.toContain('Dataset')
    for (const stub of ['STUB-LISTING-RAIL', 'STUB-PRICE-LIST', 'STUB-NEW-IPHONE-BLOCK', 'STUB-CITE-BOX']) expect(page, stub).not.toContain(stub)
    // The English page's choice stays: no Sources list on this guide.
    expect(page).not.toContain('id="sources"')
    expect(page).toContain(trChrome('chrome')['Read the English original'])
    expect(page).toContain('href="/tr/vat-refund-phone-vietnam"') // a guide with a Turkish copy
    expect(page).toContain('href="/tr/buying-a-used-iphone-vietnam"')
    expect(page).not.toContain('href="/vat-refund-phone-vietnam"')
    // The other two, with their data, as the control: the English page shows its blocks and rail under the same stand-ins.
    const english = await html(m, 'best-place-to-buy-iphone-vietnam', 'en')
    for (const stub of ['STUB-LISTING-RAIL', 'STUB-PRICE-LIST', 'STUB-NEW-IPHONE-BLOCK']) expect(english, stub).toContain(stub)
    const used = await html(m, 'buying-a-used-iphone-vietnam', 'tr')
    expect(used).not.toContain('STUB-CITE-BOX')
    expect(jsonLd(used).map((n) => n['@type'])).not.toContain('Dataset')
    expect(await html(m, 'buying-a-used-iphone-vietnam', 'en')).toContain('STUB-CITE-BOX')
    // A link to a guide with no Turkish copy stays the English page.
    expect(await html(m, 'vat-refund-phone-vietnam', 'tr')).toContain('href="/chinh-hang-vs-xach-tay-vietnam"')
  })

  it('the sitemap submits the complete copy in an indexed folder only (not the Turkish one, noindex); links follow completeness alone', () => {
    expect(m.sitemap.articleFolderEntries('https://eno.vn', '/vat-refund-phone-vietnam')).toEqual(['  <url><loc>https://eno.vn/fr/vat-refund-phone-vietnam</loc></url>\n'])
    expect(m.sitemap.articleFolderEntries('https://eno.vn', '/best-place-to-buy-iphone-vietnam')).toEqual([])
    expect(m.sitemap.articleFolderEntries('https://eno.vn', '/samsung-galaxy-buying-guide-vietnam')).toEqual([])
    expect(m.sitemap.articleFolderEntries('https://eno.vn', '/hoan-thue-vat-mua-dien-thoai')).toEqual([])
    expect(m.lp.localizedHref('/vat-refund-phone-vietnam', 'tr')).toBe('/tr/vat-refund-phone-vietnam')
    expect(m.lp.localizedHref('/vat-refund-phone-vietnam', 'ja')).toBe('/vat-refund-phone-vietnam')
    expect(m.lp.pathInLanguage('/vat-refund-phone-vietnam', 'tr')).toBe('/tr/vat-refund-phone-vietnam')
  })

  it('the incomplete language renders nothing new: its segment is the English page', async () => {
    const { el } = await rendered(m, 'vat-refund-phone-vietnam', 'ja')
    expect(el.type).toBe(m.guide.PhoneGuidePage)
    expect(m.guide.phoneGuideFolder('ja', 'vat-refund-phone-vietnam')).toBeNull()
    expect(m.guide.phoneGuideFolder('tr', 'vat-refund-phone-vietnam')).toBe('tr')
    expect(() => m.guide.phoneGuideFolder('tr', 'hoan-thue-vat-mua-dien-thoai')).not.toThrow()
    expect(m.guide.phoneGuideFolder('tr', 'hoan-thue-vat-mua-dien-thoai')).toBeNull()
  })
})
