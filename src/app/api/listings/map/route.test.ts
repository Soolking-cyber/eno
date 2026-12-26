import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ groups: [] as unknown[], jobs: [] as unknown[], where: null as unknown, find: null as Record<string, unknown> | null, fail: false }))
vi.mock('@/lib/db', () => ({ db: { listing: {
  groupBy: vi.fn(async (a: { where: unknown }) => { if (h.fail) throw new Error('down'); h.where = a.where
    // The count asks for the priced and the unpriced rows apart.
    const w = JSON.stringify(a.where), of = h.groups as { _max?: { price: number } }[]
    return w.includes('"price":{"gt":0}') ? of.filter((r) => r._max!.price > 0) : w.includes('"price":{"lte":0}') ? of.filter((r) => !(r._max!.price > 0)) : of }),
  findMany: vi.fn(async (a: Record<string, unknown>) => { h.find = a; return h.jobs }),
} } }))
vi.mock('@/lib/schools/job-logos', () => ({ jobLogos: async (l: { employer: string; city: string }[]) => Object.fromEntries(l.filter((j) => j.employer !== 'Unknown').map((j) => [`${j.employer}|${j.city}`, `${j.employer}.webp`])) }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => ({ scoped: true, ...(w as object) }) }))
vi.mock('@/lib/taxonomy', () => ({ migrateLegacyCategoryParams: (p: URLSearchParams) => p }))
vi.mock('@/generated/rever-buildings', () => ({ REVER_BUILDINGS: { tower: {} } }))
vi.mock('@/lib/ward-areas', () => ({ wardAreasFor: async () => ({ areas: { 'danang|hoian': { lat: 15.88, lng: 108.33 } }, cold: [] }) }))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (r: unknown) => r }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: unknown) => l }))
vi.mock('../feed-query', () => ({ resolveFeedFilters: async () => ({ andFilters: [{ resolved: true }] }) }))

import { NextRequest } from 'next/server'
import { startsAt } from '@/lib/map-points'
import { GET } from './route'

const get = (q = '') => GET(new NextRequest(`https://eno.vn/api/listings/map${q}`))
const g = (o: Record<string, unknown>) => ({
  lat: 10.8, lng: 106.7, city: 'Hồ Chí Minh', district: 'Quận 1', subcategorySlug: 'apartment-rental', listingType: 'rent', currency: '₫',
  _count: { _all: 1 }, _min: { price: 5_000_000, id: 'a' }, _max: { price: 5_000_000 }, ...o,
})
beforeEach(() => { h.groups = []; h.jobs = []; h.find = null; h.fail = false })

describe('GET /api/listings/map', () => {
  it('counts over the feed\'s own filters, and leaves the building pins\' units to them', async () => {
    await get()
    const w = JSON.stringify(h.where)
    expect(w).toContain('"resolved":true'); expect(w).toContain('"scoped":true'); expect(w).toContain('{"notIn":["tower"]}')
    await get('?towers=0'); expect(JSON.stringify(h.where)).not.toContain('notIn')
  })
  it('is one point per place, with the count, the price range and the only listing\'s id', async () => {
    h.groups = [g({}), g({ _count: { _all: 2 }, _min: { price: 0, id: 'b' }, _max: { price: 0 } }), g({ subcategorySlug: 'house-rental', _min: { price: 9_000_000, id: 'c' }, _max: { price: 9_000_000 } }), g({ lat: 10.9, _min: { price: 7_000_000, id: 'solo' }, _max: { price: 7_000_000 } })]
    const { points } = await (await get()).json()
    expect(points).toHaveLength(2)
    expect(points[0]).toMatchObject({ n: 4, min: 5_000_000, max: 9_000_000 }); expect(points[0].id).toBeUndefined()
    expect(points[1]).toMatchObject({ n: 1, id: 'solo', at: '10.9,106.7' })
  })
  it('puts rows with no stored point on their area, marked as such, and an unknown city nowhere', async () => {
    h.groups = [g({ lat: null, lng: null, city: 'Hà Nội', district: 'Long Biên' }), g({ lat: null, lng: null, city: 'Hà Nội', district: null }), g({ lat: null, lng: null, city: 'Atlantis' })]
    const { points } = await (await get()).json()
    expect(points).toHaveLength(1); expect(points[0]).toMatchObject({ n: 2, approx: true, at: '~21.0285,105.8542' })
  })
  it('puts a ward the site has an outline of in that ward, and finds its listings there', async () => {
    h.groups = [g({ lat: null, lng: null, city: 'Đà Nẵng', district: 'Hội An' })]
    const { points } = await (await get()).json()
    expect(points[0].at).toBe('~15.88,108.33')
    await get(`?at=${encodeURIComponent(points[0].at)}`)
    expect(JSON.stringify(h.find!.where)).toContain('Hội An')
  })
  it('answers a tapped place with its cards, under the same filters', async () => {
    await get('?at=10.8,106.7')
    const w = JSON.stringify(h.find!.where)
    expect(w).toContain('"resolved":true'); expect(w).toContain('{"lat":10.8,"lng":106.7}')
  })
  it('asks an area for exactly the districts the count put there', async () => {
    h.groups = [{ city: 'Hà Nội', district: 'Long Biên', lat: null, lng: null }, { city: 'Đà Nẵng', district: null, lat: null, lng: null }]
    await get(`?at=${encodeURIComponent('~21.0285,105.8542')}`)
    const w = JSON.stringify(h.find!.where)
    expect(w).toContain('Long Biên'); expect(w).not.toContain('Đà Nẵng')
  })
  it('never answers a place it cannot read with everything', async () => {
    expect((await get('?at=nonsense')).status).toBe(400); expect(h.find).toBeNull()
  })
  it('says it failed, so the map keeps the pins it has', async () => {
    h.fail = true
    const r = await get(); expect(r.status).toBe(503); expect(r.headers.get('cache-control')).toBe('no-store')
  })
  it('says what homes start at by the month, without the bike by the day beside them', async () => {
    h.groups = [g({ priceUnit: 'VND/month', _count: { _all: 5 }, _min: { price: 4_000_000, id: 'a' } }), g({ priceUnit: 'VND/day', _min: { price: 100_000, id: 'b' }, _max: { price: 100_000 } })]
    const { points } = await (await get()).json()
    expect(points[0]).toMatchObject({ n: 6, min: 100_000, mo: 4_000_000, homes: 5 }); expect(points[0]).not.toHaveProperty('monthly'); expect(points[0].per).toBeUndefined()
    h.groups = [g({ priceUnit: 'VND/month', subcategorySlug: 'motorbike-rental' })]
    expect((await (await get()).json()).points[0].mo).toBeUndefined()
    h.groups = [g({ priceUnit: 'VND/day' })]
    expect((await (await get()).json()).points[0].mo).toBeUndefined()
  })
  it('puts the busiest employers\' logos on the place their jobs stand on', async () => {
    const job = (jobEmployer: string) => ({ jobEmployer, lat: 10.8, lng: 106.7, city: 'HCM', district: null })
    h.groups = [g({ listingType: 'job', _count: { _all: 4 }, _min: { price: 0, id: 'j' }, _max: { price: 0 } })]
    h.jobs = [job('VUS'), job('ILA'), job('ILA'), job('Unknown')]
    const { points, logos } = await (await get()).json()
    expect(points[0].logos).toEqual(['ILA.webp', 'VUS.webp']); expect(logos).toEqual({ 'VUS|HCM': 'VUS.webp', 'ILA|HCM': 'ILA.webp' })
  })
  it('keeps salaries out of what the things for sale beside them cost', async () => {
    const job = g({ listingType: 'job', _count: { _all: 1 }, _min: { price: 15_000_000, id: 'j' }, _max: { price: 15_000_000 } })
    h.groups = [job, g({ listingType: 'sell', _count: { _all: 3 }, _min: { price: 2_000_000, id: 's' }, _max: { price: 9_000_000 } })]
    h.jobs = [{ jobEmployer: 'ILA', lat: 10.8, lng: 106.7, city: 'HCM', district: null }]
    const [p] = (await (await get()).json()).points
    expect(p).toMatchObject({ n: 4, min: 2_000_000, max: 9_000_000, per: 'sell/' }); expect(p.logos).toBeUndefined(); expect(p).not.toHaveProperty('pay')
    h.groups = [job]
    expect((await (await get()).json()).points[0]).toMatchObject({ job: true, min: 15_000_000, max: 15_000_000 })
  })
  it('names no price for a place where most listings have none', async () => {
    const jobs = g({ listingType: 'job', _count: { _all: 30 }, _min: { price: 0, id: 'j' }, _max: { price: 0 } })
    h.groups = [jobs, g({ priceUnit: 'VND/month', _min: { price: 3_000_000, id: 'r' }, _max: { price: 3_000_000 } })]
    const [p] = (await (await get()).json()).points
    expect(p.n).toBe(31); expect(p).toMatchObject({ mo: 3_000_000, homes: 1 }); expect(startsAt([p])).toBeNull(); expect(p.per).toBeUndefined()
  })
})
