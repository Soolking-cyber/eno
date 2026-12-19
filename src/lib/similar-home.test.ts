import { describe, expect, it } from 'vitest'
import { similarHome } from './similar-home'

const flat = { categorySlug: 'rentals', subcategorySlug: 'apartment-rental', listingType: 'rent', currency: '₫', price: 25_000_000, priceUnit: 'VND/month', district: 'Quận 2' }
describe('similarHome', () => {
  it('a flat: its district as the feed takes it, and its monthly rent', () => {
    expect(similarHome(flat)).toEqual({ district: 'd2', monthlyRent: 25_000_000 })
    expect(similarHome({ ...flat, district: 'Quận 12' }).district).toBe('d12')
    expect(similarHome({ ...flat, district: 'TP. Thủ Đức' }).district).toBe('thu-duc')
    expect(similarHome({ ...flat, district: 'Ngũ Hành Sơn' }).district).toBe('ngu-hanh-son')
  })
  it('no rent when it is not a monthly price, no district when there is none', () => {
    expect(similarHome({ ...flat, priceUnit: 'VND/night', district: null })).toEqual({})
    expect(similarHome({ ...flat, price: 0 })).toEqual({ district: 'd2' })
  })
  it('nothing for a phone or a hire bike', () => {
    expect(similarHome({ ...flat, categorySlug: 'electronics', subcategorySlug: 'phones-tablets', listingType: 'sell' })).toEqual({})
    expect(similarHome({ ...flat, subcategorySlug: 'motorbike-rental' })).toEqual({})
  })
})
