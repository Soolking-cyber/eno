import { describe, expect, it } from 'vitest'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { canonicalDistrictSlug } from './district-canonical'
import { GOPLUS_SELLER_ID } from './goplus-seller'
import { rentalBuildingForSlug } from './rental-buildings'
import { isRentalCitySlug } from './rental-cities'
import { RENTAL_SIZE_PAGES, rentalSizePageForSlug, rentalSizeRents, rentalSizeWhere } from './rental-size-pages'
import { slugify } from './slug'

const rent = (price: number, over: object = {}) => ({ price, priceUnit: 'VND/month', currency: '₫', sellerId: 's', ...over })

describe('the rentals pages by district and bedrooms', () => {
  it('each is a curated district, at an address no district, city, building or alias of one has', () => {
    for (const p of RENTAL_SIZE_PAGES) {
      expect(slugify(p.slug)).toBe(p.slug)
      expect(DISTRICTS.some((d) => d.slug === p.district), p.slug).toBe(true)
      expect(DISTRICTS.some((d) => d.slug === p.slug), p.slug).toBe(false)
      expect(canonicalDistrictSlug(p.slug), p.slug).toBe(p.slug)
      expect(isRentalCitySlug(p.slug), p.slug).toBe(false)
      expect(rentalBuildingForSlug(p.slug), p.slug).toBeNull()
      // The prefixes [district]/page.tsx resolve() sends to another address.
      expect(p.slug).not.toMatch(/^(?:quan|huyen)-/)
      expect(p.slug.startsWith(`${p.bedrooms}-bedroom-`)).toBe(true)
      expect(rentalSizePageForSlug(p.slug)).toBe(p)
    }
    expect(new Set(RENTAL_SIZE_PAGES.map((p) => p.slug)).size).toBe(RENTAL_SIZE_PAGES.length)
    expect(new Set(RENTAL_SIZE_PAGES.map((p) => `${p.district} ${p.bedrooms}`)).size).toBe(RENTAL_SIZE_PAGES.length)
    expect(rentalSizePageForSlug('d2')).toBeNull()
  })

  it('⛔ leaves out the homes for Vietnamese tenants only, and with no district matches nothing', () => {
    const page = rentalSizePageForSlug('1-bedroom-district-1')!
    const where = rentalSizeWhere(page, { district: 'x' })
    expect(where.AND).toEqual([
      { district: 'x' },
      { subcategorySlug: 'apartment-rental' },
      { OR: [{ attributes: { contains: '"bedrooms":"1"' } }, { facetTokens: { contains: '|bedrooms:1|' } }] },
      { sellerId: { not: GOPLUS_SELLER_ID } },
    ])
    expect((rentalSizeWhere(page, null).AND as object[])[0]).toEqual({ id: { in: [] } })
  })

  it('counts each budget up to and at its amount, drops the empty ones, and has a median only from ten monthly rents', () => {
    const nine = [12, 15, 15.5, 20, 24, 26, 30, 31, 60].map((m) => rent(m * 1e6))
    const odd = [rent(12e6, { priceUnit: 'VND/day' }), rent(900, { currency: '$' }), rent(900_000), rent(900e6)]
    expect(rentalSizeRents([...nine, ...odd])).toEqual({
      lowest: 12e6, median: null,
      budgets: [{ max: 12e6, n: 1 }, { max: 15e6, n: 2 }, { max: 20e6, n: 4 }, { max: 25e6, n: 5 }, { max: 30e6, n: 7 }],
    })
    expect(rentalSizeRents([...nine, rent(70e6)]).median).toBe(25e6)
    expect(rentalSizeRents([rent(28e6), rent(40e6)]).budgets).toEqual([{ max: 30e6, n: 1 }])
    expect(rentalSizeRents(odd)).toEqual({ lowest: null, median: null, budgets: [] })
  })
})
