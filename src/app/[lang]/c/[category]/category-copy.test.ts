import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import {
  CATEGORY_LINKED_SENTENCE,
  TEACHERS_H1,
  TEACHERS_PROFILE_SENTENCE,
  categoryMetadata,
  categoryTitle,
  withBusiestDistricts,
  DISTRICT_TOOLS_SENTENCE,
  crumbNames,
  districtLinkedSentence,
  RENTALS_H1,
  byAreaChips,
  topSubcategories,
  districtMetadata,
  formatCountFull,
  joinList,
  linkedTier,
  pageLang,
  rentalKinds,
  rentalsHeadline,
  rentalsMetadata,
  type PageLang,
  type RentalsFacts,
  type RentalsHeadline,
  namedCitiesHold,
  NAMED_CITY_FLOOR,
  NAMED_CITIES_SHARE,
} from './category-copy'
import { SITE_NAME } from '@/lib/edition'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { TEACHERS_COUNSEL_WORDS } from '@/test/teachers-counsel-words'

/**
 * ⛔ EVERY CLAIM IS GATED ON A COUNT. These pin the gates rather than the prose: "Ho Chi Minh City"
 * only while every rental is there, "linked" in the tier the affiliate count supports, no "Trusted"
 * anywhere over linked stock, and the old generic wording when the stock stops supporting the new.
 *
 * The facts below are the shape measured on 2026-09-27 (25,502 rentals, all HCMC, 14,043 / 5,331 /
 * 3,289 / 2,270 by kind) — as inputs, never as copy: the page counts them at render.
 */
const top = [
  { slug: 'd2', label: { en: 'District 2 (Thu Duc)', vi: 'Quận 2 (Thủ Đức)' }, count: 3741 },
  { slug: 'd7', label: { en: 'District 7 (Phu My Hung)', vi: 'Quận 7 (Phú Mỹ Hưng)' }, count: 2655 },
  { slug: 'binh-thanh', label: { en: 'Binh Thanh District', vi: 'Bình Thạnh' }, count: 2476 },
  { slug: 'tan-binh', label: { en: 'Tan Binh District', vi: 'Tân Bình' }, count: 1893 },
]
const LIVE: RentalsFacts = {
  total: 25502,
  allHcmc: true,
  linked: 'all',
  kinds: rentalKinds({ 'apartment-rental': 14043, 'house-rental': 5331, 'room-rental': 3289, 'office-rental': 2270, 'hotel-short-stay': 0 }),
  top,
}
/** The page passes the cached variant; over one set of facts that is the variant those facts give. */
const meta = (f: RentalsFacts, lang: PageLang, site: string) => rentalsMetadata(f, lang, site, rentalsHeadline(f))

describe('linkedTier', () => {
  it('reads all / most / some / none off the two counts', () => {
    expect(linkedTier(25502, 25502)).toBe('all')
    expect(linkedTier(15000, 25502)).toBe('most')
    expect(linkedTier(12751, 25502)).toBe('some') // exactly half is not "most"
    expect(linkedTier(1, 25502)).toBe('some')
    expect(linkedTier(0, 25502)).toBe('none')
    expect(linkedTier(0, 0)).toBe('none')
  })

  /** Two queries, not one snapshot: an import between them must not demote "all" to "most". */
  it('treats a linked count above the total as all', () => {
    expect(linkedTier(25503, 25502)).toBe('all')
  })
})

describe('rentals headline — the HCMC wording only while the stock supports it', () => {
  it('targets "apartments & houses for rent in Ho Chi Minh City" when every rental is there', () => {
    expect(rentalsHeadline(LIVE)).toBe('apartments-houses-hcmc')
    expect(RENTALS_H1['apartments-houses-hcmc'].en).toBe('Apartments & houses for rent in Ho Chi Minh City')
  })

  it('drops the kinds it has no stock for', () => {
    expect(rentalsHeadline({ allHcmc: true, kinds: rentalKinds({ 'apartment-rental': 3 }) })).toBe('apartments-hcmc')
    expect(rentalsHeadline({ allHcmc: true, kinds: rentalKinds({ 'room-rental': 3 }) })).toBe('rentals-hcmc')
  })

  it('names HCMC, Hanoi and Da Nang only while the three hold the apartments (Rankspot 2026-11-24)', () => {
    expect(rentalsHeadline({ ...LIVE, allHcmc: false, namedCities: true })).toBe('apartments-cities')
    expect(rentalsHeadline({ allHcmc: false, namedCities: true, kinds: rentalKinds({ 'apartment-rental': 3 }) })).toBe('apartments-cities')
    // An apartments headline never names the cities over rooms or offices alone.
    expect(rentalsHeadline({ allHcmc: false, namedCities: true, kinds: rentalKinds({ 'office-rental': 3 }) })).toBe('rentals-vietnam')
    expect(rentalsHeadline({ ...LIVE, allHcmc: false, namedCities: false })).toBe('rentals-vietnam')
    // Since the city pages (owner 2026-11-30, rental-cities.ts) the hub says "Vietnam": each city's search has its own page.
    expect(RENTALS_H1['apartments-cities']).toEqual({ en: 'Apartments for rent in Vietnam', vi: 'Cho thuê căn hộ, chung cư tại Việt Nam' })
  })

  it('namedCitiesHold: every named city has real stock and the three hold nearly all of it', () => {
    // Live 2026-11-24: apartments per city against every place.
    const today = { total: 7536, hcmc: 6755, hanoi: 185, daNang: 137 }
    expect(namedCitiesHold(today)).toBe(true)
    expect(namedCitiesHold({ ...today, daNang: NAMED_CITY_FLOOR - 1 })).toBe(false)
    expect(namedCitiesHold({ ...today, hanoi: 0 })).toBe(false)
    expect(namedCitiesHold({ ...today, total: Math.ceil((6755 + 185 + 137) / NAMED_CITIES_SHARE) + 1 })).toBe(false)
    expect(namedCitiesHold({ total: 0, hcmc: 0, hanoi: 0, daNang: 0 })).toBe(false)
  })

  it('falls back to the old "Rentals in Vietnam" the moment one rental is elsewhere', () => {
    expect(rentalsHeadline({ ...LIVE, allHcmc: false })).toBe('rentals-vietnam')
    expect(RENTALS_H1['rentals-vietnam']).toEqual({ en: 'Rentals in Vietnam', vi: 'Cho thuê tại Việt Nam' })
  })
})

describe('rentalsMetadata', () => {
  it('English: keyword title, live counts by kind, and what linked means', () => {
    const m = meta(LIVE, 'en', 'eno.vn')
    expect(m.title).toBe('Apartments & Houses for Rent in Ho Chi Minh City | eno.vn')
    expect(m.description).toBe(
      '25,502 places for rent in Ho Chi Minh City, including 14,043 apartments, 5,331 houses, 3,289 rooms and 2,270 offices. ' +
        'Every listing links to its original ad on another listing site.',
    )
  })

  it('Vietnamese: its own sentence, dot-grouped numbers, Vietnamese place names', () => {
    const m = meta(LIVE, 'vi', 'eno.vn')
    // "căn hộ, nhà ở" parsed as "apartments, housing" (nhà ở = dwelling); "và nhà tại" cannot.
    // With "chung cư" (owner 2026-12-21) the site's name no longer fits the 60 characters, so it goes.
    expect(m.title).toBe('Cho thuê căn hộ, chung cư và nhà tại TP. Hồ Chí Minh')
    expect(m.description).toBe(
      '25.502 tin cho thuê tại TP. Hồ Chí Minh, gồm 14.043 căn hộ, 5.331 nhà, 3.289 phòng trọ và 2.270 mặt bằng. ' +
        'Mỗi tin đều dẫn tới tin gốc trên một trang đăng tin khác.',
    )
  })

  it('says "most" / "some" / nothing as the linked count falls', () => {
    expect(meta({ ...LIVE, linked: 'most' }, 'en', 'x').description).toMatch(/Most listings link to their original ads/)
    expect(meta({ ...LIVE, linked: 'some' }, 'en', 'x').description).toMatch(/Some listings link to their original/)
    expect(meta({ ...LIVE, linked: 'none' }, 'en', 'x').description).not.toMatch(/partner/)
  })

  it('never says Ho Chi Minh City, and never "Trusted", once the stock leaves HCMC', () => {
    const m = meta({ ...LIVE, allHcmc: false }, 'en', 'eno.vn')
    expect(m.title).toBe('Rentals in Vietnam | eno.vn')
    expect(m.description).toMatch(/^25,502 places for rent in Vietnam,/)
    expect(`${m.title} ${m.description}`).not.toMatch(/Ho Chi Minh|Trusted/)
  })

  it('never makes a trust claim over this stock, in either language', () => {
    for (const lang of ['en', 'vi'] as const) {
      const m = meta(LIVE, lang, 'eno.vn')
      expect(`${m.title} ${m.description}`).not.toMatch(/trust|uy tín/i)
    }
  })
})

describe('rentalsMetadata takes the headline variant the H1 prints', () => {
  const VARIANTS: RentalsHeadline[] = ['apartments-houses-hcmc', 'apartments-hcmc', 'rentals-hcmc', 'apartments-cities', 'rentals-vietnam']

  it.each(VARIANTS)('%s: the title fits 60 characters in both languages', (v) => {
    for (const lang of ['en', 'vi'] as const) expect(rentalsMetadata(LIVE, lang, 'eno.vn', v).title.length).toBeLessThanOrEqual(60)
  })

  /**
   * ⛔ THE H1 AND THE TITLE ARE BUILT FROM ONE CACHED VALUE (SEO wave B, H1b). The H1 renders in
   * `(index)/layout.tsx` from `loadRentalsHeadline`, above the loading boundary, where it may not wait on
   * the counts; the title takes the same value. Title Case in the title, sentence case in the H1 —
   * otherwise the same words, in both languages (the H1 side: category-text.test.tsx).
   */
  it.each(VARIANTS)('%s: the title names exactly what RENTALS_H1 says', (v) => {
    for (const lang of ['en', 'vi'] as const) {
      const { title } = rentalsMetadata(LIVE, lang, 'eno.vn', v)
      expect(title.replace(/ \| eno\.vn$/, '').toLowerCase()).toBe(RENTALS_H1[v][lang].toLowerCase())
    }
  })

  it('the title follows the parameter, not the facts; the description follows the facts', () => {
    const stale = rentalsMetadata({ ...LIVE, allHcmc: false }, 'en', 'eno.vn', 'apartments-houses-hcmc')
    expect(stale.title).toBe('Apartments & Houses for Rent in Ho Chi Minh City | eno.vn')
    expect(stale.description).toMatch(/^25,502 places for rent in Vietnam,/)
  })

  /**
   * ⚠️ A CACHED VARIANT CAN OUTLIVE THE STOCK (category-data.ts, `loadRentalsHeadline`). If /c/rentals
   * empties inside that window, generateMetadata still passes the variant, so the title keeps matching
   * the H1, and the description is built from the empty facts `loadRentalsFacts(id, 0)` returns: it
   * says 0 and claims nothing about links (`linkedTier(x, 0)` is 'none'). Noindexed once 14 days at 0.
   */
  it('an emptied category under a cached variant: the title matches the H1, the description says 0 and claims nothing', () => {
    const empty: RentalsFacts = { total: 0, allHcmc: false, linked: linkedTier(7, 0), kinds: rentalKinds({}), top: [] }
    for (const lang of ['en', 'vi'] as const) {
      const m = rentalsMetadata(empty, lang, 'eno.vn', 'apartments-houses-hcmc')
      expect(m.title.replace(/ \| eno\.vn$/, '').toLowerCase()).toBe(RENTALS_H1['apartments-houses-hcmc'][lang].toLowerCase())
      expect(m.description).toBe(lang === 'en' ? '0 places for rent in Vietnam.' : '0 tin cho thuê tại Việt Nam.')
    }
  })
})

describe('districtMetadata', () => {
  const base = {
    category: { slug: 'rentals', name: 'Rentals', nameVi: 'Cho thuê' },
    place: { en: 'District 2 (Thu Duc)', vi: 'Quận 2 (Thủ Đức)' },
    inHcmc: true,
    total: 3741,
  }

  /** "Rentals in Quận 2 — Trusted" was the live English title on 2026-09-27. */
  it('English name, the city, and no "Trusted" over linked stock', () => {
    const m = districtMetadata({ ...base, linked: 'all' }, 'en', 'eno.vn')
    expect(m.title).toBe('Rentals in District 2 (Thu Duc), Ho Chi Minh City | eno.vn')
    expect(m.description).toBe('3,741 places for rent in District 2 (Thu Duc), Ho Chi Minh City. Every listing links to its original ad on another listing site.')
  })

  // /c/rentals/can-gio held exactly one rental on 2026-09-27 and read "1 places for rent", then
  // "1 place for rent … Every one links …" (VI "Tất cả đều …") — the tail must be singular too.
  it('counts one as one — the count AND the linked sentence, in both languages', () => {
    const canGio = { ...base, place: { en: 'Can Gio District', vi: 'Huyện Cần Giờ' }, total: 1, linked: 'all' as const }
    expect(districtMetadata(canGio, 'en', 'eno.vn').description).toBe(
      '1 place for rent in Can Gio District, Ho Chi Minh City. It links to its original ad on another listing site.',
    )
    expect(districtMetadata(canGio, 'vi', 'eno.vn').description).toBe(
      '1 tin cho thuê tại Huyện Cần Giờ, TP. Hồ Chí Minh. Tin này dẫn tới tin gốc trên một trang đăng tin khác.',
    )
    const elecOne = { ...canGio, category: { slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử' } }
    expect(districtMetadata(elecOne, 'en', 'eno.vn').description).toMatch(/^1 electronics listing in [^.]+\. It links to its original listing on a source site\.$/)
    for (const lang of ['en', 'vi'] as const) {
      expect(districtMetadata(canGio, lang, 'eno.vn').description).not.toMatch(/Every (one|listing)|Mỗi tin đều/)
      // …and two is still plural.
      expect(districtMetadata({ ...canGio, total: 2 }, lang, 'eno.vn').description).toMatch(/Every listing links|Mỗi tin đều dẫn/)
    }
    const elec = { ...base, category: { slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử' }, total: 1, linked: 'none' as const }
    expect(districtMetadata(elec, 'en', 'eno.vn').description).toMatch(/^1 electronics listing in /)
    const one = meta({ ...LIVE, total: 1, kinds: rentalKinds({ 'office-rental': 1 }) }, 'en', 'eno.vn')
    expect(one.description).toMatch(/^1 place for rent in Ho Chi Minh City, including 1 office\./)
  })

  it('Vietnamese renders its own title and sentence', () => {
    const m = districtMetadata({ ...base, linked: 'all' }, 'vi', 'eno.vn')
    expect(m.title).toBe('Cho thuê tại Quận 2 (Thủ Đức), TP. Hồ Chí Minh | eno.vn')
    expect(m.description).toBe('3.741 tin cho thuê tại Quận 2 (Thủ Đức), TP. Hồ Chí Minh. Mỗi tin đều dẫn tới tin gốc trên một trang đăng tin khác.')
  })

  it('closes on the report sentence only where nothing in scope is linked', () => {
    const own = districtMetadata({ ...base, category: { slug: 'services', name: 'Services', nameVi: 'Dịch vụ' }, place: { en: 'Binh Trung', vi: 'Bình Trưng' }, inHcmc: false, total: 3, linked: 'none' }, 'en', 'eno.vn')
    expect(own.title).toBe('Services in Binh Trung | eno.vn')
    expect(own.description).toBe('3 services listings in Binh Trung. Sort them by newest and narrow them with filters. Members can report any listing that breaks the rules.')
    const linked = districtMetadata({ ...base, category: { slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử' }, linked: 'most' }, 'en', 'eno.vn')
    expect(linked.description).toMatch(/Most link to their original listing on a source site\.$/)
    expect(linked.description).not.toMatch(/trust/)
  })
})

/**
 * ⛔ NO "PARTNER" FOR A LINKED SOURCE (review P2, 2026-10-01). "Partner" now means a company with a signed
 * agreement (partner-badge.tsx's tooltip); the shops and portals this stock is linked from hold none.
 */
describe('linked sentences name the source, never a partner', () => {
  it('CATEGORY_LINKED_SENTENCE, every tier, both languages', () => {
    for (const tier of ['all', 'most', 'some'] as const) {
      for (const lang of ['en', 'vi'] as const) expect(CATEGORY_LINKED_SENTENCE[tier][lang]).not.toMatch(/partner|đối tác/i)
    }
  })
  it('the district sentence for a retail category, every tier and the singular, both languages', () => {
    const elec = { category: { slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử' }, place: { en: 'District 1', vi: 'Quận 1' }, inHcmc: true }
    for (const linked of ['all', 'most', 'some'] as const) {
      for (const total of [1, 40]) {
        if (total === 1 && linked !== 'all') continue
        for (const lang of ['en', 'vi'] as const) {
          const d = districtMetadata({ ...elec, total, linked }, lang, 'eno.vn').description
          expect(d).not.toMatch(/partner|đối tác/i)
          expect(d).toMatch(/source site|trang nguồn/)
        }
      }
    }
  })
})

describe('helpers', () => {
  it('formats full counts per language, never compacted', () => {
    expect(formatCountFull(25502, 'en')).toBe('25,502')
    expect(formatCountFull(25502, 'vi')).toBe('25.502')
    expect(formatCountFull(25502, 'zh-Hans')).toBe('25,502')
  })

  it('joins a list in each language', () => {
    expect(joinList(['a'], 'en')).toBe('a')
    expect(joinList(['a', 'b', 'c'], 'en')).toBe('a, b and c')
    expect(joinList(['a', 'b'], 'vi')).toBe('a và b')
    expect(joinList([], 'en')).toBe('')
  })

  it('drops zero kinds and keeps display order', () => {
    expect(rentalKinds({ 'office-rental': 2, 'apartment-rental': 5, 'house-rental': 0 })).toEqual([
      { slug: 'apartment-rental', count: 5 },
      { slug: 'office-rental', count: 2 },
    ])
  })

  it('reads the [lang] segment as en/vi only', () => {
    expect(pageLang('vi')).toBe('vi')
    expect(pageLang('en')).toBe('en')
    expect(pageLang(undefined)).toBe('en')
  })
})

describe('byAreaChips — "By area" only where there are areas to browse (C1-LEDE)', () => {
  const chip = (slug: string, count: number) => ({ slug, count })

  it('shows no row while fewer than three places hold five or more listings', () => {
    // /c/electronics on 2026-09-29: one own-stock listing in one ward printed "By area: Cau Giay".
    expect(byAreaChips([chip('cau-giay', 1)], 80)).toEqual([])
    expect(byAreaChips([chip('a', 50), chip('b', 9), chip('c', 4), chip('d', 4)], 80)).toEqual([])
  })

  it('shows every place, busiest first as given, once three clear the bar — small ones included', () => {
    const chips = [chip('d2', 3741), chip('d7', 2655), chip('binh-thanh', 2476), chip('can-gio', 1)]
    expect(byAreaChips(chips, 80)).toEqual(chips)
    expect(byAreaChips(chips, 2)).toEqual(chips.slice(0, 2))
  })
})

describe('topSubcategories — what the lede may name after "including" (C1-LEDE)', () => {
  const defs = [
    { slug: 'phones', name: 'Phones', nameVi: 'Điện thoại' },
    { slug: 'laptops', name: 'Laptops', nameVi: 'Laptop' },
    { slug: 'audio', name: 'Audio', nameVi: 'Âm thanh' },
    { slug: 'tvs', name: 'TVs', nameVi: 'Tivi' },
    { slug: 'accessories', name: 'Other accessories', nameVi: 'Phụ kiện khác' },
    { slug: 'misc', name: 'Other', nameVi: 'Khác' },
  ]

  it('names the three busiest, busiest first, skipping slugs the taxonomy no longer defines', () => {
    const groups = [
      { slug: 'audio', count: 3508 }, { slug: 'phones', count: 41002 }, { slug: 'gone-slug', count: 50000 },
      { slug: 'tvs', count: 120 }, { slug: 'laptops', count: 9114 }, { slug: null, count: 7 },
    ]
    expect(topSubcategories(groups, defs, 63730).map((t) => t.name)).toEqual(['Phones', 'Laptops', 'Audio'])
  })

  it('never names a catch-all — "including Other (412)" names no kind of thing', () => {
    const groups = [{ slug: 'misc', count: 900 }, { slug: 'accessories', count: 800 }, { slug: 'phones', count: 10 }]
    expect(topSubcategories(groups, defs, 2000)).toEqual([{ name: 'Phones', nameVi: 'Điện thoại', count: 10 }])
  })

  it('names nothing that holds the whole category', () => {
    expect(topSubcategories([{ slug: 'phones', count: 40 }], defs, 40)).toEqual([])
  })
})

/**
 * SEO wave B, V2 — the category metadata in the page's language, and the English claims CS-3 fixed
 * (copy sheet CS-3, approved by the owner 2026-10-01). Every Vietnamese string is the sheet's, verbatim.
 */
describe('categoryMetadata in both languages (V2, CS-3)', () => {
  const furniture = { slug: 'furniture-appliances', name: 'Home', nameVi: 'Nhà cửa' }

  it('the Vietnamese title opens with the page H1 — "{nameVi} ở Việt Nam" — then the first aisles (V2-3, V2-4; SEO Site Checkup 2026-11-29)', () => {
    for (const tier of ['none', 'all', 'most', 'some'] as const) {
      expect(categoryMetadata(furniture, tier, 'eno.vn', 'vi').title).toBe('Nhà cửa ở Việt Nam: Sofa, Bàn, Giường nệm | eno.vn')
      expect(categoryMetadata(furniture, tier, 'eno.vn', 'en').title).toBe('Home in Vietnam: Sofa, Tables, Beds | eno.vn')
    }
  })

  it('no "Trusted", no trust-score claim and no "fewer fakes" in any title or description, either language (claims 2, 3; owner 2026-10-04)', () => {
    for (const slug of ['furniture-appliances', 'jobs', 'teachers', 'rentals', 'electronics']) {
      for (const tier of ['none', 'all', 'most', 'some'] as const) {
        for (const lang of ['en', 'vi'] as const) {
          const m = categoryMetadata({ ...furniture, slug }, tier, 'eno.vn', lang)
          expect(`${m.title} ${m.description}`).not.toMatch(/trusted|trust score|uy tín|tin xấu|fewer fakes|bait|giá mồi|hàng giả|partner|đối tác/i)
        }
      }
    }
  })

  // Owner decision 2026-10-04 — the approved wording, verbatim in both languages.
  it('tier none: browse lead plus the report sentence (V2-5)', () => {
    expect(categoryMetadata(furniture, 'none', 'eno.vn', 'vi').description).toBe(
      'Xem tin nhà cửa tại Việt Nam. Thành viên có thể báo cáo bất kỳ tin vi phạm nào.',
    )
    expect(categoryMetadata(furniture, 'none', 'eno.vn', 'en').description).toBe(
      'Browse home for expats in Vietnam. Members can report any listing that breaks the rules.',
    )
  })

  it('linked retail: the existing CATEGORY_LINKED_SENTENCE pair (V2-6)', () => {
    for (const tier of ['all', 'most', 'some'] as const) {
      expect(categoryMetadata(furniture, tier, 'eno.vn', 'vi').description).toBe(`Xem tin nhà cửa tại Việt Nam. ${CATEGORY_LINKED_SENTENCE[tier].vi}`)
    }
  })

  it('jobs: "a job site" / "trang tuyển dụng" in every linked tier (V2-8a…c)', () => {
    const jobs = { slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm' }
    expect(categoryMetadata(jobs, 'all', 'eno.vn', 'en').description).toBe('Browse jobs for expats in Vietnam. Every listing here links to its original on a job site.')
    expect(categoryMetadata(jobs, 'all', 'eno.vn', 'vi').description).toBe('Xem tin việc làm tại Việt Nam. Mỗi tin ở đây đều dẫn tới tin gốc trên trang tuyển dụng.')
    expect(categoryMetadata(jobs, 'most', 'eno.vn', 'en').description).toBe('Browse jobs for expats in Vietnam. Most listings here link to their original on a job site.')
    expect(categoryMetadata(jobs, 'most', 'eno.vn', 'vi').description).toBe('Xem tin việc làm tại Việt Nam. Phần lớn tin ở đây dẫn tới tin gốc trên trang tuyển dụng.')
    expect(categoryMetadata(jobs, 'some', 'eno.vn', 'en').description).toBe('Browse jobs for expats in Vietnam. Some listings here link to their original on a job site.')
    expect(categoryMetadata(jobs, 'some', 'eno.vn', 'vi').description).toBe('Xem tin việc làm tại Việt Nam. Một số tin ở đây dẫn tới tin gốc trên trang tuyển dụng.')
  })

  /**
   * Plan B3 (teacher visibility plan, approved in the plan, 2026-10-18): /c/teachers is written for the people hiring.
   * The title is the H1 (Title Case in English), plus "Free to Message" in English while POSTING_IS_FREE holds and the
   * title still fits 60 characters; the description opens with the hiring side, says what the profiles show (over live
   * profiles — the next test has an empty page) and that the reader can message them. The Vietnamese is an interim,
   * literal translation until counsel's wording (plan C1). The claims, and how each was checked, are in category-copy.ts.
   */
  it('teachers: written for the people hiring, the same in every tier (plan B3)', () => {
    const t = { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }
    const description = {
      en: 'Find English, IELTS and subject teachers in Vietnam. Profiles show experience and qualifications; some have an intro video. Message them on eno.',
      vi: 'Tìm giáo viên dạy tiếng Anh, IELTS và các môn học tại Việt Nam. Hồ sơ nêu kinh nghiệm, bằng cấp và chứng chỉ; một số có video giới thiệu. Nhắn tin trên eno.',
    }
    for (const tier of ['none', 'all', 'most', 'some'] as const) {
      expect(categoryMetadata(t, tier, 'eno.vn', 'en', 93)).toEqual({ title: 'Find English Teachers in Vietnam — Free to Message | eno.vn', description: description.en })
      expect(categoryMetadata(t, tier, 'eno.vn', 'vi', 93)).toEqual({ title: 'Tìm giáo viên tiếng Anh tại Việt Nam | eno.vn', description: description.vi })
      // eno.forum's longer name would take the English tail to 62, so the tail goes there (teachersTitle).
      expect(categoryMetadata(t, tier, 'eno.forum', 'en', 93)).toEqual({ title: 'Find English Teachers in Vietnam | eno.forum', description: description.en })
      expect(categoryMetadata(t, tier, 'eno.forum', 'vi', 93)).toEqual({ title: 'Tìm giáo viên tiếng Anh tại Việt Nam | eno.forum', description: description.vi })
    }
  })

  /**
   * ⛔ THE PROFILE SENTENCE ONLY OVER LIVE PROFILES, IN THE HEAD AS ON THE PAGE (review round 2, owner 2026-10-18: "go
   * with recommended"). The lede drops it at 0 (category-lede.test.tsx); so does the description, and with it the
   * og/twitter description (pageShare mirrors it): an emptied /c/teachers stays indexable through stale-noindex.ts's
   * window.
   */
  it('teachers: the description says what profiles show only over live profiles — at 0, the lead and the close alone', () => {
    const t = { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }
    for (const site of ['eno.vn', 'eno.forum'] as const) {
      expect(categoryMetadata(t, 'none', site, 'en', 0).description).toBe('Find English, IELTS and subject teachers in Vietnam. Message them on eno.')
      expect(categoryMetadata(t, 'none', site, 'vi', 0).description).toBe('Tìm giáo viên dạy tiếng Anh, IELTS và các môn học tại Việt Nam. Nhắn tin trên eno.')
      for (const lang of ['en', 'vi'] as const) {
        expect(categoryMetadata(t, 'none', site, lang, 0).description).not.toContain(TEACHERS_PROFILE_SENTENCE[lang])
        expect(categoryMetadata(t, 'none', site, lang, 1).description).toContain(TEACHERS_PROFILE_SENTENCE[lang])
        // Left out, the count is 0: no claim about profiles without the number that supports it.
        expect(categoryMetadata(t, 'none', site, lang).description).toBe(categoryMetadata(t, 'none', site, lang, 0).description)
        // The title never moves with the count (a cached head goes stale).
        expect(categoryMetadata(t, 'none', site, lang, 0).title).toBe(categoryMetadata(t, 'none', site, lang, 93).title)
      }
    }
  })

  /** The wiring: the count the page's robots decision and its lede read (load-category.ts, one cache()'d call per render). */
  it('teachers: (index)/page.tsx hands categoryMetadata its live count (source contract)', () => {
    const src = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/page.tsx'), 'utf8')
    const meta = src.slice(src.indexOf('async function baseMetadata('), src.indexOf('export default async function'))
    expect(meta).toMatch(/const \{ cat, live \} = loaded\n/)
    expect(meta).toMatch(/categoryMetadata\(cat, live > 0 \? linkedTier\(await loadLinkedCount\(cat\.id\), live\) : 'none', SITE_NAME, pageLang\(lang\), live\)/)
  })

  it('teachers: the title is the H1, the description carries the lede\'s profile sentence, and both fit, in both languages on both sites', () => {
    const t = { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }
    // NFC code points, as (home)/home-metadata.test.ts counts: a Vietnamese letter is one character however it was typed.
    const chars = (s: string) => [...s.normalize('NFC')].length
    for (const site of ['eno.vn', 'eno.forum'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        const m = categoryMetadata(t, 'none', site, lang, 93)
        expect(m.title.toLowerCase().startsWith(TEACHERS_H1[lang].toLowerCase()), `${site} ${lang}`).toBe(true)
        expect(m.title.endsWith(` | ${site}`), `${site} ${lang}`).toBe(true)
        expect(m.description).toContain(TEACHERS_PROFILE_SENTENCE[lang])
        expect(chars(m.title), `${site} ${lang}: ${m.title}`).toBeLessThanOrEqual(60)
        expect(chars(m.description), `${site} ${lang}`).toBeLessThanOrEqual(160)
      }
    }
  })

  /**
   * ⛔ THE LAYOUT RENDERS THE H1 THE TITLE IS BUILT FROM (source contract, first-screen-contract.test.ts's way: the
   * layout needs a database to render). category-lede.test.tsx holds <TeachersHeading> to TEACHERS_H1 and the test above
   * holds the title to it, so restoring the generic "{name} in Vietnam" H1 in the layout fails here, not in a SERP.
   */
  it('teachers: (index)/layout.tsx renders <TeachersHeading /> as the teachers row\'s <h1>', () => {
    const src = readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]/(index)/layout.tsx'), 'utf8')
    const code = src.replace(/\{\/\*[\s\S]*?\*\/\}/g, '').replace(/\/\*[\s\S]*?\*\//g, '').replace(/^\s*\/\/.*$/gm, '')
    const h1 = code.match(/<h1 [^>]*>([\s\S]*?)<\/h1>/)?.[1] ?? ''
    // The rentals headline is read for /c/rentals only, so the teachers row always reaches its own branch.
    expect(code).toMatch(/const headline = cat\.slug === 'rentals' \? await loadRentalsHeadline\(cat\.id\) : null/)
    expect(h1).toMatch(/^\s*\{headline \? <RentalsHeading headline=\{headline\} \/>\s*: cat\.slug === TEACHERS_CATEGORY_SLUG \? <TeachersHeading \/>\s*: <>/)
    expect(code).toMatch(/import \{ TeachersHeading \} from '@\/components\/marketplace\/category-lede'/)
    expect(code).toMatch(/import \{ TEACHERS_CATEGORY_SLUG \} from '@\/lib\/teachers\/constants'/)
    expect(TEACHERS_CATEGORY_SLUG).toBe('teachers')
  })

  /**
   * ⛔ UNTIL COUNSEL WORDS THE SCHOOL SIDE (plan C1, decision 4): no "foreign" (not guaranteed by code — TEACHERS_H1), none
   * of the framing the counsel brief asks to avoid (supplying, referring or leasing teachers, brokering, recruiting,
   * "connecting"), and no teacher's job search in a page written for the people hiring. The list is
   * src/test/teachers-counsel-words.ts, the one category-lede.test.tsx holds the rendered lede to.
   */
  it('teachers: the interim Vietnamese says what the English says, and neither says what waits for counsel (plan C1)', () => {
    const t = { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }
    for (const site of ['eno.vn', 'eno.forum'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        for (const live of [0, 93]) {
          const { title, description } = categoryMetadata(t, 'none', site, lang, live)
          expect(`${title} ${description}`.normalize('NFC')).not.toMatch(TEACHERS_COUNSEL_WORDS)
        }
      }
    }
    for (const h of Object.values(TEACHERS_H1)) expect(h.normalize('NFC')).not.toMatch(TEACHERS_COUNSEL_WORDS)
  })

  it('teachers: no count, no "native" or "verified", no "listings" and no visa words, in the title or the description (plan B3)', () => {
    const t = { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }
    for (const site of ['eno.vn', 'eno.forum'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        for (const live of [0, 93]) {
          const { title, description } = categoryMetadata(t, 'none', site, lang, live)
          // `\d` would also catch a stray count: neither may carry one (a cached head goes stale).
          expect(`${title.replace(site, '')} ${description}`).not.toMatch(/\d/)
          expect(`${title} ${description}`).not.toMatch(/native|bản ngữ|bản xứ|verified|xác minh|xác thực|listing|tin đăng|visa|thị thực|residence|tạm trú|immigration|xuất nhập cảnh|TRC/i)
        }
        for (const h of Object.values(TEACHERS_H1)) expect(h).not.toMatch(/native|bản ngữ|verified|xác minh|\d/i)
      }
    }
  })

  it('teachers: "free to message" leaves the title the moment the fee flag does', async () => {
    vi.resetModules()
    vi.doMock('@/lib/site-identity', async (importOriginal) => ({
      ...(await importOriginal<typeof import('@/lib/site-identity')>()),
      POSTING_IS_FREE: false,
    }))
    try {
      const { categoryMetadata: meta } = await import('./category-copy')
      const t = { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }
      expect(meta(t, 'none', 'eno.vn', 'en').title).toBe('Find English Teachers in Vietnam | eno.vn')
      expect(meta(t, 'none', 'eno.vn', 'vi').title).toBe('Tìm giáo viên tiếng Anh tại Việt Nam | eno.vn')
      expect(meta(t, 'none', 'eno.forum', 'en').title).toBe('Find English Teachers in Vietnam | eno.forum')
      for (const site of ['eno.vn', 'eno.forum'] as const) {
        for (const lang of ['en', 'vi'] as const) {
          const m = meta(t, 'none', site, lang, 93)
          expect(`${m.title} ${m.description}`).not.toMatch(/free|miễn phí/i)
        }
      }
    } finally {
      vi.doUnmock('@/lib/site-identity')
      vi.resetModules()
    }
  })

  it('rentals through the generic branch: D-f sentence, never "partner" (V2-10)', () => {
    const r = { slug: 'rentals', name: 'Rentals', nameVi: 'Cho thuê' }
    expect(categoryMetadata(r, 'all', 'eno.vn', 'en').description).toBe('Browse rentals for expats in Vietnam. Every listing links to its original ad on another listing site.')
    expect(categoryMetadata(r, 'all', 'eno.vn', 'vi').description).toBe('Xem tin cho thuê tại Việt Nam. Mỗi tin đều dẫn tới tin gốc trên một trang đăng tin khác.')
    for (const tier of ['all', 'most', 'some'] as const) {
      for (const lang of ['en', 'vi'] as const) {
        expect(categoryMetadata(r, tier, 'eno.vn', lang).description.length).toBeLessThanOrEqual(160)
      }
    }
  })

  it('a row with no nameVi falls back to the English name, as the visible H1 does', () => {
    expect(categoryMetadata({ slug: 'x', name: 'Misc', nameVi: '' }, 'none', 'eno.vn', 'vi').title).toBe('Misc ở Việt Nam | eno.vn')
  })

  it('every description fits 160 characters', () => {
    for (const slug of ['furniture-appliances', 'jobs', 'teachers', 'rentals']) {
      for (const tier of ['none', 'all', 'most', 'some'] as const) {
        for (const lang of ['en', 'vi'] as const) {
          expect(categoryMetadata({ ...furniture, slug, name: 'Electronics & Appliances', nameVi: 'Điện tử & Gia dụng' }, tier, 'eno.forum', lang).description.length).toBeLessThanOrEqual(160)
        }
      }
    }
  })
})

describe('district metadata claims (V2, CS-3)', () => {
  const at = { place: { en: 'District 1', vi: 'Quận 1' }, inHcmc: true }

  it('the report sentence, no trust-score claim and no bait-price comparison (claim 3; owner 2026-10-04)', () => {
    const own = (lang: 'en' | 'vi') => districtMetadata({ ...at, category: { slug: 'services', name: 'Services', nameVi: 'Dịch vụ' }, total: 12, linked: 'none' }, lang, 'eno.vn')
    expect(own('en').description).toBe('12 services listings in District 1, Ho Chi Minh City. Members can report any listing that breaks the rules.')
    expect(own('vi').description).toBe('12 tin dịch vụ tại Quận 1, TP. Hồ Chí Minh. Sắp xếp theo tin mới nhất và thu hẹp bằng bộ lọc. Thành viên có thể báo cáo bất kỳ tin vi phạm nào.')
  })

  it('teachers carry no seller-trust tail in either language (V2-9b)', () => {
    const t = { ...at, category: { slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên' }, total: 14, linked: 'none' as const }
    expect(districtMetadata(t, 'en', 'eno.vn').description).toBe('14 teachers listings in District 1, Ho Chi Minh City.')
    expect(districtMetadata(t, 'vi', 'eno.vn').description).toBe('14 tin giáo viên tại Quận 1, TP. Hồ Chí Minh.')
  })

  it('jobs name "a job site" / "trang tuyển dụng" in the meta description (V2-8d)', () => {
    const j = { ...at, category: { slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm' } }
    expect(districtMetadata({ ...j, total: 30, linked: 'all' }, 'en', 'eno.vn').description).toMatch(/\. Every one links to its original listing on a job site\.$/)
    expect(districtMetadata({ ...j, total: 30, linked: 'all' }, 'vi', 'eno.vn').description).toMatch(/\. Tất cả đều dẫn tới tin gốc trên trang tuyển dụng\.$/)
    expect(districtMetadata({ ...j, total: 30, linked: 'most' }, 'vi', 'eno.vn').description).toMatch(/Phần lớn dẫn tới tin gốc trên trang tuyển dụng\.$/)
    expect(districtMetadata({ ...j, total: 30, linked: 'some' }, 'en', 'eno.vn').description).toMatch(/Some link to their original listing on a job site\.$/)
    expect(districtMetadata({ ...j, total: 1, linked: 'all' }, 'vi', 'eno.vn').description).toMatch(/Tin này dẫn tới tin gốc trên trang tuyển dụng\.$/)
  })

  it('a row with no nameVi falls back to the English name in Vietnamese (review)', () => {
    const m = districtMetadata({ ...at, category: { slug: 'misc', name: 'Misc', nameVi: '' }, total: 12, linked: 'none' }, 'vi', 'eno.vn')
    expect(m.title).toBe('Misc tại Quận 1, TP. Hồ Chí Minh | eno.vn')
    expect(m.description).toMatch(/^12 tin misc tại Quận 1/)
  })

  // One noun per category for the description and the on-page lede: jobs say "a job site" everywhere;
  // retail keeps "a source site"; nothing says "partner".
  it('districtLinkedSentence names a job site for jobs and a source site elsewhere', () => {
    expect(districtLinkedSentence('all', 'jobs', 'en', 30)).toBe('Every one links to its original listing on a job site.')
    expect(districtLinkedSentence('all', 'jobs', 'vi', 30)).toBe('Tất cả đều dẫn tới tin gốc trên trang tuyển dụng.')
    expect(districtLinkedSentence('all', 'electronics', 'en', 30)).toBe('Every one links to its original listing on a source site.')
    expect(districtLinkedSentence('some', 'electronics', 'vi', 30)).toBe('Một số tin dẫn tới tin gốc trên trang nguồn.')
  })
})

describe('crumbNames (V2-7, V2-11, V2-12)', () => {
  it('equals the visible crumbs in each language', () => {
    expect(crumbNames({ name: 'Rentals', nameVi: 'Cho thuê' }, 'vi')).toEqual({ home: SITE_NAME, category: 'Cho thuê' })
    expect(crumbNames({ name: 'Rentals', nameVi: 'Cho thuê' }, 'en')).toEqual({ home: SITE_NAME, category: 'Rentals' })
    expect(crumbNames({ name: 'Misc', nameVi: '' }, 'vi').category).toBe('Misc')
  })

  it('NAV-10: the root is the site, never "Home" — the category named Home made the trail "Home / Home"', () => {
    const home = { name: 'Home', nameVi: 'Nhà cửa' }
    expect(crumbNames(home, 'en', 'eno.vn')).toEqual({ home: 'eno.vn', category: 'Home' })
    expect(crumbNames(home, 'vi', 'eno.vn')).toEqual({ home: 'eno.vn', category: 'Nhà cửa' })
    // eno.forum's trail names eno.forum (vitest builds the services edition).
    expect(crumbNames(home, 'en').home).toBe('eno.forum')
    // The visible root crumb on both pages is the same constant, not the "Home" UI string.
    const read = (f: string) => readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]', f), 'utf8')
    for (const f of ['(index)/layout.tsx', '[district]/page.tsx']) {
      const s = read(f)
      // The category index's crumb carries prefetch={false} since speed plan item 7 (2026-10-16).
      expect(s, f).toMatch(/<BreadcrumbLink render=\{<Link href=\{localizedHref\('\/', (?:lang|seg)\)\}(?: prefetch=\{false\})? \/>\} className="[^"]*">\{SITE_NAME\}<\/BreadcrumbLink>/)
      expect(s, f).not.toContain('<Tr text="Home" />')
    }
    // Batch 64: the category index's trail is off below sm (CSS, never [hidden]); a district page keeps its own at every width.
    expect(read('(index)/layout.tsx')).toContain('<Breadcrumb className="mb-4 max-sm:hidden">')
    expect(read('[district]/page.tsx')).toContain('<Breadcrumb className="mb-4">')
  })

  it('both pages build their JSON-LD crumbs from it (source contract)', () => {
    const read = (f: string) => readFileSync(join(process.cwd(), 'src/app/[lang]/c/[category]', f), 'utf8')
    for (const f of ['(index)/page.tsx', '[district]/page.tsx']) {
      const s = read(f)
      expect(s, f).toMatch(/name: crumbs\.home, item: hostUrl/)
      expect(s, f).toMatch(/name: crumbs\.category, item: `\$\{hostUrl\}\/c\/\$\{cat\.slug\}`/)
      expect(s, f).not.toMatch(/name: 'Home'/)
    }
    expect(read('[district]/page.tsx')).toMatch(/name: place\[lang\]/)
  })
})

/** SEO Site Checkup 2026-11-29: /c/rentals said 66 characters and the category titles named none of the page's words. */
describe('short descriptions and bare titles (SEO Site Checkup 2026-11-29)', () => {
  const top = [
    { slug: 'quan-7', label: { en: 'District 7', vi: 'Quận 7' }, count: 900 },
    { slug: 'binh-thanh', label: { en: 'Binh Thanh', vi: 'Bình Thạnh' }, count: 800 },
    { slug: 'quan-2', label: { en: 'District 2', vi: 'Quận 2' }, count: 700 },
  ]
  it('a short rentals description gains RentalsDistricts\' own sentence; a long one is left alone', () => {
    const short = '7,804 homes for rent in Vietnam — 7,687 apartments and 117 houses.'
    expect(withBusiestDistricts(short, top, 'en')).toBe(`${short} The most listings are in District 7, Binh Thanh and District 2.`)
    expect(withBusiestDistricts('7.804 chỗ ở cho thuê tại Việt Nam.', top, 'vi')).toBe('7.804 chỗ ở cho thuê tại Việt Nam. Nhiều tin nhất ở Quận 7, Bình Thạnh và Quận 2.')
    const long = 'x'.repeat(125)
    expect(withBusiestDistricts(long, top, 'en')).toBe(long)
    expect(withBusiestDistricts(short, [], 'en')).toBe(short)
  })
  it('drops districts, never cuts one, to stay within the result', () => {
    const near = `${'y'.repeat(100)}.`
    const out = withBusiestDistricts(near, top, 'en')
    expect(out.length).toBeLessThanOrEqual(155)
    expect(out === near || /The most listings are in [A-Z][^.]*\.$/.test(out)).toBe(true)
  })
  it('/c/vehicles says what its searches say, whole, in both languages', () => {
    const t = (lang: 'en' | 'vi') => categoryMetadata({ slug: 'vehicles', name: 'Vehicles', nameVi: 'Xe cộ' }, 'none', 'eno.vn', lang).title
    expect(t('en')).toBe('Used Cars & Motorbikes for Sale in Vietnam | eno.vn')
    expect(t('vi')).toBe('Mua bán ô tô, xe máy cũ ở Việt Nam | eno.vn')
  })
  it('a category title names its first aisles while they fit, else the bare head', () => {
    expect(categoryTitle('electronics', 'Electronics in Vietnam', 'en', 'eno.vn')).toBe('Electronics in Vietnam: Phones, Laptops, TVs | eno.vn')
    expect(categoryTitle('no-such-category', 'Misc in Vietnam', 'en', 'eno.vn')).toBe('Misc in Vietnam | eno.vn')
    for (const slug of ['vehicles', 'property', 'furniture-appliances', 'electronics', 'fashion-beauty', 'sports', 'baby-kids', 'books-stationery', 'hobbies-sports', 'pets', 'jobs', 'services', 'community-events', 'tickets-travel', 'food-drink']) {
      for (const lang of ['en', 'vi'] as const) {
        const t = categoryMetadata({ slug, name: 'Name', nameVi: 'Tên' }, 'none', 'eno.vn', lang).title
        expect(t.length).toBeLessThanOrEqual(60)
        expect(t).not.toMatch(/\bOther\b|Khác/)
      }
    }
  })
})

describe('aisle names in titles never reach a licence-checked or forum-only aisle', () => {
  it('no visa run, e-Visa, legal & permits or itinerary in any category title, in either language', () => {
    for (const slug of ['tickets-travel', 'services', 'community-events', 'jobs', 'vehicles', 'property']) {
      for (const lang of ['en', 'vi'] as const) {
        const t = categoryMetadata({ slug, name: 'Name', nameVi: 'Tên' }, 'none', 'eno.vn', lang).title
        expect(t).not.toMatch(/visa|thị thực|legal|permit|pháp lý|giấy phép|itinerar|lịch trình/i)
      }
    }
  })
  it('an aisle that repeats the category word is skipped', () => {
    expect(categoryTitle('sports', 'Sports in Vietnam', 'en', 'eno.vn')).not.toMatch(/Sports in Vietnam: .*Sport/)
  })
})

describe('the district filler', () => {
  it('never says "them" of one listing', () => {
    const one = { category: { slug: 'services', name: 'Services', nameVi: 'Dịch vụ' }, place: { en: 'Binh Trung', vi: 'Bình Trưng' }, inHcmc: false, total: 1, linked: 'none' as const }
    for (const lang of ['en', 'vi'] as const) expect(districtMetadata(one, lang, 'eno.vn').description).not.toContain(DISTRICT_TOOLS_SENTENCE[lang])
  })
})
