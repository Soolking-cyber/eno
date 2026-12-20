/**
 * The AI line and its markup (owner 2026-12-21; gate 2026-12-21). EVERY guide says "Drafted with AI", linked to how guides are made —
 * with or without an approval, and on a folder copy in the folder's words. A person is named only with a current approval of this
 * version on record: "Reviewed and approved by <name>, <role>, on <date>", and the WebPage carries `reviewedBy` + `lastReviewed`.
 * Never on a folder copy. Its sources become the Article's `citation`. Stand-ins for the chrome and the database reads, as in
 * seo-article.image.test.tsx.
 */
import { createElement, type ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import type { ArticleContent } from './seo-article'

vi.mock('./header', () => ({ Header: () => null }))
vi.mock('./footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/cross-site-promo', () => ({ CrossSitePromo: () => null }))
vi.mock('./seo-article-related', () => ({ keepReading: (related?: unknown[]) => related ?? [] }))
vi.mock('./seo-listing-rail', () => ({ SeoListingRail: () => null }))
vi.mock('./here-link', () => ({ HereLink: ({ href, children }: { href: string; children: ReactNode }) => <a href={href}>{children}</a> }))
vi.mock('@/components/marketplace/live-count', () => ({ LiveCounts: () => null }))

let SeoArticle: typeof import('./seo-article').SeoArticle

beforeAll(async () => {
  vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
  vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
  vi.resetModules()
  ;({ SeoArticle } = await import('./seo-article'))
})
afterAll(() => {
  vi.unstubAllEnvs()
})

const BASE: ArticleContent = {
  eyebrow: 'Guide',
  h1: 'A guide heading',
  intro: 'The lede paragraph.',
  canonical: '/guides/a-guide',
  published: '2026-11-12',
  lang: 'en',
  sections: [{ id: 'one', title: 'Section one', body: createElement('p', null, 'first') }],
  faqs: [],
}

async function render(content: ArticleContent) {
  const html = renderToStaticMarkup(await SeoArticle({ content }))
  const nodes = [...html.matchAll(/<script type="application\/ld\+json">(.*?)<\/script>/g)].map((m) => JSON.parse(m[1]))
  const article = nodes.find((n) => n['@type'] === 'Article') as Record<string, unknown> & { mainEntityOfPage: Record<string, unknown> }
  return { html, article }
}

describe('SeoArticle — the AI line, and a name only with a current approval', () => {
  it('no approval on record: "Drafted with AI" linked to how guides are made, and no name anywhere', async () => {
    const { html, article } = await render(BASE)
    expect(html).toMatch(/<a[^>]*href="\/how-we-make-guides"[^>]*>Drafted with AI<\/a>/)
    expect(html).not.toContain('Reviewed and approved by')
    expect(html).not.toContain('Shanazar Babakulyyev')
    expect(article.mainEntityOfPage).toEqual({ '@type': 'WebPage', '@id': 'https://eno.vn/guides/a-guide' })
  })

  it('an approved, current guide: the AI line and "Reviewed and approved by <name>, <role>, on <date>" — and the WebPage says the same', async () => {
    const { html, article } = await render({ ...BASE, approved: { on: '2026-11-13', how: '/how-we-make-guides', inReach: true } })
    expect(html).toMatch(/<a[^>]*href="\/how-we-make-guides"[^>]*>Drafted with AI<\/a> · Reviewed and approved by Shanazar Babakulyyev, COO, on <time dateTime="2026-11-13">[^<]+<\/time>/)
    expect(html).not.toContain('facts checked')
    expect(html).not.toContain('sources below')
    expect(article.mainEntityOfPage).toMatchObject({ '@type': 'WebPage', reviewedBy: { '@type': 'Person', name: 'Shanazar Babakulyyev' }, lastReviewed: '2026-11-13' })
  })

  it('an approval not made in eno Reach (a teach guide\'s registry date) names the eno.vn team, never a person', async () => {
    const { html, article } = await render({ ...BASE, approved: { on: '2026-11-13', how: '/how-we-make-guides' } })
    expect(html).toMatch(/>Drafted with AI<\/a> · Approved by the eno\.vn team on <time dateTime="2026-11-13">/)
    expect(html).not.toContain('Shanazar Babakulyyev')
    expect(article.mainEntityOfPage).toMatchObject({ reviewedBy: { '@type': 'Organization' }, lastReviewed: '2026-11-13' })
  })

  it('in the article\'s language: a Vietnamese guide says "Soạn bằng AI" and the eno.vn team\'s approval date, naming no person', async () => {
    const { html, article } = await render({ ...BASE, lang: 'vi', canonical: '/huong-dan/a-guide', approved: { on: '2026-12-21', how: '/vi/how-we-make-guides' } })
    expect(html).toMatch(/href="\/vi\/how-we-make-guides"[^>]*>Soạn bằng AI<\/a> · Đội ngũ eno\.vn duyệt ngày <time dateTime="2026-12-21">/)
    expect(html).not.toContain('Nguyễn Quốc Lập')
    expect(html).not.toContain('Drafted with AI')
    expect(article.mainEntityOfPage).toMatchObject({ reviewedBy: { '@type': 'Organization' }, lastReviewed: '2026-12-21' })
    expect((await render({ ...BASE, lang: 'vi', canonical: '/huong-dan/a-guide' })).html).toMatch(/href="\/vi\/how-we-make-guides"[^>]*>Soạn bằng AI<\/a>/)
  })

  it('a folder copy: "Drafted with AI" in the folder\'s words and its machine-translation note, and no name even if an approval is passed', async () => {
    const { html, article } = await render({
      ...BASE, lang: 'fr', canonical: '/fr/guides/a-guide', translationOf: '/guides/a-guide', approved: { on: '2026-11-13', how: '/how-we-make-guides' },
      words: { 'Drafted with AI': 'Rédigé avec l’IA' },
    })
    expect(html).toMatch(/<a[^>]*href="\/how-we-make-guides"[^>]*>Rédigé avec l’IA<\/a>/)
    expect(html).toContain('This page is a machine translation of the English guide')
    expect(html).not.toContain('Shanazar Babakulyyev')
    expect(article.mainEntityOfPage).not.toHaveProperty('reviewedBy')
    expect(article.mainEntityOfPage).not.toHaveProperty('lastReviewed')
  })

  it('a hub (byline: false) carries no AI line and no name', async () => {
    const { html } = await render({ ...BASE, byline: false, approved: { on: '2026-11-13', how: '/how-we-make-guides' } })
    expect(html).not.toContain('Drafted with AI')
    expect(html).not.toContain('Shanazar Babakulyyev')
  })

  it('its sources are the Article\'s citation; none given, none claimed', async () => {
    const { article } = await render({ ...BASE, citations: [{ name: 'Law on Road Traffic 2024, Article 57', url: 'https://example.gov.vn/a57' }] })
    expect(article.citation).toEqual([{ '@type': 'CreativeWork', name: 'Law on Road Traffic 2024, Article 57', url: 'https://example.gov.vn/a57' }])
    expect((await render(BASE)).article).not.toHaveProperty('citation')
    expect((await render({ ...BASE, citations: [] })).article).not.toHaveProperty('citation')
  })
})
