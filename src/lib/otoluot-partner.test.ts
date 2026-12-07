import { describe, expect, it } from 'vitest'
import { assertCleanTexts } from './publish-guard'
import {
  OTOLUOT, OTOLUOT_CARS, otoluotSellerRefusal, stageUsedCar, usedCarDescription, usedCarResearchProblem, usedCarTitle,
} from './otoluot-partner'
import { gpcFor } from './product-feed'
import { TAXONOMY } from './taxonomy'

const vehicles = TAXONOMY.find((c) => c.slug === 'vehicles')!
const options = (key: string) => vehicles.facets!.find((f) => f.key === key)!.options.map((o) => o.value)

describe('Ô Tô Lướt Sài Gòn — the used cars', () => {
  it('lists the 57 cars the showroom showed on 2026-12-07, each once, all priced in đồng', () => {
    expect(OTOLUOT_CARS).toHaveLength(57)
    expect(new Set(OTOLUOT_CARS.map((c) => c.key)).size).toBe(57)
    for (const c of OTOLUOT_CARS) {
      expect(c.price).toBeGreaterThanOrEqual(100_000_000)
      expect(c.price % 1_000_000).toBe(0)
      expect(c.year).toBeGreaterThanOrEqual(2010)
      expect(c.year).toBeLessThanOrEqual(2026)
    }
  })

  it('stores only values the Vehicles › Car filters define', () => {
    for (const c of OTOLUOT_CARS) {
      const a = JSON.parse(stageUsedCar(c).attributes) as Record<string, string>
      expect(options('fuel')).toContain(a.fuel)
      expect(options('bodyType')).toContain(a.bodyType)
      expect(options('color')).toContain(a.color)
      if (a.transmission) expect(options('transmission')).toContain(a.transmission)
      expect(Object.keys(a).every((k) => ['fuel', 'bodyType', 'color', 'transmission'].includes(k))).toBe(true)
    }
  })

  it('writes a sale in Vehicles › Car, used, from the storefront\'s district, with the year and kilometres in their columns', () => {
    const row = stageUsedCar(OTOLUOT_CARS.find((c) => c.key === 'hyundai-stargazer-2024-3225')!)
    expect(row).toMatchObject({
      externalId: 'otoluotsaigon:hyundai-stargazer-2024-3225', listingType: 'sell', subcategorySlug: 'car', condition: 'used',
      price: 379_000_000, currency: '₫', year: 2024, mileageKm: 45000, brandSlug: 'hyundai', model: 'Stargazer', facetTokens: null,
      district: OTOLUOT.district, city: 'Hồ Chí Minh',
    })
    expect(row.title).toBe('Used Hyundai Stargazer 2024, 45,000 km')
    expect(row.titleVi).toBe('Hyundai Stargazer 2024 cũ, đã đi 45.000 km')
  })

  it('carries what the UCP catalog maps: used, a real Brand row or none, the model without the make, a Google category', () => {
    expect(gpcFor('vehicles', 'car')).toBe('916')
    for (const c of OTOLUOT_CARS) {
      const r = stageUsedCar(c)
      expect(r.condition).toBe('used')
      expect(Number.isInteger(r.price)).toBe(true)
      expect(r.city).toBeTruthy()
      expect(r.district).toBeTruthy()
      if (c.name.startsWith('MG5')) expect([r.brandSlug, r.model]).toEqual([null, c.name])
      else {
        expect(['ford', 'hyundai', 'kia', 'mazda', 'mitsubishi', 'suzuki', 'toyota', 'vinfast']).toContain(r.brandSlug)
        expect(c.name.toLowerCase()).toBe(`${r.brandSlug === 'vinfast' ? 'vinfast' : r.brandSlug} ${r.model}`.toLowerCase())
      }
    }
  })

  it('holds the seven cars whose photos cannot be said to show them, whole', () => {
    expect(OTOLUOT_CARS.filter((c) => c.held).map((c) => c.key).sort()).toEqual([
      'hyundai-tucson-2021-8364', 'kia-carens-luxury-2024-9687', 'mazda-3-2024-7263', 'mitsubishi-xpander-cross-2023-7151',
      'toyota-veloz-2023-0613', 'toyota-veloz-top-2024-2510', 'vinfast-vf8-2023-5756',
    ])
  })

  it('files each model under one body type, and fixes the fuel the spec table gets wrong', () => {
    const byName = new Map<string, Set<string>>()
    for (const c of OTOLUOT_CARS) {
      const model = c.name.split(' ').slice(0, 2).join(' ')
      byName.set(model, (byName.get(model) ?? new Set()).add(c.body))
    }
    for (const [model, bodies] of byName) expect([model, bodies.size]).toEqual([model, 1])
    const by = (k: string) => OTOLUOT_CARS.find((c) => c.key === k)!
    expect(by('vinfast-vf8-2023-0634')).toMatchObject({ fuel: 'electric', body: 'suv-crossover' })
    expect(by('hyundai-custin-2-0t-2023-5756')).toMatchObject({ fuel: 'petrol', body: 'minivan-mpv' })
    expect(by('kia-canival-signival-2022-3085').fuel).toBe('diesel')
    expect(by('suzuki-ertiga-hybrid-2022-4288').fuel).toBe('hybrid')
    expect(by('kia-sedona-2016-9280').body).toBe('minivan-mpv')
    expect(by('toyota-wigo-2023-7212').body).toBe('hatchback')
  })

  it('names the cars as they are, not as the site files or spells them', () => {
    const names = OTOLUOT_CARS.map((c) => c.name)
    for (const bad of [/^Mazda MG5/, /^Chevrolet/, /^Toyota XL7/, /everst/i, /turneo/i, /altits/i, /preminium/i, /canival|signival/i]) {
      expect(names.filter((n) => bad.test(n))).toEqual([])
    }
    expect(names.filter((n) => n.startsWith('MG5'))).toHaveLength(4)
  })

  it('prints no odometer where the showroom gives two, and says to ask; the dropped-thousands typos take the text', () => {
    const unsure = OTOLUOT_CARS.filter((c) => c.km === null)
    expect(unsure.map((c) => c.key).sort()).toEqual([
      'kia-carens-luxury-2024-9687', 'mitsubishi-xpander-preminium-2022-9282', 'toyota-veloz-top-2024-2510', 'vinfast-limo-green-2026-1900',
    ])
    for (const c of unsure) {
      expect(c.kmNote).toBeTruthy()
      expect(usedCarTitle(c, 'en')).not.toMatch(/km/)
      expect(usedCarDescription(c, 'en')).toContain('Odometer: ask the showroom')
      expect(usedCarDescription(c, 'vi')).toContain('Số km đã đi: hỏi showroom')
    }
    expect(OTOLUOT_CARS.every((c) => c.km === null || c.km >= 1000)).toBe(true)
  })

  it('keeps the text\'s gearbox, year and seats where the spec table is the form\'s default', () => {
    const by = (k: string) => OTOLUOT_CARS.find((c) => c.key === k)!
    expect(by('mitsubishi-xpander-2021-1117').gearbox).toBe('manual')
    expect(by('toyota-avanza-2022-1542').gearbox).toBe('manual')
    expect(by('toyota-avanza-2023-2389').gearbox).toBeNull()
    expect(by('toyota-avanza-2026-5354').year).toBe(2023)
    expect(by('kia-carens-2024-9221').seats).toBe(7)
    const van = by('ford-transit-van-2019-0793')
    expect([van.gearbox, van.seats]).toEqual([null, null])
    expect(JSON.parse(stageUsedCar(van).attributes).transmission).toBeUndefined()
  })

  it('passes the publish screen: no phone, link, email or street address in any text', () => {
    for (const c of OTOLUOT_CARS) {
      const r = stageUsedCar(c)
      expect(() => assertCleanTexts([r.title, r.titleVi, r.description, r.descriptionVi])).not.toThrow()
      expect(r.description).not.toMatch(/1060|Nguyễn Ảnh Thủ|0922|otoluotsaigon\.com/)
      expect(r.descriptionVi).not.toMatch(/1060|Nguyễn Ảnh Thủ|0922|otoluotsaigon\.com/)
    }
  })

  it('says whose figures they are and when they were read, in both languages', () => {
    const c = OTOLUOT_CARS[0]
    expect(usedCarDescription(c, 'en')).toMatch(/Details as Ô Tô Lướt Sài Gòn publishes them, read 7 December 2026\.$/)
    expect(usedCarDescription(c, 'vi')).toMatch(/cập nhật 07\/12\/2026\.$/)
  })

  it('refuses a research read that moved a price, lost a car or marks it sold', () => {
    const c = OTOLUOT_CARS[0]
    const r = { key: c.key, price: c.price, url: 'https://www.otoluotsaigon.com/xe/x', availability: 'https://schema.org/InStock' }
    expect(usedCarResearchProblem(c, r)).toBeNull()
    expect(usedCarResearchProblem(c, undefined)).toMatch(/not in the research/)
    expect(usedCarResearchProblem(c, { ...r, price: c.price + 1_000_000 })).toMatch(/research says/)
    expect(usedCarResearchProblem(c, { ...r, availability: 'https://schema.org/SoldOut' })).toMatch(/SoldOut/)
  })

  it('writes only on the eno-held, official storefront', () => {
    const ok = { id: 's1', ownerId: 'u1', ownerEmail: OTOLUOT.email, officialPartner: true, trustScore: 80, location: null }
    expect(otoluotSellerRefusal(ok)).toBeNull()
    expect(otoluotSellerRefusal(null)).toMatch(/register it first/)
    expect(otoluotSellerRefusal({ ...ok, ownerId: null })).toMatch(/no owning account/)
    expect(otoluotSellerRefusal({ ...ok, ownerEmail: 'someone@example.com' })).toMatch(/owned by/)
    expect(otoluotSellerRefusal({ ...ok, officialPartner: false })).toMatch(/not an official partner/)
  })
})
