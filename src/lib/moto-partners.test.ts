import { describe, expect, it } from 'vitest'
import { validateHandle } from './handle-format'
import {
  DUNG_BIKES, EXTRA_MILE_BIKES, HIMOTO_DAY_BANDS, HIMOTO_MODELS, HIMOTO_OWN, HIMOTO_TABLES, MOTO_PARTNERS, SSC_SCOOTERS, dungDescription, dungResearchProblem, extraMileDescription, stageDungBike,
  extraMilePrice, extraMileResearchProblem, extraMileTitle, himotoDescription, himotoOwnDescription, himotoOwnTitle,
  himotoResearchProblem, himotoTitle, motoPartner, motoPartnerSellerRefusal, sscDescription, sscResearchProblem, sscTitle,
  stageExtraMileBike, stageHimotoModel, stageHimotoOwn, stageSscListing, type Fx, type HimotoResearch,
  PHUONGNAM_BIKES, PHUONGNAM_TOURS, motoRowCategory, phuongnamDescription, phuongnamTourDescription, phuongnamToursResearchProblem, stagePhuongNamTour, phuongnamResearchProblem, stagePhuongNamBike, XUANHANH_LISTINGS, stageXuanHanhListing, xuanhanhDescription, xuanhanhResearchProblem,
} from './moto-partners'
import { assertCleanTexts, isOnePhotoImport } from './publish-guard'
import { richTextGroups } from './rich-text-blocks'

const LANGS = ['en', 'vi'] as const
const FX: Fx = { vndPerUsd: 26_300, dayEn: '22 November 2026', dayVi: '22/11/2026' }
const bike = (slug: string) => EXTRA_MILE_BIKES.find((b) => b.slug === slug)!

describe('the roster', () => {
  it('every shop with a valid handle, and an eno-held email or its own pinned storefront', () => {
    expect(MOTO_PARTNERS.map((p) => p.handle)).toEqual(['theextramile', 'saigonscootercentre', 'himoto', 'dungmotorbikes', 'xetotxuanhanh', 'phuong-nam-motobike'])
    for (const p of MOTO_PARTNERS) {
      expect(validateHandle(p.handle), p.handle).toBeNull()
      // Phuong Nam Motobike signed up itself: its storefront is pinned by id, and its own email is not in this public repository.
      if (p.sellerId) expect(p.email, p.handle).toBeNull()
      else expect(p.email).toBe(`support+${p.handle}@eno.vn`)
    }
  })

  it('every Extra Mile bike is unique, priced one way or the other, and the CRF150L (no photos of its own) is not here', () => {
    expect(EXTRA_MILE_BIKES).toHaveLength(22)
    expect(new Set(EXTRA_MILE_BIKES.map((b) => b.slug)).size).toBe(EXTRA_MILE_BIKES.length)
    expect(new Set(EXTRA_MILE_BIKES.map((b) => b.name)).size).toBe(EXTRA_MILE_BIKES.length)
    expect(EXTRA_MILE_BIKES.map((b) => b.slug)).not.toContain('honda-crf150l')
    for (const b of EXTRA_MILE_BIKES) {
      expect(b.city || b.road, b.slug).toBeTruthy()
      if (b.city) {
        expect(b.city.month).toBe(b.city.firstDay * 10) // the shop's pages: a month is ten first days, on every bike
        if (b.city.table) expect(b.city.table.d2).toBe(b.city.firstDay * 2)
      }
    }
  })
})

describe('the listing text', () => {
  it.each(LANGS)('%s: no phone, link, email or street address anywhere (chat-only partners)', (lang) => {
    for (const b of EXTRA_MILE_BIKES) expect(() => assertCleanTexts([extraMileTitle(b, lang), extraMileDescription(b, FX, lang)]), b.slug).not.toThrow()
    expect(() => assertCleanTexts([sscTitle(lang), sscDescription(FX, lang)])).not.toThrow()
  })

  it.each(LANGS)('%s: a city-and-road bike reads intro, a city price TABLE, road trip, terms, source — nothing run together', (lang) => {
    const groups = richTextGroups(extraMileDescription(bike('honda-vision-v2-2019-2020'), FX, lang)).map((g) => g.kind)
    expect(groups).toEqual(['p', 'h', 'dl', 'p', 'h', 'ul', 'h', 'ul', 'p'])
  })

  it.each(LANGS)('%s: where the site\'s table disagrees with the bike page, only the page\'s three figures, still a table', (lang) => {
    const d = extraMileDescription(bike('honda-xr-150'), FX, lang)
    expect(richTextGroups(d).map((g) => g.kind)).toEqual(['p', 'h', 'dl', 'p', 'h', 'ul', 'h', 'ul', 'p'])
    expect(d).toContain(lang === 'en' ? '6,000,000 đ' : '6.000.000 đ')
    expect(d).not.toContain(lang === 'en' ? '5,700,000' : '5.700.000') // the table's month for the XR 150
  })

  it.each(LANGS)('%s: a road-trip-only bike prints its dollar table and says its đồng price is converted', (lang) => {
    const d = extraMileDescription(bike('kawasaki-versys-x-300'), FX, lang)
    expect(richTextGroups(d).map((g) => g.kind)).toEqual(['p', 'h', 'dl', 'p', 'h', 'ul', 'p'])
    // US$850 a month → 22,355,000 → nearest 10,000, the card price's own conversion.
    expect(d).toContain(lang === 'en' ? 'One month: 22,360,000 đ' : 'Một tháng: 22.360.000 đ')
    expect(d).toContain(lang === 'en' ? 'One day: 1,320,000 đ' : 'Một ngày: 1.320.000 đ')
    expect(d).toContain(lang === 'en' ? '26,300 đ' : '26.300 đ')
  })

  it.each(LANGS)('%s: an e-bike has no road-trip section (the site: "Not Available") and no fuel-tank rule', (lang) => {
    for (const slug of ['vinfast-klara-s-v1-2021-2023', 'dat-bike-quantum-s3-2024']) {
      const d = extraMileDescription(bike(slug), FX, lang)
      expect(richTextGroups(d).map((g) => g.kind)).toEqual(['p', 'h', 'dl', 'p', 'h', 'ul', 'p'])
      expect(d).not.toMatch(/tank|bình xăng/)
    }
    expect(extraMileDescription(bike('honda-vision-v2-2019-2020'), FX, lang)).toMatch(lang === 'en' ? /tank full/ : /bình xăng/)
  })

  it.each(LANGS)('%s: Saigon Scooter Centre: a three-scooter price table, then included and terms lists', (lang) => {
    const d = sscDescription(FX, lang)
    expect(richTextGroups(d).map((g) => g.kind)).toEqual(['p', 'h', 'dl', 'ul', 'h', 'ul', 'h', 'ul', 'p'])
    // In đồng, converted as the card price is (owner 2026-11-22: "vnd prices shown, use card price").
    expect(d).toContain(lang === 'en' ? 'Honda Air Blade 110cc: 260,000 đ' : 'Honda Air Blade 110cc: 260.000 đ')
    expect(d).toContain(lang === 'en' ? 'Scomadi TT125i: 1,180,000 đ' : 'Scomadi TT125i: 1.180.000 đ')
    expect(d).toContain(lang === 'en' ? 'Vintage Vespa: 1,970,000 đ' : 'Vespa cổ: 1.970.000 đ')
    expect(SSC_SCOOTERS).toHaveLength(3)
    // Its Terms page is for tours: none of it is printed.
    expect(d).not.toMatch(/950/)
  })

  it.each(LANGS)('%s: no dollar figure anywhere — every price in đồng, and the conversion said once', (lang) => {
    const texts = [...EXTRA_MILE_BIKES.map((b) => extraMileDescription(b, FX, lang)), sscDescription(FX, lang)]
    for (const d of texts) {
      expect(d).not.toMatch(/US\$|\$\s?\d|\d\s?USD/)
      expect(d.match(lang === 'en' ? /per US dollar/g : /\/USD/g)).toHaveLength(1)
    }
    // The pre-deposit, converted the same way.
    expect(extraMileDescription(bike('honda-xr-150'), FX, lang)).toContain(lang === 'en' ? 'pre-deposit of 2,630,000 đ' : 'Đặt trước 2.630.000 đ')
  })

  it.each(LANGS)('%s: the deposits the shop asked eno to say: every road trip, and a big bike in the city', (lang) => {
    const road = lang === 'en' ? ': 10,000,000 đ to 20,000,000 đ' : ': 10.000.000 đ đến 20.000.000 đ'
    const big = lang === 'en' ? 'Road-trip deposit: 10,000,000 đ to 20,000,000 đ\nCity deposit: 20,000,000 đ' : 'Cọc đi phượt: 10.000.000 đ đến 20.000.000 đ\nCọc đi trong thành phố: 20.000.000 đ'
    for (const b of EXTRA_MILE_BIKES) {
      const d = extraMileDescription(b, FX, lang)
      expect(d.split(road).length - 1, b.slug).toBe(b.road ? 1 : 0)
      expect(d.includes(big), b.slug).toBe(!b.city)
      if (b.city) expect(d, b.slug).toContain(lang === 'en' ? 'Security deposit: 4,000,000 đ' : 'Tiền cọc: 4.000.000 đ')
      expect(/December 2026|tháng 12\/2026/.test(d), b.slug).toBe(!!b.road)
    }
    expect(EXTRA_MILE_BIKES.filter((b) => b.road)).toHaveLength(20)
    expect(EXTRA_MILE_BIKES.filter((b) => !b.city).map((b) => b.slug)).toEqual(['kawasaki-versys-x-300', 'honda-cb500x'])
  })

  it('states whose prices they are and when', () => {
    for (const b of EXTRA_MILE_BIKES) {
      expect(extraMileDescription(b, FX, 'en')).toContain('as The Extra Mile publishes them, read 22 November 2026')
      expect(extraMileDescription(b, FX, 'vi')).toContain('cập nhật 22/11/2026')
    }
    expect(sscDescription(FX, 'en')).toContain('as Saigon Scooter Centre publishes them, read 22 November 2026')
  })
})

describe('the rows', () => {
  it('a city bike is priced by the month in đồng and answers both period chips; a road-only bike by the converted day', () => {
    const v = stageExtraMileBike(bike('honda-pcx-150-2019-2020'), FX)
    expect(v).toMatchObject({ externalId: 'theextramile:honda-pcx-150-2019-2020', price: 4_500_000, priceUnit: 'VND/month', subcategorySlug: 'motorbike-rental', negotiable: false, district: 'Quận 2' })
    // With the bike page's first-day price for the hub's day figures (OpenSEO audit 2026-11-26), never shown as its own row.
    expect(JSON.parse(v.attributes)).toEqual({ rentalPeriod: 'monthly', transmission: 'automatic', dayPrice: '450000' })
    expect(v.facetTokens).toContain('monthly')
    expect(v.facetTokens).toContain('daily')
    const cb = stageExtraMileBike(bike('honda-cb500x'), FX)
    expect(cb).toMatchObject({ price: 1_580_000, priceUnit: 'VND/day' }) // 60 × 26,300 = 1,578,000 → nearest 10,000
    expect(JSON.parse(cb.attributes).dayPrice).toBeUndefined() // its card price IS its day price
    expect(extraMilePrice(bike('honda-cb500x'), FX).convertedFromUsd).toBe(60)
  })

  it('the Dat Bike\'s 6,000 W reads as six thousand in Vietnamese too', () => {
    expect(extraMileDescription(bike('dat-bike-quantum-s3-2024'), FX, 'en')).toContain('Electric, 6,000 W')
    expect(extraMileDescription(bike('dat-bike-quantum-s3-2024'), FX, 'vi')).toContain('Xe điện, 6.000 W')
  })

  it('e-bikes go in the e-bike aisle', () => {
    expect(stageExtraMileBike(bike('dat-bike-quantum-s3-2024'), FX).subcategorySlug).toBe('ebike-rental')
  })

  it('Saigon Scooter Centre: one row, priced at the scooter its title names first', () => {
    const r = stageSscListing(FX)
    expect(r).toMatchObject({ externalId: 'saigonscootercentre:scooter-rental', price: 260_000, priceUnit: 'VND/day', subcategorySlug: 'motorbike-rental' })
    expect(r.title.indexOf('Air Blade')).toBeLessThan(r.title.indexOf('Scomadi'))
    expect(JSON.parse(r.attributes)).toEqual({ rentalPeriod: 'daily' })
  })
})

describe('the run\'s checks', () => {
  it('refuses a bike whose research moved on ANY printed figure, not only the card price', () => {
    // The XR 150 as researched: its city table disagrees with its page (5.7 M), so no table is printed for it.
    const xr = bike('honda-xr-150')
    const xrR = { slug: xr.slug, cityFirst: 600_000, cityMonth: 6_000_000, deposit: '4,000,000 VND', roadFirstUsd: 25,
      cityTable: { month: 5_700_000, d2: 1_140_000, d7: 2_770_000, d14: 3_980_000, waiver30: 6_908_000 }, roadTable: { d1: 24, d7: 155, d14: 273, d30: 450, oneWayExtra: 70 } }
    expect(extraMileResearchProblem(xr, xrR)).toBeNull()
    expect(extraMileResearchProblem(xr, { ...xrR, cityMonth: 6_500_000 })).toMatch(/a month/)
    expect(extraMileResearchProblem(xr, { ...xrR, cityFirst: 650_000 })).toMatch(/first day/)
    expect(extraMileResearchProblem(xr, { ...xrR, deposit: '5,000,000 VND' })).toMatch(/deposit/)
    expect(extraMileResearchProblem(xr, { ...xrR, roadFirstUsd: 27 })).toMatch(/road-trip day/)
    // …and a table that now AGREES with the page is a change too: the module would print the wrong (no) table.
    expect(extraMileResearchProblem(xr, { ...xrR, cityTable: { ...xrR.cityTable, month: 6_000_000 } })).toMatch(/city table/)
    // A printed table row that moved.
    const v = bike('honda-vision-v2-2019-2020')
    const vR = { slug: v.slug, cityFirst: 280_000, cityMonth: 2_800_000, deposit: '4,000,000 VND', roadFirstUsd: 14,
      cityTable: { month: 2_800_000, d2: 560_000, d7: 1_360_000, d14: 1_960_000, waiver30: 3_394_000 }, roadTable: { d1: 13, d7: 85, d14: 156, d30: 280, oneWayExtra: 70 } }
    expect(extraMileResearchProblem(v, vR)).toBeNull()
    expect(extraMileResearchProblem(v, { ...vR, cityTable: { ...vR.cityTable, d7: 1_400_000 } })).toMatch(/city table/)
    const cb = bike('honda-cb500x')
    const cbR = { slug: cb.slug, cityFirst: null, cityMonth: null, deposit: 'NA', roadFirstUsd: 60, cityTable: null, roadTable: { d1: 60, d7: 399, d14: 721, d30: 1150, oneWayExtra: 70 } }
    expect(extraMileResearchProblem(cb, cbR)).toBeNull()
    expect(extraMileResearchProblem(cb, { ...cbR, roadTable: { ...cbR.roadTable, d30: 1200 } })).toMatch(/road-trip table/)
    expect(extraMileResearchProblem(cb, { ...cbR, roadTable: { ...cbR.roadTable, oneWayExtra: 80 } })).toMatch(/one-way/)
    expect(extraMileResearchProblem(xr, undefined)).toMatch(/not in the research/)
    expect(sscResearchProblem([{ key: 'airblade', perDayUsd: 10 }, { key: 'scomadi', perDayUsd: 45 }, { key: 'vespa', perDayUsd: 75 }])).toBeNull()
    expect(sscResearchProblem([{ key: 'airblade', perDayUsd: 12 }, { key: 'scomadi', perDayUsd: 45 }, { key: 'vespa', perDayUsd: 75 }])).toMatch(/airblade/)
  })

  it('writes only onto the right owned, official storefront', () => {
    const p = motoPartner('theextramile')!
    const ok = { id: 's1', ownerId: 'u1', ownerEmail: 'support+theextramile@eno.vn', officialPartner: true, trustScore: 50, location: null }
    expect(motoPartnerSellerRefusal(p, ok)).toBeNull()
    expect(motoPartnerSellerRefusal(p, null)).toMatch(/register it first/)
    expect(motoPartnerSellerRefusal(p, { ...ok, ownerId: null })).toMatch(/no owning account/)
    expect(motoPartnerSellerRefusal(p, { ...ok, ownerEmail: 'someone@else.vn' })).toMatch(/owned by/)
    expect(motoPartnerSellerRefusal(p, { ...ok, officialPartner: false })).toMatch(/not an official partner/)
  })
})

// ── HIMOTO (Hà Nội, owner 2026-11-30) ─────────────────────────────────────────────────────────────────────────────────────

/** The research file as parse.py writes it from HIMOTO's own price page (2026-11-30), built here from the module's tables. */
function himotoResearch(): HimotoResearch {
  return {
    tables: { ...JSON.parse(JSON.stringify(HIMOTO_TABLES)), 'Xe tay côn': [] },
    models: HIMOTO_MODELS.map((m) => ({ name: m.name, from: HIMOTO_TABLES[m.table][0].perDay[0], to: Math.max(...HIMOTO_TABLES[m.table].map((b) => b.perDay[0])) })),
    ownership: { wave: [40_000, 70_000], vision: [70_000, 100_000], electric: [50_000, 70_000], months: [6, 9, 12, 18, 24], depositFrom: 2_000_000 },
  }
}

describe('HIMOTO', () => {
  it('lives in Hà Nội, at its Old Quarter shop; its storefront carries the head office', () => {
    const p = motoPartner('himoto')!
    expect(p).toMatchObject({ city: 'Hà Nội', district: 'Hoàn Kiếm', email: 'support+himoto@eno.vn' })
    expect(p.address).toMatch(/An Sinh.*Hà Nội$/)
    // Only Phuong Nam Motobike is in Hà Nội with it.
    expect(MOTO_PARTNERS.filter((x) => x.handle !== 'himoto' && x.handle !== 'phuong-nam-motobike').every((x) => x.city === 'Hồ Chí Minh')).toBe(true)
  })

  it('the price page\'s six models, each with three or more year bands of six day-length prices that fall as the rental grows', () => {
    expect(HIMOTO_MODELS.map((m) => m.name)).toEqual(['Honda Wave Alpha', 'Honda Vision', 'Honda Air Blade', 'VinFast Evo 200 Lite', 'VinFast Evo Grand', 'VinFast Feliz 2025'])
    expect(HIMOTO_DAY_BANDS).toHaveLength(6)
    for (const bands of Object.values(HIMOTO_TABLES)) {
      for (const b of bands) for (let i = 1; i < 6; i++) expect(b.perDay[i], b.years).toBeLessThan(b.perDay[i - 1])
      // A newer band never costs less.
      for (let j = 1; j < bands.length; j++) expect(bands[j].perDay[0]).toBeGreaterThan(bands[j - 1].perDay[0])
    }
    // Only the Evo 200 Lite needs no licence (the shop's FAQ).
    expect(HIMOTO_MODELS.filter((m) => m.noLicence).map((m) => m.slug)).toEqual(['vinfast-evo-200-lite'])
  })

  it('the research check: the page\'s own figures pass; any moved price, a missing model or a changed rent-to-own figure stops the run', () => {
    expect(himotoResearchProblem(himotoResearch())).toBeNull()
    const moved = himotoResearch(); moved.tables!['Xe số'][0].perDay[0] = 135_000
    expect(himotoResearchProblem(moved)).toMatch(/"Xe số" table/)
    const deposit = himotoResearch(); deposit.tables!['Xe tay ga'][3].deposit = 2_000_000
    expect(himotoResearchProblem(deposit)).toMatch(/"Xe tay ga" table/)
    const gone = himotoResearch(); gone.models = gone.models!.filter((m) => m.name !== 'Honda Vision')
    expect(himotoResearchProblem(gone)).toMatch(/lists 5 models/)
    const range = himotoResearch(); range.models![1].to = 250_000
    expect(himotoResearchProblem(range)).toMatch(/Honda Vision is 160000–250000/)
    const own = himotoResearch(); own.ownership!.wave = [45_000, 70_000]
    expect(himotoResearchProblem(own)).toMatch(/rent-to-own/)
    expect(himotoResearchProblem(undefined)).toMatch(/no tables/)
  })

  it('each model is priced at its cheapest day (oldest band, 1–4 days) — the shop\'s own "from" — by the day, monthly too in the facets', () => {
    const rows = HIMOTO_MODELS.map(stageHimotoModel)
    expect(rows.map((r) => [r.externalId, r.price])).toEqual([
      ['himoto:honda-wave-alpha', 130_000], ['himoto:honda-vision', 160_000], ['himoto:honda-air-blade', 160_000],
      ['himoto:vinfast-evo-200-lite', 200_000], ['himoto:vinfast-evo-grand', 200_000], ['himoto:vinfast-feliz-2025', 200_000],
    ])
    for (const r of rows) {
      expect(r).toMatchObject({ priceUnit: 'VND/day', currency: '₫', city: 'Hà Nội', district: 'Hoàn Kiếm', location: 'Hoàn Kiếm, Hà Nội', listingType: 'rent' })
      expect(r.facetTokens).toBe('|rentalPeriod:daily|rentalPeriod:monthly|')
    }
    expect(rows.filter((r) => r.subcategorySlug === 'ebike-rental').map((r) => r.externalId)).toEqual(['himoto:vinfast-evo-200-lite', 'himoto:vinfast-evo-grand', 'himoto:vinfast-feliz-2025'])
    expect(JSON.parse(rows[0].attributes)).toEqual({ rentalPeriod: 'daily', transmission: 'manual' })
    // Rent-to-own by the MONTH (the cheapest day × 30), so it never sorts among the daily rentals; its day price kept.
    const own = stageHimotoOwn()
    expect(own).toMatchObject({ externalId: 'himoto:rent-to-own', price: 1_200_000, priceUnit: 'VND/month', subcategorySlug: 'motorbike-rental', facetTokens: '|rentalPeriod:monthly|' })
    expect(JSON.parse(own.attributes)).toEqual({ rentalPeriod: 'monthly', dayPrice: '40000' })
    expect(own.price).toBeGreaterThan(Math.max(...rows.map((r) => r.price)))
  })

  it.each(LANGS)('%s: clean (no phone, link, email or street address), the whole table as a spec list, and every figure the table holds', (lang) => {
    for (const m of HIMOTO_MODELS) {
      const d = himotoDescription(m, lang)
      expect(() => assertCleanTexts([himotoTitle(m, lang), d]), m.slug).not.toThrow()
      const dl = richTextGroups(d).filter((g) => g.kind === 'dl')
      // Model years, six lengths, deposit, late fee: nine rows in one table.
      expect(dl.map((g) => (g as { rows: unknown[] }).rows.length), m.slug).toEqual([9])
      for (const b of HIMOTO_TABLES[m.table]) expect(d).toContain(b.years)
      expect(d).not.toMatch(/0886|0855|himoto\.com\.vn|Hàng Bút|BT1-01/)
      // The unit once, at the end of each table row, as the site's other prices print it.
      expect(d).toMatch(lang === 'en' ? /From 1 to 4 days: [\d,]+(?: \/ [\d,]+)* \/ [\d,]+ đ\n/ : /Thuê 1-4 ngày: [\d.]+(?: \/ [\d.]+)* \/ [\d.]+ đ\n/)
    }
    expect(() => assertCleanTexts([himotoOwnTitle(lang), himotoOwnDescription(lang)])).not.toThrow()
  })

  it('vi: "hóa đơn VAT" is never written (it folds to a banned term); the VAT invoice is named in full', () => {
    for (const m of HIMOTO_MODELS) {
      const vi = himotoDescription(m, 'vi')
      expect(vi).not.toMatch(/hóa đơn VAT/i)
      expect(vi).toContain('hóa đơn giá trị gia tăng')
    }
  })

  it('per kind: the licence line, the e-scooter perks, the sport surcharge on the scooters only, the 3-day swap on the Wave only', () => {
    const en = (slug: string) => himotoDescription(HIMOTO_MODELS.find((m) => m.slug === slug)!, 'en')
    expect(en('vinfast-evo-200-lite')).toMatch(/No driving licence needed for this one: riders from 16/)
    expect(en('vinfast-evo-grand')).toMatch(/Bring a driving licence/)
    expect(en('vinfast-feliz-2025')).toMatch(/Free charging 5 times a month/)
    expect(en('honda-vision')).not.toMatch(/Free charging/)
    expect(en('honda-vision')).toMatch(/Sport versions cost 20,000 đ a day more/)
    expect(en('honda-wave-alpha')).not.toMatch(/Sport versions/)
    expect(en('honda-wave-alpha')).toMatch(/Swap it within 3 days/)
    expect(en('honda-air-blade')).not.toMatch(/Swap it within 3 days/)
  })

  it('rent-to-own: the FAQ\'s day prices, the plan lengths and the deposit rules, nothing about credit checks', () => {
    const t = himotoOwnDescription('en')
    expect(t).toContain('6, 9, 12, 18 or 24 months')
    expect(t).toContain('Honda Wave: 40,000 đ to 70,000 đ')
    expect(t).toContain('From 2,000,000 đ')
    expect(t).toContain('comes to 1,200,000 đ for 30 days, the price on this listing')
    expect(himotoOwnDescription('vi')).toContain('1.200.000 đ cho 30 ngày')
    expect(HIMOTO_OWN.slug).toBe('rent-to-own')
    expect(`${t} ${himotoOwnDescription('vi')}`).not.toMatch(/CIC|nợ xấu|nậu xớ|credit/i)
  })
})

// ── DUNG MOTORBIKES (owner 2026-12-25) ────────────────────────────────────────────────────────────────────────────────────

describe('Dung Motorbikes', () => {
  const research = () => ({ bikes: DUNG_BIKES.flatMap((b) => (b.pages ?? [b.slug]).map((slug) => ({ slug, dayUsd: b.dayUsd, monthUsd: b.monthUsd, monthTravel: !!b.monthTravel }))) })

  it('seventeen listings, cheapest first; every row may be edited with one photo, no other shop\'s may', () => {
    expect(DUNG_BIKES).toHaveLength(17)
    expect(DUNG_BIKES.map((b) => b.dayUsd)).toEqual([...DUNG_BIKES.map((b) => b.dayUsd)].sort((a, b) => a - b))
    for (const b of DUNG_BIKES) expect(isOnePhotoImport(stageDungBike(b, FX).externalId), b.slug).toBe(true)
    expect(isOnePhotoImport('theextramile:honda-xr-150')).toBe(false)
  })

  it('a moved price stops the run, on every page a grouped listing stands for', () => {
    expect(dungResearchProblem(research())).toBeNull()
    const moved = research(); moved.bikes.find((b) => b.slug === 'honda-blade-110cc')!.dayUsd = 7
    expect(dungResearchProblem(moved)).toMatch(/7 USD a day .* honda-blade-110cc/)
    const label = research(); label.bikes.find((b) => b.slug === 'honda-vario-150cc')!.monthTravel = false
    expect(dungResearchProblem(label)).toMatch(/not a travel rate/)
    expect(dungResearchProblem({ bikes: [] })).toMatch(/not in the research file/)
  })

  it('is priced by the day in đồng, in District 4; the month stays in the text', () => {
    const w = stageDungBike(DUNG_BIKES[0], FX)
    expect(w).toMatchObject({ externalId: 'dungmotorbikes:honda-wave-110cc-2023', price: 160_000, priceUnit: 'VND/day', district: 'Quận 4', subcategorySlug: 'motorbike-rental' })
    expect(w.facetTokens).toContain('monthly')
    // Most pages print the month as a travel rate: the text keeps that label.
    expect(w.description).toMatch(/One month: 3,950,000 đ, the shop's rate for travelling/)
    expect(dungDescription(DUNG_BIKES.find((b) => b.slug === 'honda-cb300r-2')!, FX, 'en')).toMatch(/One month: [\d,]+ đ\.\n/)
    const kymco = stageDungBike(DUNG_BIKES.find((b) => b.cc === 50)!, FX)
    expect(kymco.facetTokens).not.toContain('monthly')
    expect(kymco.description).not.toMatch(/One month/)
  })

  it.each(LANGS)('%s: clean text, no dollars, no contact details, nothing about leaving a passport', (lang) => {
    for (const b of DUNG_BIKES) {
      const r = stageDungBike(b, FX)
      const d = dungDescription(b, FX, lang)
      expect(() => assertCleanTexts([lang === 'en' ? r.title : r.titleVi, d]), b.slug).not.toThrow()
      expect(richTextGroups(d).map((g) => g.kind), b.slug).toEqual(['p', 'h', 'ul', 'h', 'ul', 'h', 'ul', 'p'])
      expect(d).not.toMatch(/US\$|\$\s?\d|passport|hộ chiếu|PayPal|Nguyễn Hữu Hào|dungmotorbikes\.com|0903/i)
      if (lang === 'vi') expect(d).not.toMatch(/ or /)
    }
  })

  it('the licence follows the engine: A1 to 125 cc, A above it', () => {
    const en = (slug: string) => dungDescription(DUNG_BIKES.find((b) => b.slug === slug)!, FX, 'en')
    expect(en('honda-pcx-125cc-automatic')).toMatch(/class A1/)
    // The shop's page says 135cc; Yamaha built the Nouvo SX with a 125 cc engine (global.yamaha-motor.com/news/2014/1028/nouvo-sx.html).
    expect(en('yamaha-nouvo-5-sx-135cc-fi')).toMatch(/class A1/)
    expect(en('honda-winner-150cc-2020-model')).toMatch(/class A \(formerly A2\)/)
    expect(en('white-black-kymco-candy-50cc-scooter-2023-2026')).toMatch(/without a driving licence/)
  })
})

// ── XE TỐT XUÂN HẠNH (owner 2026-12-29) ───────────────────────────────────────────────────────────────────────────────────

describe('Xe Tốt Xuân Hạnh', () => {
  const research = () => ({ models: XUANHANH_LISTINGS.flatMap((l) => l.models.map(({ page, day, days3, monthDay, deposit }) => ({ page, day, days3, monthDay, deposit }))) })

  it('all 17 models of its site in 11 listings, cheapest first, inside a listing too', () => {
    expect(XUANHANH_LISTINGS).toHaveLength(11)
    expect(new Set(research().models.map((m) => m.page)).size).toBe(17)
    const cards = XUANHANH_LISTINGS.map((l) => l.models[0].day)
    expect(cards).toEqual([...cards].sort((a, b) => a - b))
    for (const l of XUANHANH_LISTINGS) expect(l.models[0].day, l.slug).toBe(Math.min(...l.models.map((m) => m.day)))
  })

  it('a moved figure, a missing page or a new page stops the run', () => {
    expect(xuanhanhResearchProblem(research())).toBeNull()
    const moved = research(); moved.models.find((m) => m.page === 'honda-lead-rental')!.deposit = 2_000_000
    expect(xuanhanhResearchProblem(moved)).toMatch(/honda-lead-rental deposit/)
    expect(xuanhanhResearchProblem({ models: [] })).toMatch(/not in the research file/)
    const extra = research(); extra.models.push({ ...extra.models[0], page: 'honda-pcx-rental' })
    expect(xuanhanhResearchProblem(extra)).toMatch(/honda-pcx-rental is in the research and in no listing/)
  })

  it('is priced by the day in đồng, in Phú Nhuận, and held to three photos like any rental', () => {
    const w = stageXuanHanhListing(XUANHANH_LISTINGS[0])
    expect(w).toMatchObject({ externalId: 'xetotxuanhanh:honda-wave', price: 100_000, priceUnit: 'VND/day', district: 'Phú Nhuận', subcategorySlug: 'motorbike-rental' })
    expect(isOnePhotoImport(w.externalId)).toBe(false)
    const v = stageXuanHanhListing(XUANHANH_LISTINGS.find((l) => l.slug === 'vespa-liberty-sh-mode')!)
    expect(v.title).toBe('Vespa Primavera, Piaggio Liberty or Honda SH Mode scooter rental')
    expect(v.titleVi).toBe('Cho thuê xe máy Vespa Primavera, Piaggio Liberty hoặc Honda SH Mode')
    expect(stageXuanHanhListing(XUANHANH_LISTINGS.find((l) => l.slug === 'yamaha-nouvo')!).title).toBe('Yamaha Nouvo 4, 5 or 6 scooter rental')
    expect(stageXuanHanhListing(XUANHANH_LISTINGS.find((l) => l.slug === 'honda-vision-lead')!).titleVi).toBe('Cho thuê xe máy Honda Vision hoặc Lead 125')
    expect(v.description).toMatch(/# Honda SH Mode price\n- One or two days: 350,000 đ a day\./)
  })

  it.each(LANGS)('%s: clean text, no contact details, says to ask which document is kept', (lang) => {
    for (const l of XUANHANH_LISTINGS) {
      const r = stageXuanHanhListing(l)
      const d = xuanhanhDescription(l, lang)
      expect(() => assertCleanTexts([lang === 'en' ? r.title : r.titleVi, d]), l.slug).not.toThrow()
      expect(richTextGroups(d).map((g) => g.kind), l.slug).toEqual(['p', ...l.models.flatMap(() => ['h', 'ul']), 'h', 'ul', 'h', 'ul', 'p'])
      expect(d).not.toMatch(/0908|chothuexemaysaigon|Nguyễn Văn Trỗi|passport|hộ chiếu/i)
      expect(d).toMatch(lang === 'en' ? /Ask which document the shop keeps/ : /giữ giấy tờ nào/)
      if (lang === 'vi') expect(`${r.titleVi} ${d}`).not.toMatch(/ or /)
    }
  })

  it('the licence follows the engine, and says how to tell where the site gives no size', () => {
    const en = (slug: string) => xuanhanhDescription(XUANHANH_LISTINGS.find((l) => l.slug === slug)!, 'en')
    expect(en('honda-wave')).toMatch(/class A1/)
    expect(en('honda-sh-150i')).toMatch(/class A \(formerly A2\)/)
    expect(en('candy-50')).toMatch(/without a driving licence/)
    expect(en('honda-vario')).toMatch(/class A1 up to 125 cc, class A \(formerly A2\) above it/)
  })
})

// ── PHUONG NAM MOTOBIKE (owner 2026-12-29) ────────────────────────────────────────────────────────────────────────────────

describe('Phuong Nam Motobike', () => {
  const bike = (slug: string) => PHUONGNAM_BIKES.find((b) => b.slug === slug)!
  const research = () => ({ bikes: PHUONGNAM_BIKES.map((b) => ({
    slug: b.slug, head: [b.day], day: b.dayLow ? [b.dayLow] : [], week: b.week ? [b.week] : [], monthDay: b.monthDay ? [b.monthDay] : [], monthTotal: b.month ? [b.month] : [],
    deposit: b.deposit ? [b.deposit] : [], south: b.oneWay ? [b.oneWay[0]] : [], danang: b.oneWay ? [b.oneWay[1]] : [], hagiang: b.oneWay ? [b.oneWay[2]] : [], kit: b.kit ?? null as string | null,
  })) })

  it('one listing a bike, cheapest first, each may carry one photo', () => {
    expect(PHUONGNAM_BIKES).toHaveLength(25)
    expect(PHUONGNAM_BIKES.map((b) => b.day)).toEqual([...PHUONGNAM_BIKES.map((b) => b.day)].sort((a, b) => a - b))
    for (const b of PHUONGNAM_BIKES) {
      expect(isOnePhotoImport(stagePhuongNamBike(b, FX).externalId), b.slug).toBe(true)
      if (b.dayLow) { expect(b.dayLow, b.slug).toBeLessThan(b.day); expect(b.week ?? b.monthDay, b.slug).toBeUndefined() }
    }
  })

  it('a moved price stops the run, and so does a page that starts to show two', () => {
    expect(phuongnamResearchProblem(research())).toBeNull()
    const moved = research(); moved.bikes.find((b) => b.slug === 'honda-nx500')!.head = [65]
    expect(phuongnamResearchProblem(moved)).toMatch(/honda-nx500 .* 65 USD a day/)
    const two = research(); two.bikes.find((b) => b.slug === 'honda-nx500')!.deposit = [1500, 2000]
    expect(phuongnamResearchProblem(two)).toMatch(/honda-nx500 deposit/)
    expect(phuongnamResearchProblem({ bikes: [] })).toMatch(/not in the research file/)
  })

  it('two prices on a page: the card takes the higher, the text names both', () => {
    const v = stagePhuongNamBike(bike('honda-cb150x'), FX)
    expect(v).toMatchObject({ externalId: 'phuong-nam-motobike:honda-cb150x', city: 'Hà Nội', district: 'Hoàn Kiếm', priceUnit: 'VND/day' })
    expect(v.price).toBe(stagePhuongNamBike(bike('yamaha-wr155r-mode-2023'), FX).price) // 35 USD, not the table's 29
    expect(v.description).toMatch(/The shop's page also shows [\d,]+ đ a day/)
    expect(v.description).not.toMatch(/By the (week|month)/)
  })

  it.each(LANGS)('%s: clean text, no dollars, no contact details', (lang) => {
    for (const b of PHUONGNAM_BIKES) {
      const r = stagePhuongNamBike(b, FX)
      const d = phuongnamDescription(b, FX, lang)
      expect(() => assertCleanTexts([lang === 'en' ? r.title : r.titleVi, d]), b.slug).not.toThrow()
      expect(richTextGroups(d).map((g) => g.kind), b.slug).toEqual(['p', 'h', 'ul', ...(b.kit || b.oneWay ? ['h', 'ul'] : []), 'h', 'ul', 'p'])
      expect(d).not.toMatch(/US\$|\$\s?\d|passport|hộ chiếu|Hàng Gà|phuongnammotobike\.com|0984|0936/i)
    }
  })

  it('ten tours under Travel › Tours, each at what ONE person pays where the page says it', () => {
    expect(PHUONGNAM_TOURS).toHaveLength(10)
    const t = (slug: string) => PHUONGNAM_TOURS.find((x) => x.slug === slug)!
    const day = stagePhuongNamTour(t('1-day-hanoi-city-tour-traditional-village'), FX)
    expect(day).toMatchObject({ listingType: 'sell', subcategorySlug: 'tours', priceUnit: 'VND', externalId: 'phuong-nam-motobike:tour-1-day-hanoi-city-tour-traditional-village' })
    expect(day.price).toBeGreaterThan(stagePhuongNamTour(t('ha-noi-pg-1-motobike'), FX).price) // 135, not the page's "from 75"
    expect(day.facetTokens).toContain('day-trip')
    expect(motoRowCategory(day)).toBe('tickets-travel')
    expect(motoRowCategory(stagePhuongNamBike(PHUONGNAM_BIKES[0], FX))).toBe('rentals')
    expect(day.description).toMatch(/Group of 11 to 16: [\d,]+ đ each/)
    // "US$ 20" for 7 to 10 people is a slip on the page: that line is left out.
    expect(phuongnamTourDescription(t('motorbike-adventure-tour-mai-chau-2-day-1-night'), FX, 'en')).not.toMatch(/Group of 7 to 10/)
  })

  it('a tour whose page prices moved stops the run', () => {
    const tours = () => PHUONGNAM_TOURS.map((t) => ({ slug: t.slug, head: t.price.kind === 'headline' ? t.price.usd : 1, tiers: t.price.kind === 'group' ? t.price.tiers.map((x) => [...x]) : [], byBike: t.price.kind === 'bike' ? [...t.price.usd] : [] }))
    expect(phuongnamToursResearchProblem({ tours: tours() })).toBeNull()
    const moved = tours(); moved.find((x) => x.slug === 'ha-noi-city-tour')!.head = 60
    expect(phuongnamToursResearchProblem({ tours: moved })).toMatch(/ha-noi-city-tour/)
    expect(phuongnamToursResearchProblem({ tours: [] })).toMatch(/not in the research file/)
  })

  it.each(LANGS)('%s: tour texts are clean, with no dollars and no contact details', (lang) => {
    for (const t of PHUONGNAM_TOURS) {
      const r = stagePhuongNamTour(t, FX)
      const d = phuongnamTourDescription(t, FX, lang)
      expect(() => assertCleanTexts([lang === 'en' ? r.title : r.titleVi, d]), t.slug).not.toThrow()
      expect(richTextGroups(d).map((g) => g.kind), t.slug).toEqual(['p', 'h', 'ul', 'h', 'ul', ...(t.included ? ['h', 'ul'] : []), 'h', 'ul', 'p'])
      expect(d).not.toMatch(/US\$|\$\s?\d|visa|passport|hộ chiếu|Hàng Gà|phuongnammotobike\.com|Gia Hung/i)
    }
  })

  it('is written only on the shop\'s own storefront, whoever holds the handle', () => {
    const p = MOTO_PARTNERS.find((x) => x.handle === 'phuong-nam-motobike')!
    const own = { id: p.sellerId!, ownerId: 'o', ownerEmail: 'someone@example.com', officialPartner: true, trustScore: 65, location: null }
    expect(motoPartnerSellerRefusal(p, own)).toBeNull()
    expect(motoPartnerSellerRefusal(p, { ...own, id: 'another' })).toMatch(/belongs to another storefront/)
    expect(motoPartnerSellerRefusal(p, { ...own, officialPartner: false })).toMatch(/not an official partner/)
  })
})
