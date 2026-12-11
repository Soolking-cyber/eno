import * as React from 'react'
import { renderToString } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'

vi.mock('server-only', () => ({}))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en' }) }))
vi.mock('@/lib/model-pages', () => ({ modelPagePath: (slug: string, lang: string) => (lang === 'vi' ? `/gia/${slug}` : `/price/${slug}`) }))

import { SITE_NAME } from '@/lib/edition'
import { IphonePriceList } from './iphone-price-list'

const PRICES = {
  computedAt: '2026-12-11T03:00:00.000Z',
  rows: [
    { slug: 'apple-iphone-16', name: 'Apple iPhone 16', n: 6, sellers: 3, p25: 17_100_000, p75: 17_600_000 },
    { slug: 'apple-iphone-13', name: 'Apple iPhone 13', n: 1234, sellers: 40, p25: 8_700_000, p75: 9_500_000 },
  ],
}
const text = (html: string) => html.replace(/<[^>]+>/g, '').replace(/&#x27;|&#39;/g, "'").replace(/&amp;/g, '&')

describe('IphonePriceList (src/lib/iphone-prices.ts)', () => {
  it('English: each model linked to its price page, its typical asking range and count, and what the figures are', () => {
    const html = renderToString(<IphonePriceList lang="en" prices={PRICES} cite="here" />)
    expect(html).toContain('href="/price/apple-iphone-16"')
    const t = text(html)
    expect(t).toContain(`iPhone asking prices on ${SITE_NAME}`)
    expect(t).toContain('Apple iPhone 16: typically ')
    expect(t).toContain('(1,234 listings)')
    // ⛔ never "used prices": the band is every condition and storage size, and asking, not sold
    expect(t).toContain('new and used, every storage size')
    expect(t).toContain('not what phones sold for')
    expect(html).toContain('href="/iphone-prices-vietnam.csv"')
    expect(html).toContain('href="#cite"')
  })

  it('Vietnamese: its own price pages and words; elsewhere the terms link to the dataset\'s home', () => {
    const html = renderToString(<IphonePriceList lang="vi" prices={PRICES} cite="home" />)
    expect(html).toContain('href="/gia/apple-iphone-13"')
    const t = text(html)
    expect(t).toContain(`Giá rao iPhone trên ${SITE_NAME}`)
    expect(t).toContain('(1.234 tin)')
    expect(t).toContain('gồm máy mới và đã qua sử dụng')
    expect(html).toContain('href="/buying-a-used-iphone-vietnam#cite"')
  })

  it('renders nothing without rows', () => {
    expect(renderToString(<IphonePriceList lang="en" prices={{ ...PRICES, rows: [] }} cite="here" />)).toBe('')
  })
})
