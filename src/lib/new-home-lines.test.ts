import { describe, expect, it } from 'vitest'
import { guidePromo } from './guides/promo'
import { SHELVES_OF_KIND, brandOfLine, lineOfModel, newAppleLine, shopCarriesLine } from './new-apple'
import { NEW_APPLE_VI_LETTER, newAppleText, plausibleNewPrice } from './new-apple-text'
import { HEADPHONE_LINES, TV_LINES, screenCm, tvFacts } from './new-home-lines'

const shop = { name: 'CellphoneS' }

describe('the TV and headphone list', () => {
  it.each([
    ['Smart Tivi Samsung Neo QLED 4K 55 inch 2026 (55QN70H)', '55QN70H', 'tv'],
    ['Google Tivi Sony 4K 55 inch (K-55S30)', 'K-55S30', 'tv'],
    ['Google tivi TCL QD-Mini Led 4K 55 inch 2026 (55A400 Pro)', '55A400 Pro', 'tv'],
    ['Smart tivi LG OLED 4K 55 inch 2026 (OLED55B6PSA)', 'OLED55B6PSA', 'tv'],
    ['Tai nghe Bluetooth chụp tai Sony WH-1000XM5', 'WH-1000XM5', 'headphones'],
    ['Tai nghe Sony không dây chống ồn WF-1000XM6', 'WF-1000XM6', 'headphones'],
    ['Tai nghe Bluetooth True Wireless Sony Linkbuds Open (WF-L910)', 'LinkBuds Open', 'headphones'],
    ['Tai nghe Bluetooth chụp tai Marshall Milton A.N.C', 'Milton ANC', 'headphones'],
    ['Tai nghe Bluetooth True Wireless Bose Quietcomfort Ultra Earbuds 2', 'QuietComfort Ultra Earbuds 2', 'headphones'],
    ['Tai nghe Bluetooth chụp tai Bose QuietComfort Ultra', 'QuietComfort Ultra', 'headphones'],
  ])('%s → %s', (name, model, kind) => expect(newAppleLine(name)).toEqual({ model, kind }))

  it.each([
    'Smart Tivi LG QNED 4K 75 inch 2025 (75QNED80ASA)', // not on the list
    'Smart Tivi Samsung Neo QLED 4K 55 inch 2026 (55QN70H) - Cũ',
    'Khung treo cho Smart Tivi Samsung 55 inch (55QN70H)',
    'Remote tivi Sony (K-55S30)',
    'Ốp bảo vệ tai nghe Sony WF-1000XM5',
    'Đệm tai nghe Sony WH-1000XM5',
    'Tai nghe Bluetooth chụp tai Sony WH-1000XM5 cũ đẹp',
    'Tai nghe Bluetooth chụp tai Sony WH-1000XM5 trầy xước',
    'Tai nghe Bluetooth chụp tai Sony WH-1000XM4C',
    'Tai nghe Bluetooth chụp tai Bose QuietComfort Ultra Gen 2',
    'Tai nghe Bluetooth chụp tai Bose QuietComfort Ultra (Gen 2)',
    'Tai nghe Bluetooth chụp tai Bose QuietComfort Ultra (2nd Gen)',
    'Tai nghe Bluetooth True Wireless Sony WF-1000XM5 (Tai trái)',
    'Smart Tivi Samsung QLED 55 inch 2025 (55Q6FA)', // no 4K stated
    'Smart Tivi Samsung QLED 4K 2025 (55Q6FA)', // no size stated
  ])('refuses %s', (name) => expect(newAppleLine(name)).toBeNull())

  it('every model is named once, has a brand and a line, and comes from CellphoneS alone', () => {
    const all = [...TV_LINES, ...HEADPHONE_LINES]
    expect(new Set(all.map((l) => l.model)).size).toBe(all.length)
    for (const l of all) {
      const line = lineOfModel(l.model)!
      expect(brandOfLine(line)).toBe(l.brand)
      expect(SHELVES_OF_KIND[line.kind]).toHaveLength(1)
      expect(shopCarriesLine('cellphones_cps', line)).toBe(true)
      expect(shopCarriesLine('hoanghamobile', line)).toBe(false)
      expect(plausibleNewPrice(line, l.from)).toBe(true)
      expect(plausibleNewPrice(line, l.from * 3)).toBe(false)
    }
  })
})

describe('their words', () => {
  it('a TV: an English title the guides’ shelf reads as a TV, and the picture’s size', () => {
    const name = 'Google tivi TCL QD-Mini Led 4K 55 inch 2026 (55A400 Pro)'
    const t = newAppleText.describe({ name, line: newAppleLine(name)!, shop })
    expect(t.title).toBe('TCL 55-inch QD-Mini LED 4K Google TV 2026 (55A400 Pro)')
    expect(t.title).toContain(' TV')
    expect(t.description).toContain('122 cm wide and 68 cm high')
    expect(t.titleVi).toBe(name)
  })
  it('headphones: the type, once', () => {
    const of = (name: string) => newAppleText.describe({ name, line: newAppleLine(name)!, shop })
    expect(of('Tai nghe Bluetooth chụp tai Marshall Major 5').title).toBe('Marshall Major 5 headphones')
    expect(of('Tai nghe thể thao Bose Ultra Open Earbuds').title).toBe('Bose Ultra Open Earbuds')
  })
  it('both: long enough to be indexed, English without Vietnamese, no price', () => {
    for (const name of ['Smart tivi Samsung khung tranh 4K 55 inch 2026 (55LS03H)', 'Tai nghe chụp tai Sony WH-CH530']) {
      const t = newAppleText.describe({ name, line: newAppleLine(name)!, shop })
      expect(NEW_APPLE_VI_LETTER.test(t.title + t.description)).toBe(false)
      expect(t.description.length).toBeGreaterThanOrEqual(200)
      expect(t.descriptionVi.length).toBeGreaterThanOrEqual(200)
      expect(t.description + t.descriptionVi).not.toMatch(/\d{1,3}(?:[.,]\d{3}){2}/)
    }
  })
  it('reads the panel from the name, never from the code', () => {
    expect(tvFacts('Smart Tivi Samsung 4K 55 inch (55QLED1)')?.panel).toBe('4K')
    expect(tvFacts('Smart Tivi Samsung Neo QLED 4K 55 inch 2026 (55QN70H)')).toEqual({ inches: 55, panel: 'Neo QLED 4K', year: '2026', os: 'Smart TV' })
    expect(tvFacts('Smart Tivi Samsung')).toBeNull()
  })
  it('a 65-inch 16:9 picture is 144 × 81 cm', () => expect(screenCm(65)).toEqual({ w: 144, h: 81 }))
})

it('a TV guide’s shelf opens on the brand or the size it is about', () => {
  expect(guidePromo('tcl-55-inch-tv-vietnam')?.picks?.[0]).toEqual({ brand: 'tcl' })
  expect(guidePromo('mua-tivi-4k-55-inch')?.picks?.[0]).toEqual({ word: '55-inch' })
  expect(guidePromo('42-inch-tv-dimensions')?.picks?.[0]).toEqual({ word: '43-inch' })
})
