import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'

/**
 * SEO wave B, D1: rentals district pages count HOMES in their title and description and use D-f's neutral sentence (CS-2,
 * approved 2026-09-30). (They also named the free availability check until the feature was removed on 2026-11-25: never again.)
 */

import {
  RENTAL_KINDS, RENTALS_LINKED_SENTENCE, RENTALS_PLACE_LABEL, districtMetadata, districtRentSentence, homeFacts, listsHomesOnly, rentalsPlaceLabel, type DistrictFacts,
} from './category-copy'
import type { RentCell } from '@/lib/district-rent-cells'
import { HOME_RENTAL_SUBCATS } from '@/lib/rental-homes'

const D7 = { en: 'District 7 (Phu My Hung)', vi: 'Quận 7 (Phú Mỹ Hưng)' }
const facts = (bySub: Record<string, number>, over: Partial<DistrictFacts> = {}): DistrictFacts => {
  const homes = homeFacts(bySub)
  return {
    category: { slug: 'rentals', name: 'Rentals', nameVi: 'Cho thuê' },
    place: D7, inHcmc: true,
    total: Object.values(bySub).reduce((a, b) => a + b, 0),
    linked: 'all', homes, homesLinked: 'all',
    ...over,
  }
}
const D7_STOCK = { 'apartment-rental': 1877, 'house-rental': 277, 'room-rental': 196, 'office-rental': 212, 'homestay-serviced': 9 }
const OFFICE_WORD = /office|văn phòng|mặt bằng/i

describe('homeFacts', () => {
  it('sums the four home kinds (serviced apartments since O-45), and counts offices as office-rental alone', () => {
    const h = homeFacts({ ...D7_STOCK, '': 40 })
    expect(h.total).toBe(1877 + 277 + 196 + 9)
    expect(h.kinds.map((k) => k.slug)).toEqual(['apartment-rental', 'house-rental', 'room-rental', 'homestay-serviced'])
    expect(h.offices).toBe(212)
  })
})

describe('the named home kinds are the one home list', () => {
  it('RENTAL_KINDS names exactly HOME_RENTAL_SUBCATS plus office-rental, so the parts always add up to the homes total', () => {
    expect(RENTAL_KINDS.map((k) => k.slug).filter((s) => s !== 'office-rental').sort()).toEqual([...HOME_RENTAL_SUBCATS].sort())
  })
  it('names a lone homestay in the singular, and the Vietnamese in the category\'s own word', () => {
    expect(homeFacts({ 'homestay-serviced': 1 }).total).toBe(1)
    expect(districtMetadata(facts({ 'homestay-serviced': 1 }), 'en', 'eno.vn').description).toMatch(/\b1 homestay\b(?!s)/)
    expect(districtMetadata(facts({ 'homestay-serviced': 3 }), 'vi', 'eno.vn').description).toContain('3 homestay')
  })
})

describe('listsHomesOnly — an indexable page always lists at least the floor', () => {
  const FLOOR = 10
  it('lists homes only while it has homes, unless they alone are under the floor on an indexable page', () => {
    expect(listsHomesOnly(homeFacts(D7_STOCK), 2562, FLOOR)).toBe(true)
    expect(listsHomesOnly(homeFacts({ 'house-rental': 2, 'office-rental': 9 }), 90, FLOOR)).toBe(false) // cu-chi, 2026-09-30
    expect(listsHomesOnly(homeFacts({ 'house-rental': 1 }), 1, FLOOR)).toBe(true) // can-gio: noindex either way
    expect(listsHomesOnly(homeFacts({ 'apartment-rental': 10 }), 400, FLOOR)).toBe(true)
    expect(listsHomesOnly(homeFacts({ 'office-rental': 40 }), 40, FLOOR)).toBe(false)
    expect(listsHomesOnly(null, 40, FLOOR)).toBe(false)
  })
})

describe('rentals district titles (D-a)', () => {
  it('"Apartments & Houses for Rent in District 7 (Phu My Hung), HCMC" while both are listed', () => {
    expect(districtMetadata(facts(D7_STOCK), 'en', 'eno.vn').title).toBe('Apartments & Houses for Rent in District 7 (Phu My Hung)') // over 60 with the site or the city: both go (Seobility 2026-11-23)
    expect(districtMetadata(facts(D7_STOCK), 'vi', 'eno.vn').title).toBe('Cho thuê căn hộ, chung cư và nhà tại Quận 7 (Phú Mỹ Hưng)') // over 60 with the city: it goes
  })
  it('"Apartments for Rent in …" with no house; today\'s title with no apartment', () => {
    expect(districtMetadata(facts({ 'apartment-rental': 20 }), 'en', 'eno.vn').title).toBe('Apartments for Rent in District 7 (Phu My Hung), HCMC')
    expect(districtMetadata(facts({ 'apartment-rental': 20 }), 'vi', 'eno.vn').title).toBe('Cho thuê căn hộ, chung cư tại Quận 7 (Phú Mỹ Hưng), TP.HCM')
    expect(districtMetadata(facts({ 'room-rental': 20 }), 'en', 'eno.vn').title).toBe('Rentals in District 7 (Phu My Hung), Ho Chi Minh City')
  })
  it('names a non-curated place’s city after it, from the page’s `city` (owner 2026-11-30: "Tay Ho" never said Hanoi)', () => {
    const hanoi = { en: 'Hanoi', vi: 'Hà Nội' }
    expect(districtMetadata(facts(D7_STOCK, { inHcmc: false, city: hanoi, place: { en: 'Tay Ho', vi: 'Tây Hồ' } }), 'en', 'eno.vn').title).toBe('Apartments & Houses for Rent in Tay Ho, Hanoi | eno.vn')
    expect(districtMetadata(facts(D7_STOCK, { inHcmc: false, city: hanoi, place: { en: 'Tay Ho', vi: 'Tây Hồ' } }), 'vi', 'eno.vn').title).toBe('Cho thuê căn hộ, chung cư và nhà tại Tây Hồ, Hà Nội | eno.vn')
    // A curated HCMC district keeps its ", HCMC" whatever `city` says.
    expect(districtMetadata(facts(D7_STOCK, { inHcmc: true, city: hanoi, place: { en: 'District 1', vi: 'Quận 1' } }), 'en', 'eno.vn').title).toBe('Apartments & Houses for Rent in District 1, HCMC | eno.vn')
  })

  it('the HCMC page keeps all three names in its title and the median rents in its description (owner, 2026-12-25)', () => {
    const rent = [{ kind: 'studio', median: 4_500_000, n: 900 }, { kind: 'br1', median: 9_500_000, n: 400 }, { kind: 'br2', median: 22_000_000, n: 300 }, { kind: 'br3plus', median: 35_000_000, n: 90 }] as const
    const hcmc = { ...facts({ 'apartment-rental': 5105, 'house-rental': 69, 'room-rental': 3 }, { inHcmc: false, place: { en: 'Ho Chi Minh City (HCMC, Saigon)', vi: 'TP. Hồ Chí Minh (Sài Gòn)' } }), homesLinked: 'none' as const, longPlace: true, rent }
    const en = districtMetadata(hcmc, 'en', 'eno.vn'), vi = districtMetadata(hcmc, 'vi', 'eno.vn')
    expect(en.title).toBe('Apartments for Rent in Ho Chi Minh City (HCMC, Saigon)')
    expect(en.description).toMatch(/^5,177 homes for rent in Ho Chi Minh City \(HCMC, Saigon\)\. Median asking rent a month: studio .+, 1 bedroom 9\.5 million đ\.$/)
    expect(vi.title).toBe(districtMetadata({ ...hcmc, longPlace: false }, 'vi', 'eno.vn').title)
    expect(vi.description).toMatch(/Giá thuê chào trung vị mỗi tháng: studio .+, 1 phòng ngủ .+\.$/)
    // No snapshot: the kinds, as before.
    expect(districtMetadata({ ...hcmc, rent: [] }, 'en', 'eno.vn').description).toContain('5,105 apartments, 69 houses and 3 rooms')
    for (const m of [en, vi]) expect(m.description.length).toBeLessThanOrEqual(160)
  })
  it('names the city only for an HCMC district', () => {
    expect(districtMetadata(facts(D7_STOCK, { inHcmc: false, place: { en: 'Binh Trung', vi: 'Bình Trưng' } }), 'en', 'eno.vn').title).toBe('Apartments & Houses for Rent in Binh Trung | eno.vn')
  })
  it('leaves other categories untouched', () => {
    const f = { ...facts(D7_STOCK), category: { slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử' } }
    expect(districtMetadata(f, 'en', 'eno.vn').title).toBe('Electronics in District 7 (Phu My Hung), Ho Chi Minh City')
  })
})

describe('the search labels (D-d)', () => {
  it('d2, d9 and thu-duc read as searchers write them; everything else keeps its DISTRICTS label', () => {
    expect(rentalsPlaceLabel('d2', { en: 'x', vi: 'x' })).toEqual({ en: 'District 2 (Thao Dien)', vi: 'Quận 2 (Thảo Điền)' })
    expect(rentalsPlaceLabel('d9', { en: 'x', vi: 'x' })).toEqual({ en: 'District 9', vi: 'Quận 9' })
    expect(rentalsPlaceLabel('thu-duc', { en: 'x', vi: 'x' })).toEqual({ en: 'Thu Duc City', vi: 'TP Thủ Đức' })
    expect(rentalsPlaceLabel('d7', D7)).toBe(D7)
    expect(rentalsPlaceLabel('constructor', D7)).toBe(D7)
    const t = (slug: string) => districtMetadata(facts(D7_STOCK, { place: RENTALS_PLACE_LABEL[slug] }), 'en', 'eno.vn').title
    expect(t('d2')).toBe('Apartments & Houses for Rent in District 2 (Thao Dien), HCMC')
    expect(t('d9')).toBe('Apartments & Houses for Rent in District 9, HCMC | eno.vn')
    expect(t('thu-duc')).toBe('Apartments & Houses for Rent in Thu Duc City, HCMC | eno.vn')
  })
})

describe('the homes description (CS-2 D1-7)', () => {
  it.each(['en', 'vi'] as const)('%s: opens with the homes count, names no office, and no longer promises a check', (lang) => {
    const d = districtMetadata(facts(D7_STOCK), lang, 'eno.vn').description
    expect(d).not.toMatch(OFFICE_WORD)
    expect(d).not.toMatch(/availability|phòng trống|tối đa|up to/i)
    expect(d).toMatch(lang === 'vi' ? /^2\.359 chỗ ở cho thuê tại Quận 7 \(Phú Mỹ Hưng\), TP\.HCM — / : /^2,359 homes for rent in District 7 \(Phu My Hung\), HCMC — /)
    expect(d.endsWith(RENTALS_LINKED_SENTENCE.all[lang])).toBe(true)
  })
  it('English, whole', () => {
    expect(districtMetadata(facts(D7_STOCK), 'en', 'eno.vn').description).toBe(
      '2,359 homes for rent in District 7 (Phu My Hung), HCMC — 1,877 apartments, 277 houses, 196 rooms and 9 homestays. Every listing links to its original ad on another listing site.',
    )
    expect(districtMetadata(facts(D7_STOCK), 'vi', 'eno.vn').description).toBe(
      '2.359 chỗ ở cho thuê tại Quận 7 (Phú Mỹ Hưng), TP.HCM — 1.877 căn hộ, 277 nhà, 196 phòng trọ và 9 homestay. Mỗi tin đều dẫn tới tin gốc trên một trang đăng tin khác.',
    )
  })
  it('lists only kinds with stock, singular at one, and no linked sentence when nothing is linked', () => {
    const d = districtMetadata(facts({ 'apartment-rental': 1 }, { homesLinked: 'none' }), 'en', 'eno.vn').description
    expect(d).toBe('1 apartment for rent in District 7 (Phu My Hung), HCMC.')
  })
  // OpenSEO audit 2026-12-07: "230 homes for rent in District 1, HCMC — 230 apartments." said the count twice.
  it('one kind is counted once, by its own noun', () => {
    const one = facts({ 'apartment-rental': 230 }, { homesLinked: 'none' })
    expect(districtMetadata(one, 'en', 'eno.vn').description).toBe('230 apartments for rent in District 7 (Phu My Hung), HCMC.')
    expect(districtMetadata(one, 'vi', 'eno.vn').description).toBe('230 căn hộ cho thuê tại Quận 7 (Phú Mỹ Hưng), TP.HCM.')
  })
})

describe('the district rent figures in the description (OpenSEO audit 2026-12-07)', () => {
  // District 1's block on 2026-12-07: studio 5.8, 1 bedroom 23, 2 bedrooms 36.1 million đ.
  // Rounded, as the page hands them over (rent-index.ts roundForDisplay).
  const D1_RENT: RentCell[] = [{ kind: 'studio', median: 5_800_000, n: 44 }, { kind: 'br1', median: 23_000_000, n: 77 }, { kind: 'br2', median: 36_100_000, n: 53 }]
  const D1 = { en: 'District 1', vi: 'Quận 1' }

  it('names each figure in millions, in both languages', () => {
    expect(districtRentSentence(D1_RENT, 'en')).toBe('Median asking rent a month: studio 5.8 million đ, 1 bedroom 23 million đ, 2 bedrooms 36.1 million đ.')
    expect(districtRentSentence(D1_RENT, 'vi')).toBe('Giá thuê chào trung vị mỗi tháng: studio 5,8 triệu đ, 1 phòng ngủ 23 triệu đ, 2 phòng ngủ 36,1 triệu đ.')
    expect(districtRentSentence(D1_RENT, 'en', 1)).toBe('Median asking rent a month: studio 5.8 million đ.')
    expect(districtRentSentence([], 'en')).toBe('')
  })

  it('goes between the count and the linked sentence, as many figures as fit 155 characters', () => {
    const d1 = facts({ 'apartment-rental': 230 }, { place: D1, homesLinked: 'none', rent: D1_RENT })
    expect(districtMetadata(d1, 'en', 'eno.vn').description).toBe(
      '230 apartments for rent in District 1, HCMC. Median asking rent a month: studio 5.8 million đ, 1 bedroom 23 million đ, 2 bedrooms 36.1 million đ.',
    )
    // D7's four kinds and D-f's sentence leave no room for a figure: the description is as it was.
    const d7 = facts(D7_STOCK, { rent: D1_RENT })
    expect(districtMetadata(d7, 'en', 'eno.vn').description).toBe(districtMetadata(facts(D7_STOCK), 'en', 'eno.vn').description)
    for (const lang of ['en', 'vi'] as const) {
      for (const f of [d1, facts({ 'apartment-rental': 501, 'house-rental': 53 }, { place: RENTALS_PLACE_LABEL.d2, homesLinked: 'none', rent: D1_RENT })]) {
        const d = districtMetadata(f, lang, 'eno.vn').description
        expect(d.length, d).toBeLessThanOrEqual(155)
        expect(d, d).toMatch(lang === 'vi' ? /Giá thuê chào trung vị mỗi tháng: studio 5,8 triệu đ/ : /Median asking rent a month: studio 5\.8 million đ/)
      }
    }
  })
  it('fits 160 characters before the linked sentence in the longest case (District 7, five-digit counts)', () => {
    const big = facts({ 'apartment-rental': 33333, 'house-rental': 33333, 'room-rental': 33333 }, { homesLinked: 'none' })
    for (const lang of ['en', 'vi'] as const) expect(districtMetadata(big, lang, 'eno.vn').description.length).toBeLessThanOrEqual(160)
  })
  it('keeps today\'s all-rentals wording, with D-f\'s sentence, when there is no home', () => {
    const d = districtMetadata(facts({ 'office-rental': 12 }), 'en', 'eno.vn').description
    expect(d).toBe('12 places for rent in District 7 (Phu My Hung), Ho Chi Minh City. Every listing links to its original ad on another listing site.')
  })
  it('never says "partner property portal" in either language', () => {
    for (const lang of ['en', 'vi'] as const) {
      for (const stock of [D7_STOCK, { 'office-rental': 3 }]) {
        expect(districtMetadata(facts(stock), lang, 'eno.vn').description).not.toMatch(/partner|đối tác/i)
      }
    }
  })
})

describe('no check sentence', () => {
  it('category-copy.ts no longer writes the removed availability check', () => {
    const src = readFileSync('src/app/[lang]/c/[category]/category-copy.ts', 'utf8')
    expect(src).not.toMatch(/checks availability|kiểm tra phòng trống|RENTAL_CHECK_MAX_ITEMS/)
  })
})
