import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { fillTemplate } from './i18n/placeholders'
import { rentCheckData, type RentCheckData } from './rent-check'
import { computeRentIndex } from './rent-index'
import {
  EMPTY_JOURNEY, adjacentKinds, confirmedBudget, decideJourney, filtersKind, freshCutoffs, hasJourneyKeys, homesHref, districtPageHref, isFreshStock,
  journeyQuery, journeySearch, parseJourney, rentCheckHref, rentCheckRobots, NEARBY_DISTRICTS, type JourneyState, type StockProbe,
} from './rental-journey'
import { META } from '../app/[lang]/hcmc-rent-check/copy'
import { rentToolMetadata } from '../components/marketplace/rent-tool-page'

// A printed cell for District 1 / 1BR (n=12) and none for District 7 (n=3): the index's own floor decides what exists.
const data: RentCheckData = {
  asOf: '2026-12-10T00:00:00Z',
  districts: [
    { slug: 'd1', en: 'District 1', vi: 'Quận 1', cells: { br1: { low: 9_000_000, median: 12_000_000, high: 15_000_000, n: 12 }, apartment: { low: 9_000_000, median: 13_000_000, high: 18_000_000, n: 30 } } },
    { slug: 'd7', en: 'District 7', vi: 'Quận 7', cells: { apartment: { low: 8_000_000, median: 11_000_000, high: 14_000_000, n: 20 } } },
  ],
}
const slugs = data.districts.map((d) => d.slug)
const probe = (over: Partial<StockProbe> = {}): StockProbe => ({ exact: 0, cheapest: null, unknownBedrooms: 0, nearby: [], adjacent: [], ...over })

describe('journey URL: the explorer\'s own filters, validated', () => {
  it('round-trips district, bedroom class and a confirmed budget', () => {
    const s: JourneyState = { district: 'd1', kind: 'br2', budget: 18_000_000 }
    const qs = journeyQuery(s).toString()
    expect(qs).toBe('district=d1&subcategory=apartment-rental&attr_bedrooms=2&priceMax=18000000')
    expect(parseJourney(new URLSearchParams(qs), slugs)).toEqual(s)
    expect(parseJourney(new URLSearchParams(journeyQuery({ district: 'd1', kind: 'br3plus', budget: null })), slugs).kind).toBe('br3plus')
    expect(parseJourney(new URLSearchParams(journeyQuery({ district: 'd1', kind: 'studio', budget: null })), slugs).kind).toBe('studio')
  })
  it('the rent check link and the homes link carry the same three things, localised', () => {
    const s: JourneyState = { district: 'd1', kind: 'br1', budget: 12_000_000 }
    expect(rentCheckHref(s, 'en')).toBe('/hcmc-rent-check?district=d1&subcategory=apartment-rental&attr_bedrooms=1&priceMax=12000000')
    expect(rentCheckHref(s, 'vi')).toMatch(/^\/vi\/hcmc-rent-check\?district=d1/)
    expect(homesHref(s, 'en')).toBe('/?category=rentals&subcategory=apartment-rental&district=d1&priceMax=12000000&attr_bedrooms=1')
    // the explorer negotiates its language (cookie), so the filters are the same string in either language
    expect(homesHref(s, 'vi')).toBe(homesHref(s, 'en'))
    // the alert and the list read one shape
    expect(journeySearch(s)).toEqual({ category: 'rentals', subcategory: 'apartment-rental', district: 'd1', priceMax: 12_000_000, attrs: { bedrooms: '1' } })
  })
  it('wrong district, junk and an out-of-range budget read as unset; nothing free-form is read', () => {
    expect(parseJourney(new URLSearchParams('district=atlantis&priceMax=12000000'), slugs).district).toBeNull()
    expect(parseJourney(new URLSearchParams('district=d1&priceMax=-5'), slugs).budget).toBeNull()
    expect(parseJourney(new URLSearchParams('priceMax=999'), slugs).budget).toBeNull()
    expect(parseJourney(new URLSearchParams('priceMax=9000000000000'), slugs).budget).toBeNull()
    expect(parseJourney(new URLSearchParams('priceMax=12e6'), slugs).budget).toBeNull()
    expect(confirmedBudget(12_000_000)).toBe(12_000_000)
    expect(confirmedBudget(12_000_000.5)).toBeNull()
    const s = parseJourney(new URLSearchParams('district=d1&q=my+phone+0900000000&rent=20000000&email=a@b.c'), slugs)
    expect(journeyQuery(s).toString()).toBe('district=d1')
  })
  it('an unknown bedroom count never becomes a bedroom class', () => {
    expect(filtersKind({ subcategory: 'apartment-rental', bedrooms: '5' })).toBeNull()
    expect(filtersKind({ subcategory: 'apartment-rental', bedrooms: '3' })).toBeNull() // the exact-3 chip is not "3+"
    expect(filtersKind({ subcategory: 'apartment-rental', bedrooms: '3+' })).toBe('br3plus')
    expect(filtersKind({ subcategory: 'apartment-rental', bedrooms: '3 ' })).toBe('br3plus') // a literal + decodes to a space
    expect(filtersKind({ subcategory: 'apartment-rental' })).toBe('apartment')
    expect(filtersKind({ subcategory: 'cars' })).toBeNull()
  })
})

describe('followed district pages', () => {
  it('the district link is the canonical page, localised, with no filters', () => {
    expect(districtPageHref('d1', 'en')).toBe('/c/rentals/d1')
    expect(districtPageHref('quan-1', 'en')).not.toContain('?')
    expect(districtPageHref('cu-chi', 'vi')).toMatch(/\/c\/rentals\/cu-chi$/)
  })
})

describe('a calculator state is not a page', () => {
  it('any journey key makes the URL noindex, follow; the bare tool takes the default', () => {
    for (const q of ['district=d1', 'priceMax=12000000', 'attr_bedrooms=1', 'subcategory=apartment-rental', 'attr_aptType=studio']) {
      expect(rentCheckRobots(new URLSearchParams(q))).toEqual({ index: false, follow: true })
    }
    expect(rentCheckRobots(new URLSearchParams(''))).toBeUndefined()
    expect(hasJourneyKeys({ utm_source: 'x' })).toBe(false)
    expect(hasJourneyKeys({ district: 'd1' })).toBe(true)
  })
  it('the head of a state: noindex, follow and the canonical stays on the bare tool; the bare tool has no robots rule', () => {
    const state = rentToolMetadata('hcmc-rent-check', 'en', META, rentCheckRobots(new URLSearchParams('district=d1&priceMax=12000000')))
    expect(state.robots).toEqual({ index: false, follow: true })
    expect(state.alternates?.canonical).toBe('/hcmc-rent-check')
    const bare = rentToolMetadata('hcmc-rent-check', 'en', META, rentCheckRobots(new URLSearchParams('')))
    expect(bare.robots).toBeUndefined()
    expect(bare.alternates?.canonical).toBe('/hcmc-rent-check')
  })
  it('every link the journey writes to a state or a filtered list is nofollow', () => {
    for (const f of ['src/components/marketplace/rental-journey-panel.tsx', 'src/components/marketplace/rental-journey-links.tsx']) {
      const src = readFileSync(f, 'utf8')
      const links = [...src.matchAll(/<Link[^>]*href=\{(?:homes\(|homesHref|rentCheckHref|homes\b)[^>]*>/g)].map((m) => m[0])
      expect(links.length).toBeGreaterThan(0)
      for (const l of links) expect(l).toContain('rel="nofollow"')
    }
    expect(readFileSync('src/app/[lang]/hcmc-rent-index/rent-index-sections.tsx', 'utf8')).toMatch(/rentCheckHref\([^)]*\)\} rel="nofollow"/)
  })
  it('the sitemap never lists a state', () => {
    const src = readFileSync('src/app/sitemap.xml/route.ts', 'utf8') + readFileSync('src/lib/rent-tools/registry.ts', 'utf8')
    expect(src).not.toMatch(/attr_bedrooms|priceMax/)
  })
})

describe('the verdict', () => {
  const s: JourneyState = { district: 'd1', kind: 'br1', budget: 12_000_000 }
  it('one match: the printed cell, the budget position and a match', () => {
    const v = decideJourney(data, s, probe({ exact: 3 }))
    expect(v.stock).toBe('match')
    expect(v.cell?.n).toBe(12)
    expect(v.position).toBe('within')
    expect(v.thin).toBe(false)
    expect(v.alternatives.nearby).toEqual([])
  })
  it('no match: alternatives and a budget hint, offered not applied', () => {
    const v = decideJourney(data, s, probe({ exact: 0, cheapest: 13_500_000, nearby: [{ slug: 'phu-nhuan', n: 4 }], adjacent: [{ kind: 'studio', n: 2 }], unknownBedrooms: 2 }))
    expect(v.stock).toBe('none')
    expect(v.alternatives.nearby).toEqual([{ slug: 'phu-nhuan', n: 4 }])
    expect(v.alternatives.adjacent).toEqual([{ kind: 'studio', n: 2 }])
    expect(v.alternatives.budgetHint).toEqual({ cheapestNow: 13_500_000, middleHalfLow: 9_000_000 })
    expect(v.alternatives.unknownBedrooms).toBe(2)
  })
  it('a failed read is unknown, never "none"', () => {
    expect(decideJourney(data, s, null).stock).toBe('unknown')
    expect(decideJourney(data, s, probe({ exact: null })).stock).toBe('unknown')
  })
  it('insufficient sample: thin, no cell, no position', () => {
    const v = decideJourney(data, { district: 'd7', kind: 'br2', budget: 12_000_000 }, probe({ exact: 1 }))
    expect(v.thin).toBe(true)
    expect(v.cell).toBeNull()
    expect(v.position).toBeNull()
  })
  it('the index floor is the one reused: a 9-listing cell prints nothing', () => {
    const rows = Array.from({ length: 9 }, (_, i) => ({ id: `r${i}`, price: 10_000_000 + i * 100_000, priceUnit: 'VND/month', currency: 'VND', listingType: 'rent', subcategorySlug: 'apartment-rental', district: 'District 1', areaM2: 40, sellerId: 's', attributes: '{"bedrooms":"1"}' }))
    const idx = computeRentIndex(rows as never, new Map(), new Date('2026-12-10T00:00:00Z'), new Map())
    expect(rentCheckData(idx).districts.find((d) => d.slug === 'd1')).toBeUndefined()
  })
  it('every neighbour is a known district, none names itself, District 9 never offers District 12 (they do not touch); sizes step one rung', () => {
    for (const [a, list] of Object.entries(NEARBY_DISTRICTS)) expect(list, a).not.toContain(a)
    expect(NEARBY_DISTRICTS.d9).toEqual(['thu-duc', 'd2'])
    for (const [a, list] of Object.entries(NEARBY_DISTRICTS)) for (const b of list) expect(NEARBY_DISTRICTS[b], `${a}->${b}`).toBeDefined()
    expect(adjacentKinds('br1')).toEqual(['studio', 'br2'])
    expect(adjacentKinds('studio')).toEqual(['br1'])
    expect(adjacentKinds('house')).toEqual([])
    expect(EMPTY_JOURNEY.district).toBeNull()
  })
})

describe('stale availability', () => {
  const now = Date.parse('2026-12-12T00:00:00Z')
  const day = 86_400_000
  const row = (o: Partial<Parameters<typeof isFreshStock>[0]>) => ({ status: 'active', verified: true, affiliateUrl: null as string | null, sellerId: 'x', postedAt: new Date(now - day), ...o })
  it('active and verified own listings count; sold, expired, unverified do not', () => {
    expect(isFreshStock(row({}), now)).toBe(true)
    expect(isFreshStock(row({ status: 'sold' }), now)).toBe(false)
    expect(isFreshStock(row({ status: 'expired' }), now)).toBe(false)
    expect(isFreshStock(row({ verified: false }), now)).toBe(false)
  })
  it('an imported row past its source window is not counted even while still active', () => {
    expect(isFreshStock(row({ affiliateUrl: 'https://x', postedAt: new Date(now - 3 * day) }), now)).toBe(true)
    expect(isFreshStock(row({ affiliateUrl: 'https://x', postedAt: new Date(now - 8 * day) }), now)).toBe(false)
    expect(isFreshStock(row({ affiliateUrl: 'https://x', postedAt: null }), now)).toBe(false)
    expect(freshCutoffs(now).defaultCutoff.getTime()).toBe(now - 7 * day)
  })
})

describe('copy: both languages, one set of placeholders; a missing translation falls back to English', () => {
  it('every tr() pair in the journey components names the same placeholders in both languages', () => {
    for (const f of ['src/components/marketplace/rental-journey-panel.tsx', '/src/app/[lang]/hcmc-rent-check/calculator.tsx']) {
      const src = readFileSync(f.replace(/^\//, ''), 'utf8')
      const pairs = [...src.matchAll(/tr\(\s*'((?:[^'\\]|\\.)*)'\s*,\s*'((?:[^'\\]|\\.)*)'\s*\)/g)]
      expect(pairs.length).toBeGreaterThan(5)
      for (const [, en, vi] of pairs) {
        expect(vi.trim()).not.toBe('')
        const ph = (t: string) => [...t.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(',')
        expect(ph(vi), en).toBe(ph(en))
      }
    }
  })
  it('a translation missing a placeholder falls back to the English template instead of printing a hole', () => {
    expect(fillTemplate('Có {n} căn', 'There are {n} homes in {place}', { n: '3', place: 'Quận 1' })).toBe('There are 3 homes in Quận 1')
  })
})
