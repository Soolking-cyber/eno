import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { phoneGuideRail } from './phone-guides-rail'
import { conditionWhere } from '@/lib/listing-condition'
import { seoBrowseHref } from '@/components/marketplace/seo-landing-href'
import { seoLandingWhere } from '@/components/marketplace/seo-landing-where'
import { PHONE_GUIDES, phoneGuideCategories } from './phone-guides'
import { phoneGuideContent } from './phone-guides/content'

describe('phoneGuideRail — the second-hand rail under the phone guides', () => {
  it('every guide whose primary shelf is electronics gets a used phones rail, newest first', () => {
    for (const g of PHONE_GUIDES.filter((x) => phoneGuideCategories(x)[0] === 'electronics')) {
      const rail = phoneGuideRail(`/${g.slug}`)
      expect(rail, g.slug).toBeDefined()
      expect(rail!.target).toMatchObject({ categorySlug: 'electronics', subcategorySlug: 'phones-tablets', condition: 'used', order: 'recent' })
    }
  })

  it.each(['/phones-under-10-million-vietnam', '/dien-thoai-duoi-10-trieu'])('limits the shelf on %s to priced second-hand goods below the budget', (path) => {
    const { target } = phoneGuideRail(path)!
    expect(seoLandingWhere(target)).toMatchObject({
      AND: expect.arrayContaining([conditionWhere('used')]), price: { gt: 0, lt: 10_000_000 }, currency: '₫', listingType: 'sell',
      subcategorySlug: 'phones-tablets', status: 'active', verified: true,
    })
    const browse = new URL(seoBrowseHref(target), 'https://eno.vn')
    expect(browse.searchParams.get('condition')).toBe('used')
    expect(browse.searchParams.get('type')).toBe('sell')
    // The page names the section the rail follows (`railAfter`); the section is in the guide's words, its JSON since 2026-12-15.
    const article = readFileSync(`src/app/[lang]${path}/page.tsx`, 'utf8')
    const insertAfter = article.match(/railAfter(?:: |=)["']([^"']+)["']/)?.[1]
    expect(insertAfter).toBeTruthy()
    expect(phoneGuideContent(path.slice(1))?.sections.map((s) => s.id)).toContain(insertAfter)
    expect(seoLandingWhere(phoneGuideRail('/buying-a-used-iphone-vietnam')!.target)).not.toHaveProperty('price')
  })

  it.each(['best-place-to-buy-iphone-vietnam', 'mua-iphone-o-dau-uy-tin', 'phones-under-10-million-vietnam', 'dien-thoai-duoi-10-trieu'])('selects only products with an AccessTrade checkout on %s', (slug) => {
    const target = phoneGuideRail(slug)!.target
    const filters = seoLandingWhere(target).AND
    expect(filters).toContainEqual(expect.objectContaining({
      seller: { OR: expect.arrayContaining([expect.objectContaining({ officialPartner: true })]) },
      purchaseLink: { is: { OR: expect.arrayContaining([{ url: { startsWith: 'https://go.isclix.com/' } }]) } },
    }))
    if (target.brandSlug === 'apple') expect(filters).toContainEqual({ model: { startsWith: 'iPhone', mode: 'insensitive' } })
  })

  it('the eSIM pair (primary shelf: services) gets none, nor does a page that is not a phone guide', () => {
    expect(phoneGuideRail('/esim-vietnam-guide')).toBeUndefined()
    expect(phoneGuideRail('/esim-viettel-vinaphone-mobifone')).toBeUndefined()
    expect(phoneGuideRail('/moving-to-vietnam')).toBeUndefined()
  })

  it('an iPhone guide rails Apple only, a Galaxy guide Samsung only — never a ₫300k feature phone', () => {
    expect(phoneGuideRail('/buying-a-used-iphone-vietnam')!.target.brandSlug).toBe('apple')
    expect(phoneGuideRail('/kinh-nghiem-mua-iphone-cu')!.target.brandSlug).toBe('apple')
    expect(phoneGuideRail('/ipad-buying-guide-vietnam')!.target.brandSlug).toBe('apple')
    expect(phoneGuideRail('/samsung-galaxy-buying-guide-vietnam')!.target.brandSlug).toBe('samsung')
    expect(phoneGuideRail('/budget-5g-phones-vietnam')!.target.brandSlug).toBeUndefined()
  })

  it('a budget 5G guide shows 5G phones inside a budget, and a Galaxy guide phones, not tablets (2026-12-14)', () => {
    for (const slug of ['/budget-5g-phones-vietnam', '/dien-thoai-5g-gia-re']) {
      const where = seoLandingWhere(phoneGuideRail(slug)!.target)
      expect(where).toMatchObject({ price: { gt: 0, lt: 10_000_000 }, currency: '₫' })
      expect(where.AND).toContainEqual({ title: { contains: ' 5G', mode: 'insensitive' } })
    }
    const galaxy = seoLandingWhere(phoneGuideRail('/mua-samsung-galaxy-dong-nao')!.target).AND
    expect(galaxy).toContainEqual({ model: { startsWith: 'Galaxy' } })
    expect(galaxy).toContainEqual({ NOT: { model: { startsWith: 'Galaxy Tab' } } })
  })

  it('speaks the article\'s language', () => {
    expect(phoneGuideRail('/buying-a-used-iphone-vietnam')!.title).toBe('Second-hand iPhones and iPads for sale now')
    expect(phoneGuideRail('/kinh-nghiem-mua-iphone-cu')!.title).toBe('iPhone và iPad cũ đang được rao bán')
    expect(phoneGuideRail('/dien-thoai-5g-gia-re')!.cta).toBe('Xem điện thoại cũ')
  })

  it('SeoArticle applies it by default, and a page\'s own rail still wins — never by default on a machine translation (2026-12-15)', () => {
    const src = readFileSync('src/components/marketplace/seo-article.tsx', 'utf8')
    expect(src).toContain('const rail = content.rail ?? (content.translationOf ? undefined : phoneGuideRail(plainPath))')
    expect(src).toMatch(/\{rail && <SeoListingRail \{\.\.\.rail\}/)
  })
})
