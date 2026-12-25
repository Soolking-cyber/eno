import { describe, expect, it } from 'vitest'
import type { PriceSummary } from '@/lib/vehicle-hub-stats'
import type { VehicleHubData } from '@/lib/vehicle-hubs'
import { bikeHubAnswer, bikeHubDescription, bikeHubTitle, carHubDescription, carHubTitle } from './vehicle-hub-meta'
import { withinResult } from './site-identity'
import { SITE_NAME } from './edition'

const band = (median: number, p25: number, p75: number, n = 40): PriceSummary => ({ kind: 'band', n, median, p25, p75, min: p25, max: p75 })

function hub(all: PriceSummary, seven: PriceSummary, total = 42): VehicleHubData {
  return {
    kind: 'car',
    total,
    cohorts: [
      { key: 'all', summary: all },
      { key: 'seats-4-5', summary: { kind: 'too-few', n: 2 } },
      { key: 'seats-7', summary: seven },
      { key: 'vinfast', summary: { kind: 'too-few', n: 0 } },
    ],
  } as unknown as VehicleHubData
}

const FALLBACK = 'the old wording'

describe('carHubDescription (owner 2026-11-22: answer "what does a self-drive car cost a day" first)', () => {
  it('English: the median and middle half of every car, then the 7-seat median', () => {
    expect(carHubDescription(hub(band(900_000, 800_000, 1_000_000), band(1_000_000, 900_000, 1_200_000)), 'en', FALLBACK)).toBe(
      'Self-drive car hire in Ho Chi Minh City: from 800,000 đ a day (middle half 800,000 đ–1,000,000 đ); 7-seaters about 1,000,000 đ. 42 cars from local shops.',
    )
  })

  it('Vietnamese: dot separators, /ngày', () => {
    expect(carHubDescription(hub(band(900_000, 800_000, 1_000_000), band(1_000_000, 900_000, 1_200_000)), 'vi', FALLBACK)).toBe(
      'Thuê xe tự lái TP.HCM: từ 800.000 đ/ngày (một nửa số xe 800.000 đ–1.000.000 đ); xe 7 chỗ khoảng 1.000.000 đ. 42 xe từ các cửa hàng địa phương.',
    )
  })

  it('a cohort under BAND_MIN gives its low–high range, as the page does', () => {
    const d = carHubDescription(hub({ kind: 'range', n: 8, min: 700_000, max: 1_700_000 }, { kind: 'range', n: 6, min: 800_000, max: 1_500_000 }), 'en', FALLBACK)
    expect(d).toBe('Self-drive car hire in Ho Chi Minh City: 700,000 đ–1,700,000 đ a day; 7-seaters 800,000 đ–1,500,000 đ. 42 cars from local shops.')
  })

  it('no 7-seat figure: the clause drops out', () => {
    const d = carHubDescription(hub(band(900_000, 800_000, 1_000_000), { kind: 'too-few', n: 2 }), 'en', FALLBACK)
    expect(d).not.toContain('7-seat')
    expect(d).toContain('(middle half 800,000 đ–1,000,000 đ). 42 cars')
  })

  it('the middle half is half the cars, never "most" (codex); equal ends print once', () => {
    const d = carHubDescription(hub(band(900_000, 900_000, 900_000), { kind: 'range', n: 6, min: 1_000_000, max: 1_000_000 }), 'en', FALLBACK)
    expect(d).toBe('Self-drive car hire in Ho Chi Minh City: from 900,000 đ a day; 7-seaters 1,000,000 đ. 42 cars from local shops.')
    expect(d).not.toMatch(/\bmost\b/)
  })

  it('stays within 160 characters with seven-figure prices', () => {
    for (const lang of ['en', 'vi'] as const) {
      const d = carHubDescription(hub(band(1_250_000, 1_000_000, 1_700_000), band(1_500_000, 1_200_000, 2_000_000), 123), lang, FALLBACK)
      expect(d.length).toBeLessThanOrEqual(160)
    }
  })

  it('no figure for all cars: the fallback, never a price the page does not show', () => {
    expect(carHubDescription(hub({ kind: 'too-few', n: 3 }, band(1_000_000, 900_000, 1_200_000)), 'en', FALLBACK)).toBe(FALLBACK)
    expect(carHubDescription({ ...hub({ kind: 'too-few', n: 0 }, { kind: 'too-few', n: 0 }), cohorts: [] }, 'vi', FALLBACK)).toBe(FALLBACK)
  })
})

describe('bikeHubDescription — a price first, only one the page prints (OpenSEO audit 2026-11-26)', () => {
  const bikes = (day: PriceSummary, total = 22) => ({ ...hub(day, day, total), kind: 'motorbike' as const, cohorts: [{ key: 'daily-all', summary: day }] })
  it("opens with the page's search and the lowest day price of its day figures", () => {
    const vi = bikeHubDescription(bikes({ kind: 'range', n: 9, min: 100_000, max: 700_000 }), 'vi', 'FALLBACK')
    expect(vi.startsWith('Thuê xe máy Sài Gòn (TP.HCM) từ 100.000 đ/ngày: 22 xe')).toBe(true)
    expect(bikeHubDescription(bikes({ kind: 'range', n: 9, min: 100_000, max: 700_000 }), 'en', 'FALLBACK')).toMatch(/^Motorbike rental in Ho Chi Minh City \(Saigon\), from 100,000 đ a day: 22 /)
    // A band prints its median and middle half, never its minimum: "about" the median, not "from" a minimum the page hides.
    const wide: PriceSummary = { kind: 'band', n: 22, median: 450_000, p25: 300_000, p75: 550_000, min: 100_000, max: 1_550_000 }
    expect(bikeHubDescription(bikes(wide), 'vi', 'FALLBACK')).toMatch(/^Thuê xe máy Sài Gòn \(TP\.HCM\) khoảng 450\.000 đ\/ngày: /)
    expect(bikeHubDescription(bikes(wide), 'en', 'FALLBACK')).not.toContain('100,000')
  })
  it('no day figure on the page, no price in the description', () => {
    expect(bikeHubDescription(bikes({ kind: 'too-few', n: 4 }), 'vi', 'FALLBACK')).toBe('FALLBACK')
    expect(bikeHubDescription({ ...bikes({ kind: 'too-few', n: 0 }), cohorts: [] }, 'en', 'FALLBACK')).toBe('FALLBACK')
  })
})

describe('bikeHubAnswer — the day and month price in the intro, only figures the page prints (AEO 2026-12-08)', () => {
  const bikes = (day: PriceSummary | null, month: PriceSummary | null) =>
    ({ kind: 'motorbike', total: 22, cohorts: [...(day ? [{ key: 'daily-all', summary: day }] : []), ...(month ? [{ key: 'monthly-all', summary: month }] : [])] }) as unknown as VehicleHubData
  const range = (min: number, max: number): PriceSummary => ({ kind: 'range', n: 9, min, max })
  it('a range gives both ends, a band its median, day then month', () => {
    expect(bikeHubAnswer(bikes(range(100_000, 700_000), range(2_800_000, 7_000_000)), 'en')).toBe('Renting a motorbike here costs from 100,000 đ to 700,000 đ a day, or from 2,800,000 đ to 7,000,000 đ a month.')
    expect(bikeHubAnswer(bikes(band(150_000, 120_000, 200_000), range(2_800_000, 7_000_000)), 'vi')).toBe('Giá thuê xe máy tại đây khoảng 150.000 đ/ngày (trung vị), hoặc từ 2.800.000 đ đến 7.000.000 đ/tháng.')
  })
  it("never a band's minimum, which the page does not print", () => {
    expect(bikeHubAnswer(bikes({ kind: 'band', n: 40, median: 450_000, p25: 300_000, p75: 550_000, min: 90_000, max: 1_550_000 }, null), 'en')).not.toContain('90,000')
  })
  it('only the month when the day block has no figure; equal ends once; nothing when neither has one', () => {
    expect(bikeHubAnswer(bikes({ kind: 'too-few', n: 3 }, range(3_000_000, 3_000_000)), 'en')).toBe('Renting a motorbike here costs 3,000,000 đ a month.')
    expect(bikeHubAnswer(bikes(null, range(3_000_000, 3_000_000)), 'vi')).toBe('Giá thuê xe máy tại đây là 3.000.000 đ/tháng.')
    expect(bikeHubAnswer(bikes({ kind: 'too-few', n: 3 }, { kind: 'too-few', n: 0 }), 'vi')).toBe('')
    expect(bikeHubAnswer(bikes(null, null), 'en')).toBe('')
  })
})

describe('carHubTitle (OpenSEO audit 2026-11-26 finding 6: the search, then a price, as page 1 does)', () => {
  const range = (min: number, max: number): PriceSummary => ({ kind: 'range', n: 8, min, max } as PriceSummary)
  it('a band: from its lowest price, which the page prints beside the median (2026-12-25)', () => {
    expect(carHubTitle(hub(band(1_000_000, 900_000, 1_200_000), band(1_000_000, 900_000, 1_200_000)), 'en', FALLBACK)).toBe('Car Rental in Ho Chi Minh City from 900,000 đ a Day')
    expect(carHubTitle(hub(band(1_000_000, 900_000, 1_200_000), band(1_000_000, 900_000, 1_200_000)), 'vi', FALLBACK)).toBe('Thuê Xe Ô Tô Tự Lái TP.HCM Từ 900.000 đ/Ngày')
  })
  it('a range: from its low end', () => {
    expect(carHubTitle(hub(range(800_000, 1_700_000), { kind: 'too-few', n: 1 } as PriceSummary), 'en', FALLBACK)).toBe('Car Rental in Ho Chi Minh City from 800,000 đ a Day')
    expect(carHubTitle(hub(range(800_000, 1_700_000), { kind: 'too-few', n: 1 } as PriceSummary), 'vi', FALLBACK)).toBe('Thuê Xe Ô Tô Tự Lái TP.HCM Từ 800.000 đ/Ngày')
  })
  it('no figure on the page: the old title', () => {
    expect(carHubTitle(hub({ kind: 'too-few', n: 2 } as PriceSummary, { kind: 'too-few', n: 0 } as PriceSummary), 'en', FALLBACK)).toBe(FALLBACK)
  })
  it('the Vietnamese one keeps its price once withinResult has fitted it with the site name (it cut "…, 4, 5 Và 7 Chỗ" to its head)', () => {
    const vi = carHubTitle(hub(band(1_000_000, 900_000, 1_200_000), band(1_000_000, 900_000, 1_200_000)), 'vi', FALLBACK)
    expect(withinResult(`${vi} | ${SITE_NAME}`, '').title).toContain('Từ 900.000 đ/Ngày')
  })
  it('fits a result: the English one within 60 characters at a 7-digit price', () => {
    expect(carHubTitle(hub(band(1_000_000, 900_000, 1_200_000), band(1_000_000, 900_000, 1_200_000)), 'en', FALLBACK).length).toBeLessThanOrEqual(60)
  })
})

describe('the lowest price the shop table prints, said first (2026-12-25)', () => {
  const day: PriceSummary = { kind: 'band', n: 22, median: 400_000, p25: 280_000, p75: 550_000, min: 100_000, max: 1_550_000 }
  const shop = (name: string | null, dayFrom: number | null) => ({ name, href: null, count: 1, dayFrom, monthFrom: null })
  const bikes = (...shops: ReturnType<typeof shop>[]) => ({ kind: 'motorbike', total: 22, cohorts: [{ key: 'daily-all', summary: day }], shops }) as unknown as VehicleHubData
  const table = bikes(shop('A', 280_000), shop('B', 260_000), shop(null, 100_000))
  it('"from" the table\'s lowest, with the median beside it in the intro', () => {
    expect(bikeHubDescription(table, 'vi', FALLBACK)).toMatch(/^Thuê xe máy Sài Gòn \(TP\.HCM\) từ 100\.000 đ\/ngày: 22 xe/)
    expect(bikeHubDescription(table, 'en', FALLBACK)).toContain('from 100,000 đ a day')
    expect(bikeHubAnswer(table, 'vi')).toBe('Giá thuê xe máy tại đây từ 100.000 đ/ngày (trung vị 400.000 đ).')
    expect(bikeHubAnswer(table, 'en')).toBe('Renting a motorbike here costs from 100,000 đ a day (median 400,000 đ).')
  })
  it('the month the same way, beside the day', () => {
    const month: PriceSummary = { kind: 'band', n: 20, median: 4_500_000, p25: 2_800_000, p75: 5_500_000, min: 2_800_000, max: 7_000_000 }
    const d = { ...table, cohorts: [...table.cohorts, { key: 'monthly-all', summary: month }], shops: table.shops.map((s, i) => ({ ...s, monthFrom: i === 0 ? 2_800_000 : null })) }
    expect(bikeHubAnswer(d, 'vi')).toBe('Giá thuê xe máy tại đây từ 100.000 đ/ngày (trung vị 400.000 đ), hoặc từ 2.800.000 đ/tháng (trung vị 4.500.000 đ).')
  })
  it('a table whose lowest is not below the median: about the median, in both', () => {
    const d = bikes(shop('A', 450_000), shop('B', 500_000))
    expect(bikeHubDescription(d, 'vi', FALLBACK)).toContain('khoảng 400.000 đ/ngày')
    expect(bikeHubAnswer(d, 'vi')).toContain('khoảng 400.000 đ/ngày')
  })
  it('no table on the page (one named shop), or no day price in it: about the median', () => {
    for (const d of [bikes(shop('A', 280_000), shop(null, 100_000)), bikes(shop('A', null), shop('B', null))]) {
      expect(bikeHubDescription(d, 'vi', FALLBACK)).toContain('khoảng 400.000 đ/ngày')
      expect(bikeHubAnswer(d, 'en')).toBe('Renting a motorbike here costs about 400,000 đ a day (the median).')
    }
  })
})

describe('bikeHubTitle (owner, 2026-12-20: the searches name a model)', () => {
  const withModels = (...names: string[]) => ({ models: names.map((name) => ({ name, href: '/listings/x', day: 1, month: 1 })) }) as unknown as VehicleHubData
  it('the searched models the page has, as many as a result shows', () => {
    const t = bikeHubTitle(withModels('Honda ADV 150', 'Honda ADV 160', 'Honda SH 150i', 'Honda Vision', 'Honda Winner X', 'Honda PCX 160', 'Yamaha XSR 155'), FALLBACK)
    expect(t).toBe('Thuê Xe Máy Sài Gòn: ADV 160, XSR 155, SH 150i, Vision')
    expect(withinResult(`${t} | ${SITE_NAME}`, '').title.startsWith(t)).toBe(true)
  })
  it('a model that is gone leaves the title; with fewer than two, the old title', () => {
    expect(bikeHubTitle(withModels('Honda Vision', 'Yamaha XSR 155'), FALLBACK)).toBe('Thuê Xe Máy Sài Gòn: XSR 155, Vision')
    expect(bikeHubTitle(withModels('Honda ADV 150', 'Honda Vision'), FALLBACK)).toBe(FALLBACK)
  })
})
