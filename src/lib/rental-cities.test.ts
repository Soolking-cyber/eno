import { describe, expect, it, vi } from 'vitest'

vi.mock('server-only', () => ({}))

import { RENTAL_CITIES, isRentalCitySlug, rentalCityForSlug, rentalCityOfStored } from './rental-cities'
import { CITY_PROVINCES } from './site-facts'
import { canonicalDistrictSlug, isCuratedDistrict } from './district-canonical'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { matchesProvinceRow } from './province-match'
import vnUnits from '@/data/vn-units.json'

const units = vnUnits as { code: string; nameEn: string }[]

describe('RENTAL_CITIES — the rentals city pages (owner 2026-11-30)', () => {
  it('each city is the area filter’s province: the same name the hub counts and the same vn-units code the explorer reads', () => {
    expect(RENTAL_CITIES.map((c) => c.province)).toEqual([CITY_PROVINCES.hcmc, CITY_PROVINCES.hanoi, CITY_PROVINCES.daNang])
    for (const c of RENTAL_CITIES) expect(units.find((u) => u.code === c.code)?.nameEn).toBe(c.province)
  })

  it('names Saigon on the HCMC page, the other half of the search it exists for', () => {
    expect(RENTAL_CITIES[0].search).toEqual({ en: 'Ho Chi Minh City (Saigon)', vi: 'TP. Hồ Chí Minh (Sài Gòn)' })
  })

  it('no city slug or alias is a curated district, a curated alias, or rewritten by the district canonicaliser', () => {
    const aliases = ['saigon', 'sai-gon', 'ho-chi-minh', 'hcmc', 'tp-ho-chi-minh', 'thanh-pho-ho-chi-minh', 'tp-hcm', 'ha-noi', 'thanh-pho-ha-noi', 'tp-ha-noi', 'danang', 'thanh-pho-da-nang', 'tp-da-nang']
    for (const s of [...RENTAL_CITIES.map((c) => c.slug), ...aliases]) {
      expect(isRentalCitySlug(s)).toBe(true)
      expect(isCuratedDistrict(s)).toBe(false)
      expect(DISTRICTS.some((d) => d.slug === s)).toBe(false)
      // Not an alias of a curated HCMC place (that would 308 the city to a district on every other category).
      expect(isCuratedDistrict(canonicalDistrictSlug(s))).toBe(false)
    }
  })

  it('resolves its aliases to the one city URL, and nothing else', () => {
    expect(rentalCityForSlug('saigon')?.slug).toBe('ho-chi-minh-city')
    expect(rentalCityForSlug('Hà Nội')?.slug).toBe('hanoi')
    expect(rentalCityForSlug('thanh-pho-da-nang')?.slug).toBe('da-nang')
    expect(rentalCityForSlug('tay-ho')).toBeNull()
    expect(rentalCityForSlug('d1')).toBeNull()
  })

  it('reads a stored Listing.city by the area filter’s own aliases', () => {
    const m = (stored: string, province: string) => matchesProvinceRow({ city: stored }, province)
    expect(rentalCityOfStored('Hồ Chí Minh', m)?.slug).toBe('ho-chi-minh-city')
    expect(rentalCityOfStored('Ho Chi Minh City', m)?.slug).toBe('ho-chi-minh-city')
    expect(rentalCityOfStored('Hà Nội', m)?.slug).toBe('hanoi')
    expect(rentalCityOfStored('Đà Nẵng', m)?.slug).toBe('da-nang')
    expect(rentalCityOfStored('Đồng Nai', m)).toBeNull()
    expect(rentalCityOfStored(null, m)).toBeNull()
  })
})
