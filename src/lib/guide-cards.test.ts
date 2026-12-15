import { readFileSync } from 'node:fs'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { fontMetrics, woff2ToSfnt } from '@/lib/sfnt'

/**
 * THE HAND-WRITTEN GUIDES' CARDS (guide-cards.ts, src/app/og/guide/[...card]/route.tsx): one per phone and marketplace guide, in
 * Google's three Article shapes; what each says, that it fits whole, that every guide page hands its own to SeoArticle, and the
 * route that draws them. The registries and the font are the real ones.
 */
vi.setConfig({ testTimeout: 30_000 })

let cards: typeof import('./guide-cards')
let route: typeof import('@/app/og/guide/[...card]/route')
let fitTitle: typeof import('./teach-guides/share-cards').fitTitle
let ARTICLE: typeof import('./teach-guides/share-cards').TEACH_CARD_ARTICLE
let GUIDES: { slug: string; label: string; lang?: 'en' | 'vi' }[]

beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.resetModules()
  cards = await import('./guide-cards')
  route = await import('@/app/og/guide/[...card]/route')
  ;({ fitTitle, TEACH_CARD_ARTICLE: ARTICLE } = await import('./teach-guides/share-cards'))
  GUIDES = [...(await import('./phone-guides')).PHONE_GUIDES, ...(await import('./expat-guides')).MARKETPLACE_GUIDES]
})
afterAll(() => {
  vi.unstubAllEnvs()
})

const metrics = fontMetrics(woff2ToSfnt(readFileSync('src/fonts/open-runde-bold.woff2')))
const get = (card: string[]) => route.GET(new Request(`https://eno.vn/og/guide/${card.join('/')}`), { params: Promise.resolve({ card }) })
const pngSize = (b: Buffer) => ({ png: b.subarray(1, 4).toString('latin1'), width: b.readUInt32BE(16), height: b.readUInt32BE(20) })

describe('a card for every phone and marketplace guide, in Google’s three Article shapes', () => {
  it('the build renders exactly these: each guide at 1200x675, 1200x900 and 1200x1200', () => {
    expect(ARTICLE.map((s) => s.name)).toEqual(['1200x675', '1200x900', '1200x1200'])
    expect(cards.guideCardParams()).toEqual(GUIDES.flatMap((g) => ARTICLE.map((s) => ({ card: [g.slug, `${s.name}.png`] }))))
  })

  it('a guide hands SeoArticle its three paths; an unknown slug none', () => {
    expect(cards.guideCardPaths('best-place-to-buy-iphone-vietnam')).toEqual(
      ['1200x675', '1200x900', '1200x1200'].map((s) => `/og/guide/best-place-to-buy-iphone-vietnam/${s}.png`),
    )
    expect(cards.guideCardPaths('no-such-guide')).toEqual([])
  })

  it('says the guide’s own short name, the library’s name in its language, and the wordmark', () => {
    expect(cards.guideCardText('best-place-to-buy-iphone-vietnam')).toEqual({ series: 'Guides', title: 'Where to buy an iPhone in Vietnam', mark: 'eno.vn' })
    const vi = GUIDES.find((g) => g.lang === 'vi')!
    expect(cards.guideCardText(vi.slug)).toEqual({ series: 'Hướng dẫn', title: vi.label, mark: 'eno.vn' })
    expect(cards.guideCardText('no-such-guide')).toBeNull()
  })

  it('every character of every card is in the face, and every name fits whole in every shape', () => {
    for (const g of GUIDES) {
      const t = cards.guideCardText(g.slug)!
      expect([...`${t.series.toUpperCase()}${t.title}${t.mark}`].filter((ch) => metrics.advance(ch) === undefined), g.slug).toEqual([])
      for (const shape of ARTICLE) {
        const fit = fitTitle(t.title, shape, metrics)
        expect(fit.fits, `${g.slug} ${shape.name}`).toBe(true)
        expect(fit.lines.join(' ').replace(/\s+/g, ' '), `${g.slug} ${shape.name}`).toBe(t.title.replace(/\s+/g, ' '))
      }
    }
  })

  it('every guide page that is an article hands SeoArticle its own card, and only its own', () => {
    // A registry guide drawn by another component (the vehicle hubs: VehicleHub) prints no Article of SeoArticle's; its card is unused.
    // A phone guide whose words are data (2026-12-15) renders PhoneGuidePage, which hands SeoArticle `guideCardPaths(slug)` for the
    // slug its page gives it: the page must give its own.
    const page = (g: { slug: string }) => readFileSync(`src/app/[lang]/${g.slug}/page.tsx`, 'utf8')
    const articles = GUIDES.filter((g) => page(g).includes('<SeoArticle'))
    const phoneData = GUIDES.filter((g) => page(g).includes('<PhoneGuidePage'))
    expect(articles.length + phoneData.length).toBeGreaterThanOrEqual(45)
    for (const g of articles) {
      const src = page(g)
      expect(src, g.slug).toMatch(new RegExp(`image: guideCardPaths\\((?:SLUG|'${g.slug}')\\),`))
      if (src.includes('image: guideCardPaths(SLUG)')) expect(src, g.slug).toContain(`const SLUG = '${g.slug}'`)
    }
    expect(phoneData.length).toBeGreaterThanOrEqual(16)
    for (const g of phoneData) {
      const src = page(g)
      expect(src, g.slug).toContain(`const SLUG = '${g.slug}'`)
      expect([...src.matchAll(/<PhoneGuidePage\b[^>]*>/g)].every((m) => m[0].includes('slug={SLUG}')), g.slug).toBe(true)
    }
    expect(readFileSync('src/components/marketplace/phone-guide.tsx', 'utf8')).toContain('image: guideCardPaths(slug),')
  })

  it('anything else is no card: an unknown slug or shape, the link-preview shape, a missing or extra segment', () => {
    for (const card of [['no-such-guide', '1200x675.png'], ['best-place-to-buy-iphone-vietnam', '1200x630.png'], ['best-place-to-buy-iphone-vietnam'], ['a', 'b', '1200x675.png']])
      expect(cards.parseGuideCard(card), card.join('/')).toBeNull()
  })
})

describe('the route', () => {
  it('draws a PNG of the shape it was asked for, an English and a Vietnamese guide, with the share cards’ cache lane', async () => {
    const vi = GUIDES.find((g) => g.lang === 'vi')!.slug
    for (const [card, width, height] of [
      [['best-place-to-buy-iphone-vietnam', '1200x675.png'], 1200, 675],
      [[vi, '1200x900.png'], 1200, 900],
      [['furnishing-a-home-in-vietnam', '1200x1200.png'], 1200, 1200],
    ] as const) {
      const res = await get([...card])
      expect(res.status, card.join('/')).toBe(200)
      expect(res.headers.get('content-type')).toBe('image/png')
      expect(res.headers.get('cache-control')).toBe('public, max-age=3600, s-maxage=2592000, stale-while-revalidate=86400')
      expect(pngSize(Buffer.from(await res.arrayBuffer()))).toEqual({ png: 'PNG', width, height })
    }
  })

  it('404s anything parseGuideCard refuses, and is a static route', async () => {
    expect((await get(['no-such-guide', '1200x675.png'])).status).toBe(404)
    expect(route.dynamic).toBe('force-static')
    expect(route.dynamicParams).toBe(false)
  })

  it('its face ships in the image: read by a literal path the build traces, and named for the route in next.config.ts', () => {
    const font = 'src/fonts/open-runde-bold.woff2'
    expect(readFileSync('src/app/og/guide/[...card]/route.tsx', 'utf8')).toContain(`join(process.cwd(), ${font.split('/').map((p) => `'${p}'`).join(', ')})`)
    expect(readFileSync('next.config.ts', 'utf8')).toContain(`"/og/guide/**": ["./${font}"]`)
  })

  it('⛔ eno.forum hands no card and renders none', async () => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'services')
    vi.resetModules()
    try {
      const forumCards = await import('./guide-cards')
      const forum = await import('@/app/og/guide/[...card]/route')
      expect(forumCards.guideCardPaths('best-place-to-buy-iphone-vietnam')).toEqual([])
      expect(forum.generateStaticParams()).toEqual([])
      const res = await forum.GET(new Request('https://www.eno.forum/og/guide/x/1200x675.png'), { params: Promise.resolve({ card: ['best-place-to-buy-iphone-vietnam', '1200x675.png'] }) })
      expect(res.status).toBe(404)
    } finally {
      vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
      vi.resetModules()
    }
  })
})
