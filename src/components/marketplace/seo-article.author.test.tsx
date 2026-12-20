/**
 * The reviewer byline under every guide a person approved on record (owner 2026-11-26; "Reviewed and approved by" since 2026-12-21,
 * Google audit: the guides are drafted with AI, so a person under "Written by" was deceptive authorship): the reviewer of the
 * ARTICLE's language — English Shanazar Babakulyyev (COO), Vietnamese Nguyễn Quốc Lập (Chuyên viên Marketing — partner.eno.vn's
 * Vietnamese for Marketing Executive), with the photo from eno's partner page — printed under the article and declared as the
 * WebPage's JSON-LD `reviewedBy` (a Person working for the site's Organization). The Article's `author` is the Organization, always.
 * No approval on record, no person; a hub (`byline: false`) has neither. Stand-ins for the chrome and the database reads, as in
 * seo-article.approved.test.tsx.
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

const ORG = { '@type': 'Organization', '@id': 'https://eno.vn/#organization', name: 'eno.vn', url: 'https://eno.vn' }
const APPROVED: ArticleContent = { ...BASE, approved: { on: '2026-11-13', how: '/how-we-make-guides', inReach: true } }

describe('SeoArticle — the reviewer byline', () => {
  it('an English article a person approved: "Reviewed and approved by" Shanazar Babakulyyev, COO — the WebPage\'s reviewedBy, never the author', async () => {
    const { html, article } = await render(APPROVED)
    expect(html).toMatch(/<section aria-label="Reviewed and approved by"[^>]*>/)
    expect(html).not.toContain('Written by')
    expect(html).toContain('Shanazar Babakulyyev')
    expect(html).toContain('COO, eno.vn')
    expect(html).toMatch(/<img[^>]*src="\/team\/shanazar-babakulyyev\.webp"[^>]*alt="Shanazar Babakulyyev"|<img[^>]*alt="Shanazar Babakulyyev"[^>]*src="\/team\/shanazar-babakulyyev\.webp"/)
    expect(article.author).toEqual(ORG)
    expect(article.mainEntityOfPage.reviewedBy).toEqual({
      '@type': 'Person', name: 'Shanazar Babakulyyev', jobTitle: 'COO', image: 'https://eno.vn/team/shanazar-babakulyyev.webp',
      url: 'https://www.linkedin.com/in/babakulyyev-shanazar-8068b1188/',
      sameAs: ['https://www.linkedin.com/in/babakulyyev-shanazar-8068b1188/'],
      worksFor: ORG,
    })
    // The name links to his LinkedIn (owner 2026-11-27), in a new tab — not rel="author": he reviewed it.
    expect(html).toMatch(/<a href="https:\/\/www\.linkedin\.com\/in\/babakulyyev-shanazar-8068b1188\/" target="_blank" rel="noopener noreferrer"[^>]*>Shanazar Babakulyyev<svg/)
    expect(html).not.toContain('rel="author')
    expect(html).toContain('<span class="sr-only"> (LinkedIn)</span>')
    // The byline sits under the article body, before "Keep reading" and the FAQ.
    expect(html.indexOf('Section one')).toBeLessThan(html.indexOf('aria-label="Reviewed and approved by"'))
  })

  it('a Vietnamese article names no person until Reach records Lập\'s own approvals (article-authors.ts VI_REVIEWER_RECORDED)', async () => {
    const { html, article } = await render({ ...APPROVED, lang: 'vi', canonical: '/huong-dan/a-guide', approved: { on: '2026-12-21', how: '/vi/how-we-make-guides', inReach: true } })
    expect(html).not.toMatch(/<section aria-label="Kiểm tra và duyệt bài"/)
    expect(html).not.toContain('Nguyễn Quốc Lập')
    expect(html).not.toContain('Shanazar Babakulyyev')
    expect(html).toContain('Đội ngũ eno.vn duyệt ngày')
    expect(article.author).toEqual(ORG)
    expect(article.mainEntityOfPage.reviewedBy).toMatchObject({ '@type': 'Organization' })
  })

  it('⛔ no approval on record (a phone guide, a hand-written page): no person anywhere — on the page or in the markup', async () => {
    const { html, article } = await render(BASE)
    expect(html).not.toContain('Shanazar Babakulyyev')
    expect(html).not.toContain('Reviewed and approved by')
    expect(html).not.toContain('linkedin.com/in/')
    expect(article.author).toEqual(ORG)
    expect(article.mainEntityOfPage).not.toHaveProperty('reviewedBy')
  })

  it('⛔ a /fr machine translation of an approved English guide names no reviewer: no byline, no reviewedBy — only "Drafted with AI" (gate 2026-12-21)', async () => {
    // Even if a caller passes an approval: the person approved the English, never read this text.
    for (const extra of [{}, { approved: { on: '2026-11-01', how: '/how-we-make-guides' } }]) {
      const { html, article } = await render({ ...BASE, lang: 'fr', canonical: '/fr/guides/a-guide', translationOf: '/guides/a-guide', ...extra })
      expect(html).toContain('This page is a machine translation of the English guide')
      expect(html).not.toContain('Shanazar Babakulyyev')
      expect(html).not.toContain('Nguyễn Quốc Lập')
      expect(html).not.toContain('linkedin.com/in/')
      expect(html).toContain('Drafted with AI')
      expect(article.author).toEqual(ORG)
      expect(article.mainEntityOfPage).not.toHaveProperty('reviewedBy')
      expect(article.mainEntityOfPage).not.toHaveProperty('lastReviewed')
    }
  })

  it('a hub (byline: false) prints no byline and keeps the Organization as author', async () => {
    const { html, article } = await render({ ...APPROVED, byline: false })
    expect(html).not.toContain('Shanazar Babakulyyev')
    expect(html).not.toContain('Reviewed and approved by')
    expect(html).not.toContain('linkedin.com/in/')
    expect(article.author).toEqual(ORG)
  })

  it('⛔ eno.forum (the visa and itinerary desk) prints no byline and declares no Person: the reviewers are eno.vn\'s officers', async () => {
    vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'services')
    vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://www.eno.forum')
    vi.resetModules()
    try {
      const { SeoArticle: ForumArticle } = await import('./seo-article')
      const html = renderToStaticMarkup(await ForumArticle({ content: { ...BASE, approved: { on: '2026-11-01', how: '/how-we-make-guides' } } }))
      expect(html).not.toContain('Shanazar Babakulyyev')
      expect(html).not.toContain('Reviewed and approved by')
      const article = [...html.matchAll(/<script type="application\/ld\+json">(.*?)<\/script>/g)].map((m) => JSON.parse(m[1])).find((n) => n['@type'] === 'Article')
      expect(article.author['@type']).toBe('Organization')
      expect(article.mainEntityOfPage.reviewedBy['@type']).toBe('Organization')
    } finally {
      vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace')
      vi.stubEnv('NEXT_PUBLIC_APP_URL', 'https://eno.vn')
      vi.resetModules()
    }
  })
})
