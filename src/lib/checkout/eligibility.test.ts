import { describe, expect, it } from 'vitest'
import { BUY_NOW_SHOPS, buyNowEligible, buyNowPath, orderPagePath } from './eligibility'
import { PARTNER_RETURN_POLICIES } from '@/lib/partner-return-policies'

// "Buy now" (owner 2026-12-01): an explicit list of shops' physical goods, never `officialPartner` as such (plan review).
const ok = { sellerId: 'cmwgyb5m10000rjq4xxjkwwaz', listingType: 'sell', verified: true, status: 'active', price: 9_990_000, currency: '₫', categorySlug: 'electronics', affiliateUrl: null as string | null }

describe('buyNowEligible', () => {
  it('a listed shop\'s live physical goods priced in đồng, from 500,000 đ', () => {
    expect(buyNowEligible(ok)).toBe(true)
    expect(buyNowEligible({ ...ok, price: 500_000 })).toBe(true)
    expect(buyNowEligible({ ...ok, currency: 'VND' })).toBe(true)
    expect(buyNowEligible({ ...ok, categorySlug: 'furniture-appliances' })).toBe(true)
  })

  it('never rentals, services, jobs, another shop, another category, a hidden or unverified row, cheap items or another currency', () => {
    for (const bad of [
      { listingType: 'rent' }, { listingType: 'service' }, { listingType: 'job' }, { sellerId: 'cmt6v9x4o00004fq4v6qokman' /* VinWonders */ },
      { sellerId: null }, { categorySlug: 'services' }, { categorySlug: 'rentals' }, { status: 'sold' }, { verified: false },
      { price: 499_999 }, { price: 600_000_000 }, { price: Number.NaN }, { currency: '$' },
      // A linked listing is bought on its source site (Terms `linked`, Quy chế Art. 3: eno takes no payment for it).
      { affiliateUrl: 'https://hoanghamobile.com/x' },
    ]) expect(buyNowEligible({ ...ok, ...bad }), JSON.stringify(bad)).toBe(false)
    expect(buyNowEligible(null)).toBe(false)
  })

  it('every Buy now shop has a return policy to link (the checkout and order pages show it)', () => {
    for (const id of Object.keys(BUY_NOW_SHOPS)) expect(PARTNER_RETURN_POLICIES[id]?.url, id).toMatch(/^https:\/\//)
  })

  it('paths', () => {
    expect(buyNowPath('a b')).toBe('/buy/a%20b')
    expect(orderPagePath('o1')).toBe('/orders/o1')
  })
})
