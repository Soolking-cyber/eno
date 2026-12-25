import { describe, expect, it } from 'vitest'
import { RENTAL_PRICE_BANDS, bandLabel, bandParams, bandRange, liveRentalBands, showsRentalBands } from './rental-price-bands'
import { readExplorerUrl } from './explorer-url'

describe('the rentals list’s price buttons (hub question 57)', () => {
  it('four bands that meet, open at both ends', () => {
    expect(RENTAL_PRICE_BANDS.map(bandRange)).toEqual(['-5000000', '5000000-10000000', '10000000-20000000', '20000000-'])
  })
  it('⛔ the link /c/rentals writes is the price the explorer reads, so the same button is pressed there', () => {
    for (const b of RENTAL_PRICE_BANDS) {
      const u = readExplorerUrl(new URLSearchParams({ category: 'rentals', homes: '1', ...bandParams(b) }))
      expect(u.priceRange).toBe(bandRange(b))
      expect(u.homesOnly).toBe(true)
    }
  })
  it('⛔ a place gets only the prices it has homes at, and none when one price is all it has (hub question 60)', () => {
    const at = (...prices: number[]) => liveRentalBands(prices.map((price) => ({ price, count: 1 })))
    expect(at(3_000_000, 7_000_000)).toEqual(['-5000000', '5000000-10000000'])
    expect(at(12_000_000, 45_000_000)).toEqual(['10000000-20000000', '20000000-'])
    // 5,000,000 is in both of the feed's ranges, which include their ends.
    expect(at(5_000_000)).toEqual(['-5000000', '5000000-10000000'])
    expect(at(2_000_000, 4_500_000)).toEqual([])
    expect(at()).toEqual([])
  })
  it('⛔ a machine-translated language gets the cards’ own figures, never a translation of "Under 5M" ("under 5 years old")', () => {
    const say = (lang: string) => RENTAL_PRICE_BANDS.map((b) => bandLabel(b, (en, vi) => (lang === 'vi' ? vi : lang === 'en' ? en : 'TRANSLATED'), lang).replace(/\u00a0/g, ' '))
    expect(say('en')).toEqual(['Under 5M', '5–10M', '10–20M', '20M+'])
    expect(say('vi')).toEqual(['Dưới 5 tr', '5–10 tr', '10–20 tr', 'Trên 20 tr'])
    expect(say('ru')).toEqual(['≤ 5 млн đ', '5 млн–10 млн đ', '10 млн–20 млн đ', '≥ 20 млн đ'])
    expect(say('ja')).toEqual(['≤ 500万 đ', '500万–1000万 đ', '1000万–2000万 đ', '≥ 2000万 đ'])
  })
  it('not over a list of vehicles or offices, nor another category', () => {
    expect(showsRentalBands('rentals', 'all')).toBe(true)
    expect(showsRentalBands('rentals', 'apartment-rental')).toBe(true)
    expect(showsRentalBands('rentals', 'office-rental')).toBe(false)
    expect(showsRentalBands('vehicles', 'all')).toBe(false)
  })
})
