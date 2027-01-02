/**
 * A PHONE GUIDE'S PICTURES (2026-12-15, step 3 of the phone-guides plan): approved by a person in Reach, added to the guide's JSON by
 * scripts/carry-page-pictures.mjs, rendered as the teach guides' are — the hero in the lede row, each figure after its section, the
 * "AI illustration" label, the alt text and caption — while the share card and the JSON-LD image stay the guide's card.
 *
 * No phone guide has pictures yet, so the pictures here are a FIXTURE (nothing is written under src/content): the real guides, the
 * real renderer and SeoArticle, with `images` added to the parsed JSON. The page shell (header, footer, listing rail, ads) is stubbed.
 */
import { readFileSync } from 'node:fs'
import type { ReactElement, ReactNode } from 'react'
import { afterAll, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.stubEnv('NEXT_PUBLIC_SUPABASE_URL', 'https://sb.eno.vn')
  return {
    /** slug → the `images` the guide's JSON is given for this test (none: the guide as committed). */
    pictures: {} as Record<string, unknown>,
    /** The fixture's translation of the Korean folder copy's picture words. */
    ko: {} as Record<string, string>,
    lang: 'en',
  }
})
vi.mock('@/components/marketplace/header', () => ({ Header: () => null }))
vi.mock('@/components/marketplace/footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/seo-listing-rail', () => ({ SeoListingRail: () => null }))
vi.mock('@/components/marketplace/adsense-slot', () => ({ AdSenseSlot: () => null }))
vi.mock('./guide-promo', () => ({ GuidePromoShelf: () => null }))
vi.mock('@/context/language-context', async (orig) => ({ ...(await orig<Record<string, unknown>>()), useLanguage: () => ({ lang: h.lang }) }))
vi.mock('@/lib/phone-guides/content', async (orig) => {
  const real = await orig<typeof import('@/lib/phone-guides/content')>()
  return {
    ...real,
    // ⛔ Every case starts from a guide WITHOUT pictures, whatever the real file holds: this file is on the picture carry's test list
    // (scripts/carry-page-pictures.mjs), and a case that read the real pictures would fail the first real carry, which then undoes itself.
    phoneGuideContent: (slug: string) => {
      const g = real.phoneGuideContent(slug)
      if (!g) return g
      const bare = { ...g }
      delete bare.images
      return h.pictures[slug] ? { ...bare, images: h.pictures[slug] } : bare
    },
  }
})
vi.mock('@/lib/i18n/article-text', async (orig) => {
  const real = await orig<typeof import('@/lib/i18n/article-text')>()
  return {
    ...real,
    articleStrings: async (lang: string, family: Parameters<typeof real.articleStrings>[1], slug: string) =>
      lang === 'ko' && family === 'phone-guides' ? h.ko : real.articleStrings(lang, family, slug),
  }
})

const React = await import('react')
const { renderToStaticMarkup } = await import('react-dom/server')
const { PhoneGuideFolderPage, PhoneGuidePage, phoneGuideArticle, phoneGuideFolderArticle, phoneGuideMetadata } = await import('./phone-guide')
const { phoneGuideContent } = await import('@/lib/phone-guides/content')
const { phoneGuideSchema } = await import('@/lib/phone-guides/schema')
const { guideCardPaths } = await import('@/lib/guide-cards')

afterAll(() => vi.unstubAllEnvs())

const EN = 'vat-refund-phone-vietnam'
const VI = 'hoan-thue-vat-mua-dien-thoai'
const HERO = 'a'.repeat(64)
const FIG = 'b'.repeat(64)
const STORAGE = 'https://sb.eno.vn/storage/v1/object/public/listings/guides/'
type Pics = { hero: { id: string; w: number; h: number; alt: string; caption: string }; figures: { id: string; w: number; h: number; alt: string; caption?: string; after: string }[] }

/** Pictures for one guide, the figure after its second section; the schema must take them, as it takes the carry's. */
function picturesFor(slug: string, words: { heroAlt: string; caption: string; figAlt: string }): Pics {
  const g = phoneGuideContent(slug)!
  const images: Pics = {
    hero: { id: HERO, w: 1600, h: 900, alt: words.heroAlt, caption: words.caption },
    figures: [{ id: FIG, w: 1600, h: 1200, alt: words.figAlt, after: g.sections[1].id }],
  }
  expect(phoneGuideSchema.safeParse({ ...g, images }).success, slug).toBe(true)
  return images
}
const EN_WORDS = { heroAlt: 'A traveller handing a phone box and its receipt over an airport refund counter', caption: 'The refund counter is after passport control.', figAlt: 'A VAT refund invoice lying beside a passport on a desk' }
const VI_WORDS = { heroAlt: 'Một hành khách đưa hộp điện thoại và hóa đơn qua quầy hoàn thuế ở sân bay', caption: 'Quầy hoàn thuế nằm sau khu kiểm tra hộ chiếu.', figAlt: 'Hóa đơn hoàn thuế VAT đặt cạnh hộ chiếu trên bàn' }

/** SeoArticle's HTML: function components called down to its first host element, then rendered (the parity harness's way). */
async function render(node: ReactNode, lang: string): Promise<string> {
  h.lang = lang
  let n: unknown = node
  while (React.isValidElement(n) && typeof n.type === 'function') n = await (n.type as (p: unknown) => unknown)(n.props)
  return renderToStaticMarkup(n as ReactElement)
}
const jsonLd = (s: string) => [...s.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)].map((x) => JSON.parse(x[1]) as Record<string, unknown>)
const article = (s: string) => jsonLd(s).find((n) => n['@type'] === 'Article')!
const at = (html: string, needle: string) => {
  const i = html.indexOf(needle)
  expect(i, needle).toBeGreaterThanOrEqual(0)
  return i
}
/** The next section of the guide after `id`: where a figure placed after `id` must already have been drawn. */
const nextSection = (slug: string, id: string) => {
  const ids = phoneGuideContent(slug)!.sections.map((s) => s.id)
  return ids[ids.indexOf(id) + 1]
}

describe('a phone guide with pictures', () => {
  it('the hero opens the lede row — after the lede, before the page\'s own blocks and the first section; the figure ends its section', async () => {
    h.pictures = {}
    const before = await render(<PhoneGuidePage slug={EN} ledeRow={<p id="page-row" />} />, 'en')
    const pics = picturesFor(EN, EN_WORDS)
    h.pictures = { [EN]: pics }
    const html = await render(<PhoneGuidePage slug={EN} ledeRow={<p id="page-row" />} />, 'en')
    const g = phoneGuideContent(EN)!
    // Each picture once, from eno's storage by its id, with its alt text, labelled an AI illustration, the hero's caption beside it.
    for (const id of [HERO, FIG]) expect(html).toContain(encodeURIComponent(`${STORAGE}${id}.webp`))
    expect(html.match(/AI illustration/g)).toHaveLength(2)
    expect(html).toContain(`alt="${EN_WORDS.heroAlt}"`)
    expect(html).toContain(`alt="${EN_WORDS.figAlt}"`)
    expect(html).toContain(` · ${EN_WORDS.caption}`)
    // The hero: under the intro, before the page's row and the first section.
    const hero = at(html, `alt="${EN_WORDS.heroAlt}"`)
    expect(hero).toBeGreaterThan(at(html, g.intro.slice(0, 40)))
    expect(hero).toBeLessThan(at(html, 'id="page-row"'))
    expect(hero).toBeLessThan(at(html, `id="${g.sections[0].id}"`))
    // The figure: after its section's heading and words, before the next section.
    const after = pics.figures[0].after
    const fig = at(html, `alt="${EN_WORDS.figAlt}"`)
    expect(fig).toBeGreaterThan(at(html, `id="${after}"`))
    expect(fig).toBeLessThan(at(html, `id="${nextSection(EN, after)}"`))
    // ⛔ The JSON-LD image is the guide's card, exactly as without pictures; no picture is in any JSON-LD.
    expect(article(html).image).toEqual(article(before).image)
    expect(JSON.stringify(jsonLd(html))).not.toContain(HERO)
    expect(phoneGuideArticle(EN).image).toEqual(guideCardPaths(EN))
  })

  it('⛔ the share card stays the guide\'s: the head is the same with pictures as without', () => {
    h.pictures = {}
    const without = phoneGuideMetadata(EN)
    h.pictures = { [EN]: picturesFor(EN, EN_WORDS) }
    expect(phoneGuideArticle(EN)).toHaveProperty('ledeRow') // the pictures do reach the page, so the head below is compared with them
    expect(phoneGuideMetadata(EN)).toEqual(without)
    expect(JSON.stringify(phoneGuideMetadata(EN))).not.toContain(HERO)
  })

  it('a Vietnamese pair carries its own pictures (its own file), labelled in Vietnamese', async () => {
    h.pictures = { [VI]: picturesFor(VI, VI_WORDS) }
    const html = await render(<PhoneGuidePage slug={VI} />, 'vi')
    expect(html.match(/Ảnh minh hoạ tạo bằng AI/g)).toHaveLength(2)
    expect(html).not.toContain('AI illustration')
    expect(html).toContain(`alt="${VI_WORDS.heroAlt}"`)
    expect(html).toContain(` · ${VI_WORDS.caption}`)
    // The English page is untouched by its pair's pictures.
    expect(await render(<PhoneGuidePage slug={EN} />, 'en')).not.toContain(HERO)
  })

  it('a language-folder copy shows the same pictures, its alt texts and captions in the language, the label in the folder\'s words', async () => {
    h.pictures = { [EN]: picturesFor(EN, EN_WORDS) }
    h.ko = { [EN_WORDS.heroAlt]: `ko:${EN_WORDS.heroAlt}`, [EN_WORDS.caption]: `ko:${EN_WORDS.caption}`, [EN_WORDS.figAlt]: `ko:${EN_WORDS.figAlt}` }
    const label = (JSON.parse(readFileSync('src/content/i18n/ko/article-chrome/chrome.json', 'utf8')) as { strings: Record<string, string> }).strings['AI illustration']
    expect(label).toBeTruthy()
    const html = await render(<PhoneGuideFolderPage slug={EN} folder="ko" />, 'ko')
    expect(html.split(label).length - 1).toBe(2)
    expect(html).toContain(`alt="ko:${EN_WORDS.heroAlt}"`)
    expect(html).toContain(`alt="ko:${EN_WORDS.figAlt}"`)
    expect(html).toContain(` · ko:${EN_WORDS.caption}`)
    expect(html).not.toContain(` · ${EN_WORDS.caption}`)
    const fig = at(html, `alt="ko:${EN_WORDS.figAlt}"`)
    const after = phoneGuideContent(EN)!.sections[1].id
    expect(fig).toBeGreaterThan(at(html, `id="${after}"`))
    expect(fig).toBeLessThan(at(html, `id="${nextSection(EN, after)}"`))
    // A folder copy's lede row is the guide's own (no page blocks), and its JSON-LD image is still the card.
    expect((await phoneGuideFolderArticle(EN, 'ko')).image).toEqual(guideCardPaths(EN))
    expect(JSON.stringify(jsonLd(html))).not.toContain(HERO)
  })

  it('with no pictures, as every guide today: no figure, and no lede row a page did not ask for', async () => {
    h.pictures = {}
    expect(phoneGuideArticle(EN)).not.toHaveProperty('ledeRow')
    expect((await phoneGuideFolderArticle(EN, 'ko'))).not.toHaveProperty('ledeRow')
    const html = await render(<PhoneGuidePage slug={EN} />, 'en')
    expect(html).not.toContain('<figure')
    expect(html).not.toContain('AI illustration')
  })
})
