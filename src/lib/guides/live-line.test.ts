import { readdirSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { SITE_NAME } from '@/lib/edition'
import { withinResult } from '@/lib/site-identity'
import { RANGE_MIN, liveKind, liveLineArm, liveLineArms, liveSentence, openWithLine, typicalBand, type LiveFact } from './live-line'

const S26: LiveFact['subject'] = { kind: 'line', name: 'Samsung Galaxy S26' }
const band = { n: 30, p25: 9_000_000, p75: 11_000_000 }
const sale = (price: number, currency = '₫', isSale = true) => ({ price, currency, sale: isSale })

describe('the live sentence at the head of a guide\'s Google description (owner, 2026-12-20)', () => {
  it('says the price pages\' words, in their money format, in English and Vietnamese', () => {
    expect(liveSentence({ subject: S26, n: 34, band }, 'en')).toBe(`Typical asking price 9M–11M đ for Samsung Galaxy S26 models, from 30 listings on ${SITE_NAME}.`)
    expect(liveSentence({ subject: S26, n: 34, band }, 'vi')).toBe(`Giá rao phổ biến 9tr–11tr cho các mẫu Samsung Galaxy S26, từ 30 tin trên ${SITE_NAME}.`)
    const brand = { kind: 'brand', brand: 'Toyota', topic: 'cars' } as const
    expect(liveSentence({ subject: brand, n: 12, band: { n: 9, p25: 450_000_000, p75: 1_200_000_000 } }, 'en')).toBe(`Typical asking price 450M–1.2B đ for Toyota cars, from 9 listings on ${SITE_NAME}.`)
    expect(liveSentence({ subject: brand, n: 12, band: { n: 9, p25: 450_000_000, p75: 1_200_000_000 } }, 'vi')).toBe(`Giá rao phổ biến 450tr–1,2 tỷ đ cho ô tô Toyota, từ 9 tin trên ${SITE_NAME}.`)
  })

  it('without a range it is a count, the first word capitalised', () => {
    expect(liveSentence({ subject: { kind: 'brand', brand: 'Samsung', topic: 'phones' }, n: 1234, band: null }, 'en')).toBe(`Samsung phones: 1,234 listings on ${SITE_NAME}.`)
    expect(liveSentence({ subject: { kind: 'brand', brand: 'Samsung', topic: 'phones' }, n: 1234, band: null }, 'vi')).toBe(`Điện thoại Samsung: 1.234 tin trên ${SITE_NAME}.`)
    expect(liveSentence({ subject: S26, n: 5, band: null }, 'vi')).toBe(`Các mẫu Samsung Galaxy S26: 5 tin trên ${SITE_NAME}.`)
  })

  it('a hire topic is counted only, in the lane\'s words and city, whatever its prices (day and month mixed)', () => {
    const bikes = { kind: 'rental', topic: 'motorbike-rental' } as const
    expect(liveSentence({ subject: bikes, n: 37, band }, 'en')).toBe(`Motorbikes to rent in Ho Chi Minh City: 37 listings on ${SITE_NAME}.`)
    expect(liveSentence({ subject: bikes, n: 37, band }, 'vi')).toBe(`Xe máy cho thuê tại TP. Hồ Chí Minh: 37 tin trên ${SITE_NAME}.`)
    expect(liveSentence({ subject: { kind: 'rental', topic: 'car-rental' }, n: 41, band: null }, 'en')).toBe(`Cars to rent in Ho Chi Minh City: 41 listings on ${SITE_NAME}.`)
    expect(liveSentence({ subject: { kind: 'rental', topic: 'car-rental' }, n: 41, band: null }, 'vi')).toBe(`Ô tô cho thuê tại TP. Hồ Chí Minh: 41 tin trên ${SITE_NAME}.`)
  })

  it('⛔ never "now", never a year: a name that would print one gets no sentence', () => {
    for (const lang of ['en', 'vi'] as const) {
      for (const s of [liveSentence({ subject: S26, n: 34, band }, lang), liveSentence({ subject: S26, n: 34, band: null }, lang)]) {
        expect(s).not.toMatch(/\bnow\b|\bhiện\b|\b(19|20)\d{2}\b/i)
      }
      expect(liveSentence({ subject: { kind: 'line', name: 'Galaxy 2026 Edition' }, n: 34, band }, lang)).toBeNull()
    }
  })

  it('the range is the middle half of sale prices in ₫ above zero, from RANGE_MIN of them; fewer, and no range', () => {
    expect(RANGE_MIN).toBe(8)
    const eight = [1, 2, 3, 4, 5, 6, 7, 8].map((m) => sale(m * 1_000_000))
    expect(typicalBand(eight)).toEqual({ n: 8, p25: 2_750_000, p75: 6_250_000 })
    expect(typicalBand(eight.slice(1)), 'seven').toBeNull()
    // A free one, a price in dollars and a wanted ad's budget are not asking prices, and do not make up the eight.
    expect(typicalBand([...eight.slice(1), sale(0), sale(900, '$'), sale(5_000_000, '₫', false)])).toBeNull()
    expect(typicalBand([...eight, sale(0), sale(-1), sale(900, '$'), sale(99_000_000, '₫', false)])).toEqual({ n: 8, p25: 2_750_000, p75: 6_250_000 })
  })

  it('only a lane that names a product, or a whole hire topic, may carry a sentence', () => {
    const G = { slug: 'a-guide' }
    expect(liveKind('phones', { brand: 'samsung', line: 'Galaxy S26' }, G)).toEqual({ kind: 'product', brand: 'samsung', line: 'Galaxy S26' })
    expect(liveKind('cars', { brand: 'toyota' }, G)).toEqual({ kind: 'product', brand: 'toyota' })
    expect(liveKind('motorbike-rental', {}, G)).toEqual({ kind: 'rental', topic: 'motorbike-rental' })
    expect(liveKind('car-rental', {}, G)).toEqual({ kind: 'rental', topic: 'car-rental' })
    // A pick that is not a product's name: a price band, a word, an aisle, a city.
    expect(liveKind('phones', { priceMin: 1_000_000, priceMax: 5_000_000 }, G)).toBeNull()
    expect(liveKind('car-rental', { word: 'VinFast' }, G)).toBeNull()
    expect(liveKind('motorbike-rental', { word: 'VinFast', sub: 'ebike-rental' }, G)).toBeNull()
    expect(liveKind('motorbike-rental', { city: 'hanoi' }, G)).toBeNull()
    expect(liveKind('phones', { brand: 'samsung', priceMax: 4_000_000 }, G)).toBeNull()
    expect(liveKind('phones', { line: 'Galaxy S26' }, G), 'a line without its brand has no name').toBeNull()
    // A whole topic other than hire: homes (one lane for dozens of guides), goods, furniture, teachers, jobs, phones as a whole.
    for (const t of ['homes', 'homes-hanoi', 'homes-danang', 'goods', 'furniture', 'kitchen', 'teachers', 'teaching-jobs', 'phones', 'cars', 'tours', 'esim'] as const) expect(liveKind(t, {}, G), t).toBeNull()
    // A brand under a topic no brand names.
    expect(liveKind('homes', { brand: 'x' }, G)).toBeNull()
    expect(liveKind('motorbike-rental', { brand: 'vinfast' }, G)).toBeNull()
  })

  it('⛔ a hire topic only when the whole Ho Chi Minh City topic was the lane from the start, on a guide about no other place', () => {
    const rental = { kind: 'rental', topic: 'motorbike-rental' }
    expect(liveKind('motorbike-rental', {}, { slug: 'rent-a-motorbike-in-saigon' })).toEqual(rental)
    expect(liveKind('motorbike-rental', {}, { slug: 'rent-a-motorbike-in-saigon', picks: [{}] })).toEqual(rental)
    // Fell through to the whole topic from a narrower pick: the VinFast guides, the Hanoi guide.
    expect(liveKind('motorbike-rental', {}, { slug: 'vinfast-scooter-rental', picks: [{ word: 'VinFast', sub: 'ebike-rental' }, { sub: 'ebike-rental' }, {}] })).toBeNull()
    expect(liveKind('car-rental', {}, { slug: 'vinfast-car-rental', picks: [{ word: 'VinFast' }, {}] })).toBeNull()
    expect(liveKind('motorbike-rental', {}, { slug: 'rent-car-motorbike-hanoi', picks: [{ city: 'hanoi' }, {}] })).toBeNull()
    // Another place in the address.
    for (const slug of ['thue-xe-may-da-nang', 'rent-a-motorbike-in-hanoi', 'kinh-nghiem-di-ha-giang-loop-cung-duong-gia-tour-bang-lai', 'hoi-an-scooter-rental']) {
      expect(liveKind('motorbike-rental', {}, { slug }), slug).toBeNull()
    }
    // A product pick is not about a city: unaffected.
    expect(liveKind('phones', { brand: 'samsung' }, { slug: 'samsung-phones-hanoi', picks: [{ brand: 'samsung' }] })).toEqual({ kind: 'product', brand: 'samsung' })
  })
})

describe('the sentence opens the guide\'s own description, which follows it whole', () => {
  const line = `Typical asking price 9M–11M đ for Samsung Galaxy S26 models, from 30 listings on ${SITE_NAME}.`

  it('never cut and never an ellipsis, past the 155 characters other descriptions are cut to (Google: "no limit on how long")', () => {
    const long = 'All six Galaxy S26 Ultra colours, the two sold only by Samsung, whether each is sold in Vietnam and where, and how to check the colours on sale in your country.'
    expect(openWithLine(line, long)).toBe(`${line} ${long}`)
    expect(openWithLine(line, long).length).toBeGreaterThan(155)
    expect(openWithLine(line, long)).not.toContain('…')
    // What every other description still gets: withinResult's cut.
    expect(withinResult(`A guide | ${SITE_NAME}`, `${line} ${long}`).description.length).toBeLessThanOrEqual(155)
  })
})

describe('the A/B arm (January measures the sentence against its holdout)', () => {
  const slugs = readdirSync('src/content/guides').filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5))

  it('is the slug\'s alone: the same on every call, and about half the guides each', () => {
    for (const s of slugs) expect(liveLineArm(s)).toBe(liveLineArm(s))
    const live = slugs.filter((s) => liveLineArm(s) === 'live').length
    expect(live / slugs.length).toBeGreaterThan(0.4)
    expect(live / slugs.length).toBeLessThan(0.6)
  })

  it('is pinned: changing the hash or its salt mid-test would move every page to another arm', () => {
    expect(liveLineArms(['samsung-galaxy-s26-ultra-colors', 'mau-sac-samsung-s26-ultra', 'rent-a-motorbike-in-ho-chi-minh-city', 'a', 'b']).map((r) => r.arm))
      .toEqual(['holdout', 'live', 'holdout', 'live', 'live'])
  })

  it('lists, for given slugs, which arm each is in, in their order', () => {
    expect(liveLineArms(['x', 'y']).map((r) => r.slug)).toEqual(['x', 'y'])
    expect(liveLineArms(['x', 'y']).every((r) => r.arm === 'live' || r.arm === 'holdout')).toBe(true)
  })
})
