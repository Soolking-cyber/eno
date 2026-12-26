import { describe, it, expect } from 'vitest'
import { modelLines,
  BAND_MIN, RANGE_MIN, bikeCohorts, carCohorts, districtCounts, isVinFast, periodOf, publishedDayPrice, quantile, shopLines, summarize, trustedHubRow, type HubRow,
} from './vehicle-hub-stats'
import { MARKETPLACE_GUIDE_PATHS, marketplaceGuideAlternates, MARKETPLACE_GUIDE_SLUGS } from './expat-guides'
import { isVehicleHireReference } from './rental-places'
import { hcmcIsoDate, linkState, referenceSources } from './vehicle-hub-stats'
import { hubBooking, hubDisclosure, hubIntro, type HubCopyInput } from './vehicle-hub-copy'

const car = (price: number, seats: string | null, title = 'Toyota Vios 2022', unit = 'VND/day'): HubRow => ({
  price, priceUnit: unit, title, district: 'Quận 1',
  attributes: JSON.stringify({ rentalPeriod: unit === 'VND/day' ? 'daily' : 'monthly', ...(seats ? { seats } : {}) }),
})
const bike = (price: number, period: 'daily' | 'monthly', transmission: 'automatic' | 'manual'): HubRow => ({
  price, priceUnit: period === 'daily' ? 'VND/day' : 'VND/month', title: 'Honda Vision', district: null,
  attributes: JSON.stringify({ rentalPeriod: period, transmission }),
})

describe('summarize — the method the hub prints', () => {
  it('gives no figure below RANGE_MIN, a low–high range below BAND_MIN, and a median + middle half from BAND_MIN', () => {
    expect(summarize([1, 2, 3, 4].map((x) => x * 100_000))).toEqual({ kind: 'too-few', n: RANGE_MIN - 1 })
    const range = summarize(Array.from({ length: RANGE_MIN }, (_, i) => (i + 1) * 100_000))
    expect(range).toEqual({ kind: 'range', n: RANGE_MIN, min: 100_000, max: 500_000 })
    const band = summarize(Array.from({ length: BAND_MIN }, (_, i) => (i + 1) * 100_000))
    expect(band.kind).toBe('band')
    if (band.kind === 'band') {
      expect(band.n).toBe(BAND_MIN)
      // 1..20 × 100k: median 10.5 → 1,050,000; type-7 quartiles 5.75 / 15.25 → rounded to 1,000.
      expect(band.median).toBe(1_050_000)
      expect(band.p25).toBe(575_000)
      expect(band.p75).toBe(1_525_000)
    }
  })

  it('ignores zero, negative and non-finite prices rather than letting them drag the median', () => {
    expect(summarize([0, -5, Number.NaN, 100_000, 200_000, 300_000, 400_000, 500_000]).n).toBe(5)
  })

  it('interpolates quantiles like QUARTILE.INC', () => {
    expect(quantile([1, 2, 3, 4], 0.5)).toBe(2.5)
    expect(quantile([10], 0.25)).toBe(10)
  })
})

describe('cohorts', () => {
  it('cars: DAY prices only — a month-priced car never enters a day cohort', () => {
    const rows = [...Array.from({ length: 5 }, () => car(800_000, '5')), car(20_000_000, '5', 'Kia', 'VND/month')]
    const all = carCohorts(rows).find((c) => c.key === 'all')!.summary
    expect(all.n).toBe(5)
  })

  it('cars: 4 and 5 seats are one cohort, 7 seats another, VinFast by name', () => {
    const rows = [car(1, '4'), car(1, '5'), car(1, '7'), car(1, null, 'VinFast VF5 2026'), car(1, null, 'VF3 ECO Vinfast VF3')]
    const n = Object.fromEntries(carCohorts(rows).map((c) => [c.key, c.summary.n]))
    expect(n).toEqual({ all: 5, 'seats-4-5': 2, 'seats-7': 1, vinfast: 2 })
    expect(isVinFast({ ...car(1, null), title: 'Toyota Vios' })).toBe(false)
    // The petrol VinFasts are not "VinFast electric" (the car rental partners' Lux A, 2026-11-17).
    expect(isVinFast({ ...car(1, null), title: 'VinFast Lux A 2022 self-drive rental (4 seats)' })).toBe(false)
    expect(isVinFast({ ...car(1, null), title: 'VinFast Fadil 2021' })).toBe(false)
    expect(isVinFast({ ...car(1, null), title: 'VinFast VF5 Plus 2025' })).toBe(true)
  })

  it('bikes: day and month are separate cohorts, and a month price is never derived from a day price', () => {
    const rows = [
      ...Array.from({ length: 6 }, () => bike(150_000, 'daily', 'automatic')),
      ...Array.from({ length: 6 }, () => bike(2_500_000, 'monthly', 'automatic')),
    ]
    const c = Object.fromEntries(bikeCohorts(rows).map((x) => [x.key, x.summary]))
    expect(c['daily-all']).toMatchObject({ kind: 'range', n: 6, min: 150_000, max: 150_000 })
    expect(c['monthly-all']).toMatchObject({ kind: 'range', n: 6, min: 2_500_000, max: 2_500_000 })
    expect(c['daily-manual']).toEqual({ kind: 'too-few', n: 0 })
  })

  it('reads the period from attributes first, then from the price unit', () => {
    expect(periodOf({ price: 1, priceUnit: 'VND/month', title: '', district: null, attributes: JSON.stringify({ rentalPeriod: 'daily' }) })).toBe('daily')
    expect(periodOf({ price: 1, priceUnit: 'VND/week', title: '', district: null, attributes: null })).toBe('weekly')
    expect(periodOf({ price: 1, priceUnit: 'VND', title: '', district: null, attributes: '{bad json' })).toBeNull()
  })

  it('counts districts largest first and leaves out rows with none', () => {
    const rows: HubRow[] = [car(1, '5'), car(1, '5'), { ...car(1, '5'), district: 'Quận 7' }, { ...car(1, '5'), district: null }]
    expect(districtCounts(rows)).toEqual([{ district: 'Quận 1', count: 2 }, { district: 'Quận 7', count: 1 }])
  })
})

describe('the hubs are registered, paired and reserved', () => {
  const HUBS = ['car-rental-ho-chi-minh-city', 'thue-xe-tu-lai-tphcm', 'motorbike-rental-ho-chi-minh-city', 'thue-xe-may-tphcm']

  it('are in the pages sitemap and reserved as handles', () => {
    for (const s of HUBS) {
      expect(MARKETPLACE_GUIDE_PATHS).toContain(`/${s}`)
      expect(MARKETPLACE_GUIDE_SLUGS).toContain(s)
    }
  })

  it('declare a reciprocal hreflang pair with x-default on the English page', () => {
    expect(marketplaceGuideAlternates('car-rental-ho-chi-minh-city').languages).toEqual({
      en: '/car-rental-ho-chi-minh-city', 'vi-VN': '/thue-xe-tu-lai-tphcm', 'x-default': '/car-rental-ho-chi-minh-city',
    })
    expect(marketplaceGuideAlternates('thue-xe-tu-lai-tphcm').languages).toEqual(marketplaceGuideAlternates('car-rental-ho-chi-minh-city').languages)
    expect(marketplaceGuideAlternates('thue-xe-may-tphcm').languages).toEqual({
      en: '/motorbike-rental-ho-chi-minh-city', 'vi-VN': '/thue-xe-may-tphcm', 'x-default': '/motorbike-rental-ho-chi-minh-city',
    })
  })
})

describe('isVehicleHireReference — the PDP noindex rule', () => {
  it('is true only for an outbound-linked vehicle-hire row in rentals', () => {
    const base = { affiliateUrl: 'https://www.mioto.vn/car/x/ABC', categorySlug: 'rentals' }
    expect(isVehicleHireReference({ ...base, subcategorySlug: 'car-rental' })).toBe(true)
    expect(isVehicleHireReference({ ...base, subcategorySlug: 'motorbike-rental' })).toBe(true)
    // A car a real person posts has no affiliateUrl: stays indexable.
    expect(isVehicleHireReference({ ...base, affiliateUrl: null, subcategorySlug: 'car-rental' })).toBe(false)
    // Imported homes (Rever) keep their indexing.
    expect(isVehicleHireReference({ ...base, affiliateUrl: 'https://rever.vn/x', subcategorySlug: 'apartment-rental' })).toBe(false)
    expect(isVehicleHireReference({ ...base, affiliateUrl: 'https://rever.vn/x', subcategorySlug: null })).toBe(false)
    // Vehicles FOR SALE are another category.
    expect(isVehicleHireReference({ affiliateUrl: 'https://x.vn/y', categorySlug: 'vehicles', subcategorySlug: 'car' })).toBe(false)
  })
})


describe('the hub trust copy follows what is actually live (codex/opus review, 2026-09-29)', () => {
  const input = (state: HubCopyInput['state'], lang: 'en' | 'vi' = 'en', kind: 'car' | 'motorbike' = 'car'): HubCopyInput =>
    ({ kind, lang, state, n: '6,156', from: state === 'none' ? '' : 'Mioto and BonbonCar', site: 'eno.vn' })

  it('counts linked ROWS, not sellers with any linked row', () => {
    expect(linkState(10, 10)).toBe('all')
    expect(linkState(10, 9)).toBe('some') // one person posted a car directly: no longer "all"
    expect(linkState(10, 0)).toBe('none')
    expect(linkState(0, 0)).toBe('none')
    expect(referenceSources([{ name: 'Mioto', linkedCount: 5 }, { name: 'Anh Tuấn', linkedCount: 0 }])).toEqual(['Mioto'])
  })

  it('says "every" and "reference listings" only when every row books on its source', () => {
    expect(hubIntro(input('all'))).toContain('Every car links to the page where you book it.')
    expect(hubDisclosure(input('all'))).toMatch(/^These are reference listings/)
    for (const lang of ['en', 'vi'] as const) {
      for (const kind of ['car', 'motorbike'] as const) {
        const some = input('some', lang, kind)
        expect(hubIntro(some)).not.toMatch(/Every|Mỗi xe đều/)
        expect(hubDisclosure(some)).not.toMatch(/^These are|^Đây là các tin tham khảo/)
        expect(hubBooking(some)).toMatch(/chat|nhắn tin/)
        expect(hubDisclosure(input('none', lang, kind))).toBeUndefined()
        expect(hubBooking(input('none', lang, kind))).not.toMatch(/not with eno\.vn|không qua eno\.vn/)
      }
    }
  })

  it('dates the JSON-LD on Ho Chi Minh City’s calendar, like the printed date', () => {
    // 2026-09-29 20:30 UTC is already 30 September in Saigon (UTC+7).
    expect(hcmcIsoDate(new Date('2026-09-29T20:30:00Z'))).toBe('2026-09-30')
  })
})

describe('the hub copy names the site it is served on', () => {
  it('says eno.forum on eno.forum, never a hard-coded eno.vn', () => {
    const forum = { kind: 'car' as const, lang: 'en' as const, state: 'some' as const, n: '3', from: 'Mioto', site: 'eno.forum' }
    for (const text of [hubDisclosure(forum)!, hubBooking(forum), hubIntro(forum)]) expect(text).not.toContain('eno.vn')
    expect(hubDisclosure(forum)).toContain('eno.forum')
  })
})

describe('a day price the shop lists for a bike priced by the month (OpenSEO audit 2026-11-26)', () => {
  const monthly = (price: number, dayPrice?: unknown, transmission: 'automatic' | 'manual' = 'automatic'): HubRow => ({
    price, priceUnit: 'VND/month', title: 'Honda PCX 150', district: 'Quận 2',
    attributes: JSON.stringify({ rentalPeriod: 'monthly', transmission, ...(dayPrice === undefined ? {} : { dayPrice }) }),
  })

  it('reads the listed day price; never one derived from the month, and nothing from a malformed value', () => {
    expect(publishedDayPrice(bike(150_000, 'daily', 'automatic'))).toBe(150_000)
    expect(publishedDayPrice(monthly(4_500_000, '450000'))).toBe(450_000)
    expect(publishedDayPrice(monthly(4_500_000))).toBeNull()
    for (const bad of ['', '0', '-5', '4.5e5', 'abc', 450_000, '12']) expect(publishedDayPrice(monthly(4_500_000, bad))).toBeNull()
  })

  it('counts in the day figures beside the bikes priced by the day; the month figures stay the month prices', () => {
    const rows = [bike(100_000, 'daily', 'manual'), bike(260_000, 'daily', 'automatic'), ...[280, 300, 350, 450, 550].map((k) => monthly(k * 10_000, String(k * 1000)))]
    const c = Object.fromEntries(bikeCohorts(rows).map((x) => [x.key, x.summary]))
    expect(c['daily-all']).toEqual({ kind: 'range', n: 7, min: 100_000, max: 550_000 })
    expect(c['daily-automatic']).toMatchObject({ kind: 'range', n: 6, min: 260_000 })
    expect(c['monthly-all']).toEqual({ kind: 'range', n: 5, min: 2_800_000, max: 5_500_000 })
    // Without a listed day price, a month row adds nothing to the day figures.
    const plain = Object.fromEntries(bikeCohorts([bike(100_000, 'daily', 'manual'), ...[1, 2, 3, 4, 5].map(() => monthly(3_000_000))]).map((x) => [x.key, x.summary]))
    expect(plain['daily-all']).toEqual({ kind: 'too-few', n: 1 })
  })

  it("the shops side by side: partners by name, most bikes first, each one's lowest day and month; everyone else one unnamed line, last", () => {
    const shop = (name: string, partner: boolean) => ({ name, href: `/${name.toLowerCase()}`, partner })
    const lines = shopLines([
      { ...monthly(3_000_000, '300000'), shop: shop('Mile', true) },
      { ...monthly(2_800_000, '280000'), shop: shop('Mile', true) },
      { ...bike(1_290_000, 'daily', 'manual'), shop: shop('Mile', true) },
      { ...bike(260_000, 'daily', 'automatic'), shop: shop('Scooter', true) },
      { ...bike(100_000, 'daily', 'automatic'), shop: shop('A Person', false) },
      { ...bike(120_000, 'daily', 'automatic'), shop: shop('Another Person', false) },
    ])
    expect(lines).toEqual([
      { name: 'Mile', href: '/mile', count: 3, dayFrom: 280_000, monthFrom: 2_800_000 },
      { name: 'Scooter', href: '/scooter', count: 1, dayFrom: 260_000, monthFrom: null },
      { name: null, href: null, count: 2, dayFrom: 100_000, monthFrom: null },
    ])
    expect(JSON.stringify(lines)).not.toMatch(/Person/)
  })

  it('a day price counts only from a partner shop: anyone else\'s is dropped before the figures read it', () => {
    const r = monthly(3_000_000, '1000')
    expect(publishedDayPrice(trustedHubRow(r, false))).toBeNull()
    expect(JSON.parse(trustedHubRow(r, false).attributes!)).toEqual({ rentalPeriod: 'monthly', transmission: 'automatic' })
    expect(publishedDayPrice(trustedHubRow(r, true))).toBe(1000)
    const daily = bike(150_000, 'daily', 'automatic')
    expect(trustedHubRow(daily, false)).toBe(daily) // nothing to drop: the same row
  })
})

describe('modelLines (owner, 2026-12-20)', () => {
  const bike = (id: string, title: string, price: number, period: 'daily' | 'monthly', dayPrice?: string, partner = true, imported = true) => ({
    id, title, price, priceUnit: period === 'daily' ? 'VND/day' : 'VND/month', district: 'Quận 2', partner, imported,
    attributes: JSON.stringify({ rentalPeriod: period, ...(dayPrice ? { dayPrice } : {}) }),
  })
  it('the model as people search it, with the day price its shop lists and the month price', () => {
    expect(modelLines([
      bike('a', 'Honda ADV 160 (2026) motorbike rental', 7_000_000, 'monthly', '700000'),
      bike('b', 'Honda CB500X motorbike rental', 1_550_000, 'daily'),
      bike('c', 'Honda SH 150i ABS (2021) motorbike rental', 5_500_000, 'monthly', '550000'),
    ])).toEqual([
      { name: 'Honda ADV 160', href: '/listings/a', day: 700_000, month: 7_000_000 },
      { name: 'Honda CB500X', href: '/listings/b', day: 1_550_000, month: null },
      { name: 'Honda SH 150i', href: '/listings/c', day: 550_000, month: 5_500_000 },
    ])
  })
  // Two more models, so the list is long enough to be one.
  const others = [bike('x1', 'Honda Vision motorbike rental', 2_800_000, 'monthly', '280000'), bike('x2', 'Yamaha Janus motorbike rental', 2_800_000, 'monthly', '280000')]
  const nvx = (...rows: ReturnType<typeof bike>[]) => modelLines([...rows, ...others]).find((m) => m.name === 'Yamaha NVX 155')
  it('one model that two shops write with and without "cc" is one line, the cheaper by the month', () => {
    const lines = modelLines([bike('c1', 'Kymco Candy 50cc (2025-2026) motorbike rental', 2_800_000, 'monthly', '280000'), bike('c2', 'Kymco Candy 50 (2023-2026) motorbike rental', 180_000, 'daily'), ...others])
    expect(lines.filter((m) => m.name.startsWith('Kymco'))).toEqual([{ name: 'Kymco Candy 50', href: '/listings/c1', day: 280_000, month: 2_800_000 }])
  })
  it('an electric scooter is a model too; a bike in Hanoi is not on this page\'s list', () => {
    expect(modelLines([
      bike('k', 'VinFast Klara S V1 (2021-2023) e-scooter rental', 3_000_000, 'monthly', '300000'),
      bike('q', 'Dat Bike Quantum S3 (2024) e-scooter rental', 3_500_000, 'monthly', '350000'),
      bike('h', 'VinFast Evo Grand e-scooter rental in Hanoi', 200_000, 'daily'),
      others[0],
    ]).map((m) => [m.name, m.day, m.month])).toEqual([['Dat Bike Quantum S3', 350_000, 3_500_000], ['Honda Vision', 280_000, 2_800_000], ['VinFast Klara S', 300_000, 3_000_000]])
  })
  it('⛔ two versions of one model are one line, the cheaper bike\'s: both prices its own, as the page it links to shows (gate, 2026-12-20)', () => {
    const old = bike('old', 'Yamaha NVX 155 ABS v1 (2017-2018) motorbike rental', 3_500_000, 'monthly', '350000')
    expect(nvx(old, bike('new', 'Yamaha NVX 155 ABS v2 (2022) motorbike rental', 4_500_000, 'monthly', '450000'))).toEqual({ name: 'Yamaha NVX 155', href: '/listings/old', day: 350_000, month: 3_500_000 })
    // The same day price: the lower month, with its own link.
    expect(nvx(old, bike('new', 'Yamaha NVX 155 ABS v2 (2022) motorbike rental', 3_200_000, 'monthly', '350000'))).toEqual({ name: 'Yamaha NVX 155', href: '/listings/new', day: 350_000, month: 3_200_000 })
    // ⛔ A bike with no day price, or with no month price, never takes the line from a cheaper one that has both.
    const both = { name: 'Yamaha NVX 155', href: '/listings/old', day: 350_000, month: 3_500_000 }
    expect(nvx(old, bike('new', 'Yamaha NVX 155 ABS v2 (2022) motorbike rental', 4_500_000, 'monthly'))).toEqual(both)
    expect(nvx(bike('new', 'Yamaha NVX 155 ABS v2 (2022) motorbike rental', 3_500_000, 'monthly'), old)).toEqual(both)
    expect(nvx(bike('new', 'Yamaha NVX 155 ABS v2 (2022) motorbike rental', 300_000, 'daily'), old)).toEqual(both)
    // One by the month only, one by the day only: never one bike's month beside another's day.
    expect(nvx(bike('m', 'Yamaha NVX 155 motorbike rental', 3_000_000, 'monthly'), bike('d', 'Yamaha NVX 155 motorbike rental', 300_000, 'daily'))).toEqual({ name: 'Yamaha NVX 155', href: '/listings/m', day: null, month: 3_000_000 })
  })
  it('⛔ no line for a person\'s post, an offer of several bikes, or a title with no maker', () => {
    const odd = [
      bike('p', 'Honda Wave motorbike rental', 100_000, 'daily', undefined, false),
      bike('q', 'Scooter rental: Honda Air Blade, Scomadi TT125i or vintage Vespa', 260_000, 'daily'),
      bike('r', '🛵 MOTORBIKE RENTAL IN SAIGON – ONLY 100,000 VND / DAY!', 100_000, 'daily'),
    ]
    expect(modelLines([...odd, ...others, bike('x3', 'Honda Lead 125 motorbike rental', 3_000_000, 'monthly')]).map((m) => m.name)).toEqual(['Honda Lead 125', 'Honda Vision', 'Yamaha Janus'])
  })
  it('a partner\'s bike of a make nobody listed is there by itself (owner, 2026-12-20)', () => {
    const names = modelLines([
      bike('y', 'Yadea Odora (2025) e-scooter rental', 2_000_000, 'monthly', '200000'),
      bike('g', 'GPX Demon 150 GR motorbike rental', 3_000_000, 'monthly', '300000'),
      bike('e', 'Royal Enfield Classic 350 motorbike rental', 9_000_000, 'monthly'),
      bike('s', 'Peugeot Django 125 for rent · automatic scooter', 3_500_000, 'monthly'),
    ]).map((m) => m.name)
    expect(names).toEqual(['GPX Demon 150 GR', 'Peugeot Django 125', 'Royal Enfield Classic 350', 'Yadea Odora'])
  })
  it('⛔ a title typed by hand is a model only with a known make: a district or a shop before "motorbike rental" is not one', () => {
    const typed = (id: string, title: string) => bike(id, title, 1_000_000, 'monthly', undefined, true, false)
    expect(modelLines([typed('1', 'Thao Dien motorbike rental'), typed('2', 'Flamingo Travel 24/7 motorbike rental'), typed('3', 'Suzuki Raider 150 motorbike rental'), ...others]).map((m) => m.name))
      .toEqual(['Honda Vision', 'Suzuki Raider 150', 'Yamaha Janus'])
  })
  it('a make alone, or an offer of several, is no model', () => {
    const odd = ['Vespa motorbike rental', 'Scooter rental: Honda Air Blade, Scomadi TT125i or vintage Vespa', 'Honda Wave, Vision motorbike rental', 'Honda Vision'].map((t, i) => bike(`o${i}`, t, 1_000_000, 'monthly'))
    expect(modelLines([...odd, ...others, bike('x3', 'Honda Lead 125 motorbike rental', 3_000_000, 'monthly')])).toHaveLength(3)
  })
  it('two models are no list', () => {
    expect(modelLines(others)).toEqual([])
  })
})
