import { describe, expect, it } from 'vitest'
import { isPostableSubcategory } from './taxonomy'
import { cardListing, homeFeedParams, homeMdPage, homeViewUrl, HOME_MD_PAGE_MAX, isTeachersView, renderHomeListings, renderTeachersPointer, withheldCard } from './home-md-listings'

/**
 * The markdown view of a filtered home URL (Netlify AXIS, 2026-12-10: the agent got the site summary, the browser 18
 * listings). The feed request must be the one the explorer sends for the same URL (listings-explorer.tsx baseParamsString).
 */
const O = 'https://eno.vn'
const sp = (qs: string) => new URLSearchParams(qs)

describe('homeFeedParams — the explorer\'s own feed request', () => {
  it('the AXIS URL: the explorer\'s params exactly (homes=1 means nothing beside a chosen subcategory, which is narrower)', () => {
    const p = homeFeedParams(sp('category=rentals&district=d2&homes=1&attr_bedrooms=2&subcategory=apartment-rental'))!
    expect(Object.fromEntries(p)).toEqual({ subcategory: 'apartment-rental', category: 'rentals', district: 'd2', sort: 'newest', attr_bedrooms: '2' })
  })

  it('homes=1 on rentals with no kind picked is sent, as the explorer sends it', () => {
    expect(Object.fromEntries(homeFeedParams(sp('category=rentals&province=79&homes=1'))!)).toEqual({ category: 'rentals', province: 'Ho Chi Minh', homes: '1', sort: 'newest' })
    expect(homeFeedParams(sp('category=electronics&homes=1'))!.get('homes')).toBeNull()
  })

  it('the unfiltered home (and a view or paging alone, and the rewrite\'s lang) is null: it keeps the summary', () => {
    for (const qs of ['', 'lang=en', 'view=map', 'page=3', 'utm_source=x', 'category=all&district=all']) expect(homeFeedParams(sp(qs)), qs).toBeNull()
  })

  it('every other axis, as the explorer sends it', () => {
    // A brand without a model is soft on its category; with a subcategory the category filters.
    expect(Object.fromEntries(homeFeedParams(sp('category=electronics&brand=apple'))!)).toMatchObject({ brand: 'apple', priorityCategory: 'electronics' })
    expect(Object.fromEntries(homeFeedParams(sp('category=electronics&subcategory=phones&brand=apple&model=iPhone%2015'))!)).toMatchObject({ subcategory: 'phones', brand: 'apple', model: 'iPhone 15', category: 'electronics' })
    // The area's codes become the names the feed filters on; a ward only through the lookup.
    const area = homeFeedParams(sp('province=79&ward=26734'), (p, w) => (p === '79' && w === '26734' ? 'Ben Thanh' : null))!
    expect(area.get('province')).toBe('Ho Chi Minh')
    expect(area.get('ward')).toBe('Ben Thanh')
    expect(homeFeedParams(sp('province=79&ward=1'))!.get('ward')).toBeNull()
    const words = homeFeedParams(sp('q=sofa%20-leather&match=any&type=sell&condition=used&deal=good&priceMin=100&priceMax=900&sort=price-low'))!
    expect(Object.fromEntries(words)).toEqual({ q: 'sofa -leather', match: 'any', type: 'sell', condition: 'used', deal: 'good', priceMin: '100', priceMax: '900', sort: 'price-low' })
    // An HCMC district does not survive another province (useDropStaleDistrict); under HCMC it stays.
    expect(homeFeedParams(sp('province=01&district=d2'))!.get('district')).toBeNull()
    expect(homeFeedParams(sp('province=79&district=d2'))!.get('district')).toBe('d2')
        // A facet the view does not offer is dropped, as the explorer drops it.
    expect(homeFeedParams(sp('category=rentals&attr_bedrooms=2'))!.get('attr_bedrooms')).toBeNull()
  })
})

describe('teacher profiles are not listed to agents', () => {
  it('the teachers view answers a pointer, never its rows', () => {
    expect(isTeachersView(homeFeedParams(sp('category=teachers'))!)).toBe(true)
    expect(isTeachersView(homeFeedParams(sp('category=rentals'))!)).toBe(false)
    const md = renderTeachersPointer(O, sp('lang=en&category=teachers&district=d7'))
    expect(md).toContain('not listed here')
    expect(md).toContain('https://eno.vn/?category=teachers&district=d7')
  })
})

describe('the listings page', () => {
  const card = { id: 'cmx1', title: '2-bedroom apartment 70 m² · Masteri, District 2', titleVi: 'Căn hộ 2 phòng ngủ', price: 23000000, priceUnit: 'VND/month', location: 'Quận 2', district: 'Quận 2', city: 'Hồ Chí Minh', listingType: 'rent', subcategorySlug: 'apartment-rental', isSponsored: false, category: { slug: 'rentals' } }

  it('a card is a passage with its title, price, where and its eno.vn page; contact details never leave', () => {
    const l = cardListing({ ...card, title: 'Flat — call 0901234567' }, O, 'en')
    expect(l.url).toBe('https://eno.vn/listings/cmx1')
    expect(String(l.title)).not.toContain('0901234567')
    expect(cardListing(card, O, 'vi').title).toBe('Căn hộ 2 phòng ngủ')
  })

  it('renders the count, the passages, the Next page URL (the same view, page 2) and the browser URL', () => {
    const search = sp('lang=en&category=rentals&district=d2&attr_bedrooms=2&subcategory=apartment-rental')
    const md = renderHomeListings({ origin: O, search, page: 1, total: 279, listings: [cardListing(card, O, 'en')], more: true })
    expect(md).toContain('279 live listings match; the first 1:')
    expect(md).toContain('## 2-bedroom apartment 70 m² · Masteri, District 2')
    expect(md).toContain('- Price: 23,000,000 đ/month')
    expect(md).toContain('- Where: Quận 2, Hồ Chí Minh')
    expect(md).toContain('- Source: https://eno.vn/listings/cmx1')
    expect(md).toContain('Next page: https://eno.vn/?category=rentals&district=d2&attr_bedrooms=2&subcategory=apartment-rental&page=2')
    expect(md).toContain('The same view in a browser: https://eno.vn/?category=rentals&district=d2&attr_bedrooms=2&subcategory=apartment-rental\n')
    expect(md).not.toContain('lang=en')
    const last = renderHomeListings({ origin: O, search: sp('category=rentals&page=14'), page: 14, total: 279, listings: [cardListing(card, O, 'en')], more: false })
    expect(last).toContain('279 live listings match; 261–261:')
    expect(last).not.toContain('Next page:')
    expect(renderHomeListings({ origin: O, search: sp('q=zzz'), page: 1, total: 0, listings: [], more: false })).toContain('No live listings on eno.vn match these filters right now.')
  })

  it('paging stays in 1..max; a withheld aisle\'s card is left out; the view URL drops lang and page', () => {
    expect(homeMdPage(sp('page=0'))).toBe(1)
    expect(homeMdPage(sp('page=x'))).toBe(1)
    expect(homeMdPage(sp('page=9999'))).toBe(HOME_MD_PAGE_MAX)
    // The edition decides what is withheld (on eno.vn: the visa runs); the view follows isPostableSubcategory.
    expect(withheldCard({ category: { slug: 'tickets-travel' }, subcategorySlug: 'visa-runs' })).toBe(!isPostableSubcategory('tickets-travel', 'visa-runs'))
    expect(withheldCard(card)).toBe(false)
    expect(homeViewUrl(O, sp('lang=vi&page=3&q=sofa%20da'), 4)).toBe('https://eno.vn/?q=sofa%20da&page=4')
    expect(homeViewUrl(O, sp('lang=vi'))).toBe('https://eno.vn/')
  })
})
