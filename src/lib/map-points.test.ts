import { describe, expect, it } from 'vitest'
import { startsAt, clusterPoints, denseBounds, parseAt, pointAt, rowPlace, searchAreaOf } from './map-points'

const pt = (lat: number, lng: number, n = 1) => ({ lat, lng, n })

describe('the browse map\'s points', () => {
  it('reads a place back exactly, and nothing that is not one', () => {
    expect(parseAt(pointAt(10.801234567890123, 106.7368))).toEqual({ lat: 10.801234567890123, lng: 106.7368, approx: false })
    expect(parseAt(pointAt(21.0285, 105.8542, true))).toEqual({ lat: 21.0285, lng: 105.8542, approx: true })
    for (const bad of ['', '0,0', '91,10', '10', 'a,b', '10,106;drop', '1e5,2', '~']) expect(parseAt(bad), bad).toBeNull()
  })
  it('puts a row with no stored point on its area, and a city it does not know nowhere', () => {
    expect(rowPlace({ lat: 10.8, lng: 106.7, city: 'Hà Nội', district: null })).toEqual({ lat: 10.8, lng: 106.7, approx: false })
    expect(rowPlace({ lat: null, lng: null, city: 'Hà Nội', district: null })).toMatchObject({ approx: true, lat: 21.0285 })
    expect(rowPlace({ lat: 0, lng: 0, city: 'Đà Nẵng', district: null })).toMatchObject({ approx: true, lat: 16.0471 })
    expect(rowPlace({ lat: null, lng: null, city: 'Atlantis', district: null })).toBeNull()
  })
  it('groups what would overlap, keeps every listing, and names the group by its busiest place', () => {
    const c = clusterPoints([pt(0, 0, 2), pt(0, 10, 9), pt(0, 500, 1)], (p) => ({ x: p.lng, y: p.lat }), 60)
    expect(c.map((x) => x.n)).toEqual([11, 1])
    expect(c[0].lng).toBe(10)
    expect(c.reduce((n, x) => n + x.items.length, 0)).toBe(3)
  })
  it('groups by the zoom, never by where the map was dragged to', () => {
    const pts = Array.from({ length: 200 }, (_, i) => pt((i * 7) % 50, (i * 13) % 90, 1 + (i % 5)))
    const a = clusterPoints(pts, (p) => ({ x: p.lng * 20, y: p.lat * 20 }), 60)
    const b = clusterPoints([...pts].reverse(), (p) => ({ x: p.lng * 20, y: p.lat * 20 }), 60)
    expect(b.map((x) => [x.lat, x.lng, x.n])).toEqual(a.map((x) => [x.lat, x.lng, x.n]))
  })
  it('opens on the city with the most results, not on the whole country', () => {
    const saigon = Array.from({ length: 100 }, (_, i) => pt(10.7 + (i % 10) / 100, 106.6 + i / 1000, 5))
    const box = denseBounds([...saigon, pt(21.03, 105.85, 90), pt(16.05, 108.2, 20)])!
    expect(box[0][0]).toBeGreaterThan(10.6); expect(box[1][0]).toBeLessThan(11)
    expect(denseBounds([])).toBeNull()
    // A few city centres only: everything is shown, a count per city, not one bubble in the fullest.
    expect(denseBounds([pt(21.03, 105.85, 256), pt(10.78, 106.7, 120), pt(16.05, 108.2, 20)])).toEqual([[10.78, 105.85], [21.03, 108.2]])
    expect(denseBounds([pt(21.03, 105.85)])).toEqual([[21.03, 105.85], [21.03, 105.85]])
  })
  it('searches the whole of what the map shows, and says no when the view is too wide', () => {
    expect(searchAreaOf({ lat: 10.80123, lng: 106.7, halfHeightKm: 6, halfWidthKm: 3 })).toEqual({ lat: 10.8012, lng: 106.7, radiusKm: 6, wideKm: 3 })
    expect(searchAreaOf({ lat: 10.8, lng: 106.7, halfHeightKm: 60, halfWidthKm: 40 })).toBeNull()
    expect(searchAreaOf({ lat: 10.8, lng: 106.7, halfHeightKm: 0.1, halfWidthKm: 0.1 })).toEqual({ lat: 10.8, lng: 106.7, radiusKm: 0.2, wideKm: 0.2 })
  })
})

describe('what a group starts at', () => {
  const home = (mo: number, n = 1) => ({ n, min: mo, max: mo, mo, homes: n }), bike = { n: 1, min: 100_000, max: 900_000 }
  it('is the lowest monthly rent, never a bike by the day beside the homes', () => {
    expect(startsAt([home(5_000_000, 20), home(3_000_000), bike])).toBe(3_000_000)
  })
  it('counts the cheap home that stands among bikes', () => {
    expect(startsAt([home(5_000_000, 20), { n: 4, min: 100_000, max: 900_000, mo: 2_000_000, homes: 1 }])).toBe(2_000_000)
  })
  it('counts a tower\'s cheapest unit too: "from" is the lowest there is', () => {
    expect(startsAt([home(5_000_000)], [2_500_000])).toBe(2_500_000)
  })
  it('says nothing where homes are the minority, where jobs stand, or where the range tells nothing', () => {
    expect(startsAt([home(5_000_000), { ...bike, n: 9 }])).toBeNull()
    expect(startsAt([{ n: 3, min: 500_000, max: 500_000, job: true }])).toBeNull()
    expect(startsAt([{ n: 2, min: 30_000, max: 77_000_000, per: 'sell/' }])).toBeNull()
    expect(startsAt([])).toBeNull()
    expect(startsAt([home(5_000_000, 20), { n: 1, min: null, max: null, job: true }])).toBe(5_000_000)
  })
  it('is a plain price for goods of one kind', () => {
    const sale = { n: 12, min: 9_000_000, max: 30_000_000, per: 'sell/' }
    expect(startsAt([sale, { ...sale, min: 8_000_000 }])).toBe(8_000_000)
    expect(startsAt([sale, { ...sale, min: 5_000_000, per: 'rent/month' }])).toBeNull()
    expect(startsAt([{ ...sale, per: undefined }])).toBeNull()
  })
})
