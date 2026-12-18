/**
 * "Start here" links (src/lib/topic-hubs.ts, owner 2026-12-18): a guide of a subject opens Keep reading with its subject's "Start here" guide and listings page,
 * marked data-topic-link; the "Start here" guide lists its subject's guides under a <p> (never a heading: Reach reads passages by heading), marked
 * data-topic-list; a folder copy gets neither. The real generated subjects (src/generated/topic-hubs.json), stand-ins for the chrome as in
 * seo-article.approved.test.tsx.
 */
import { createElement, type ReactNode } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import data from '@/generated/topic-hubs.json'
import type { ArticleContent } from './seo-article'
import type { TopicHubs } from '@/lib/topic-hubs'

vi.mock('./header', () => ({ Header: () => null }))
vi.mock('./footer', () => ({ Footer: () => null }))
vi.mock('@/components/marketplace/cross-site-promo', () => ({ CrossSitePromo: () => null }))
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
afterAll(() => { vi.unstubAllEnvs() })

const cars = (data as TopicHubs).en!.cars
const pillar = cars.pillar!
const guide = cars.pages.find((p) => p.path !== pillar.path)!
const base = (canonical: string, extra: Partial<ArticleContent> = {}): ArticleContent => ({
  eyebrow: 'Guide', h1: 'A heading', intro: 'The lede.', canonical, published: '2026-11-12', lang: 'en',
  sections: [{ id: 'one', title: 'Section one', body: createElement('p', null, 'first') }], faqs: [], ...extra,
})
const html = async (c: ArticleContent) => renderToStaticMarkup(await SeoArticle({ content: c }))
const keepReading = (h: string) => h.slice(h.indexOf('Keep reading'))

describe('"Start here" links in Keep reading', () => {
  it('a guide of a subject: its "Start here" guide first, then the listings page, both marked', async () => {
    const k = keepReading(await html(base(guide.path)))
    const first = k.indexOf(`href="${pillar.path}"`), second = k.indexOf(`href="${cars.money}"`)
    expect(first).toBeGreaterThan(0)
    expect(second).toBeGreaterThan(first)
    const anchor = (href: string) => k.match(new RegExp(`<a[^>]*href="${href}"[^>]*>`))?.[0] ?? ''
    expect(anchor(pillar.path)).toContain('data-topic-link=""')
    expect(anchor(cars.money!)).toContain('data-topic-link=""')
    expect(k).toContain('Start here: the guide to read first on cars and drivers.')
    expect(k).not.toContain('data-topic-list')
  })

  it('the "Start here" guide: the listings card, then every guide of its subject under a <p>, marked; no heading of its own', async () => {
    const k = keepReading(await html(base(pillar.path)))
    expect(k).toContain(`href="${cars.money}"`)
    expect(k).toContain('<p class="mb-3 text-base font-bold text-foreground lg:text-lg">All guides on cars and drivers</p>')
    expect((k.match(/data-topic-list=""/g) ?? []).length).toBe(cars.pages.length - 1)
    expect(k.slice(0, k.indexOf('All guides on'))).not.toMatch(/<h[1-6][^>]*>(?!Keep reading)/)
  })

  it('a folder copy gets neither: its Keep reading is the page\'s own', async () => {
    const h = await html(base(guide.path, { translationOf: guide.path, lang: 'fr' }))
    expect(h).not.toContain('data-topic-link')
    expect(h).not.toContain('data-topic-list')
  })

  it('a page in no subject is unchanged', async () => {
    const h = await html(base('/guides/not-in-any-subject'))
    expect(h).not.toContain('data-topic')
  })
})
