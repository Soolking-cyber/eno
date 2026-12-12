import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { LanguageProvider } from '@/context/language-context'
import { SELLER_JOURNEY_GUIDES, SellerJourneyLinks } from './seller-journey-links'
import { GUIDES } from '@/lib/guides/registry'

/** The seller journey's doors under the two "where to sell used items" guides (task 17): calculator and direct posting, in each language. */
const html = (lang: 'en' | 'vi') => renderToStaticMarkup(<LanguageProvider initialLang={lang} initialViDict={{}}><SellerJourneyLinks lang={lang} /></LanguageProvider>)

describe('seller journey links', () => {
  it('names the two guides, both of which exist and are a pair in two languages', () => {
    expect(SELLER_JOURNEY_GUIDES).toEqual(['where-to-sell-used-items-vietnam', 'ban-do-cu-o-dau-web-app-thanh-ly'])
    const [en, vi] = SELLER_JOURNEY_GUIDES.map((s) => GUIDES.find((g) => g.slug === s))
    expect(en?.lang).toBe('en')
    expect(vi?.lang).toBe('vi')
    expect(en?.pair).toBe(vi?.slug)
  })
  it('English: the calculator and the direct path, both plain links', () => {
    const out = html('en')
    expect(out).toContain('href="/tools/used-item-asking-price-calculator"')
    expect(out).toContain('href="/post"')
    expect(out).toContain('Post an item without the price helper')
    expect([...out.matchAll(/href="([^"]+)"/g)].every((m) => !/[?&#]/.test(m[1]))).toBe(true) // nothing is carried by a link
  })
  it('Vietnamese: its own words, its own links', () => {
    const out = html('vi')
    expect(out).toContain('Tính giá rao bán')
    expect(out).toContain('Đăng tin ngay, không cần tính giá')
    expect(out).toMatch(/href="\/(vi\/)?post"/)
    expect([...out.matchAll(/href="([^"]+)"/g)].every((m) => !/[?&#]/.test(m[1]))).toBe(true)
  })
  it('is wired into the guide page without touching the approved guide text', () => {
    const g = readFileSync(join(__dirname, 'library-guide.tsx'), 'utf8')
    expect(g).toContain('SellerJourneyLinks lang={shown}')
    expect(g).toContain('SELLER_JOURNEY_GUIDES.includes(slug)')
    expect(g).toContain('!IS_SERVICES && SELLER_JOURNEY_GUIDES')
  })
})
