import { describe, expect, it } from 'vitest'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { REVER_BUILDINGS } from '@/generated/rever-buildings'
import { canonicalDistrictSlug } from './district-canonical'
import { RENTAL_BUILDINGS, buildingRentCells, rentalBuildingForKey, rentalBuildingForSlug } from './rental-buildings'
import { isRentalCitySlug } from './rental-cities'

describe('the rentals building pages', () => {
  it('each is a building the map knows, in a curated district, at an address no district or city has', () => {
    for (const b of RENTAL_BUILDINGS) {
      expect(REVER_BUILDINGS[b.key], b.slug).toBeDefined()
      expect(DISTRICTS.some((d) => d.slug === b.district), b.slug).toBe(true)
      expect(DISTRICTS.some((d) => d.slug === b.slug), b.slug).toBe(false)
      expect(canonicalDistrictSlug(b.slug), b.slug).toBe(b.slug)
      expect(isRentalCitySlug(b.slug), b.slug).toBe(false)
      expect(rentalBuildingForSlug(b.slug)).toBe(b)
    }
    expect(rentalBuildingForSlug('d2')).toBeNull()
    expect(rentalBuildingForKey('dao-kim-cuong-diamond-island')?.slug).toBe('diamond-island')
    for (const k of [null, undefined, '', 'no-such-building']) expect(rentalBuildingForKey(k)).toBeNull()
    for (const f of ['slug', 'key'] as const) expect(new Set(RENTAL_BUILDINGS.map((b) => b[f])).size).toBe(RENTAL_BUILDINGS.length)
  })
  it('prints a median only from ten homes of a size', () => {
    const home = (price: number | null, bedrooms: string) => ({ price, attributes: JSON.stringify({ bedrooms }) })
    const twos = Array.from({ length: 11 }, (_, i) => home(20_000_000 + i * 1_000_000, '2'))
    expect(buildingRentCells([...twos, home(null, '2'), ...Array.from({ length: 9 }, () => home(15_000_000, '1')), { price: 1, attributes: null }]))
      .toEqual([{ kind: 'br2', median: 25_000_000, n: 11 }])
  })
})
