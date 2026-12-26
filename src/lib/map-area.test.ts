import { beforeEach, describe, expect, it, vi } from 'vitest'

const groupBy = vi.hoisted(() => vi.fn())
const raw = vi.hoisted(() => vi.fn(async () => [] as unknown[]))
vi.mock('@/lib/db', () => ({ db: { listing: { groupBy }, $queryRaw: raw } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))

import { __resetMapAreaForTests, mapAreaWhere, mapAreaWidth } from './map-area'

const hanoi = { lat: 21.03, lng: 105.85, radiusKm: 5 }
const text = async (a: typeof hanoi) => JSON.stringify(await mapAreaWhere(a, a.radiusKm))

/** ⛔ WHAT THE MAP DRAWS IN AN AREA IS WHAT SEARCHING IT FINDS (26 Dec 2026: 20 jobs drawn on Hà Nội, 0 found there). */
describe('the area searched from the browse map', () => {
  beforeEach(() => { __resetMapAreaForTests(); groupBy.mockReset().mockResolvedValue([{ city: 'Hà Nội', district: null }, { city: 'Đà Nẵng', district: null }]) })

  it('finds the listings that name only the city whose centre is inside, and not another city\'s', async () => {
    const w = await text(hanoi)
    expect(w).toContain('"city":"Hà Nội"')
    expect(w).not.toContain('Đà Nẵng')
  })
  it('finds a drawn building\'s units by the building, wherever each one says it is', async () => {
    expect(await text({ lat: 10.805472, lng: 106.752071, radiusKm: 0.5 })).toContain('"buildingKey":{"in":["masterise-lumiere-riverside"')
  })
  it('reads the names once for many searches, and again after a failure', async () => {
    await text(hanoi); await text({ ...hanoi, radiusKm: 3 })
    expect(groupBy).toHaveBeenCalledTimes(1)
    __resetMapAreaForTests()
    groupBy.mockRejectedValueOnce(new Error('down'))
    await expect(mapAreaWhere(hanoi, 5)).rejects.toThrow('down')
    await new Promise((r) => setTimeout(r, 0))
    expect(await text(hanoi)).toContain('Hà Nội')
  })
  it('is as wide as the map was, and nothing a stranger can stretch', async () => {
    // Đà Nẵng is 2.35° east of Hà Nội and 5° south: a tall, narrow view reaches neither way too far.
    const narrow = JSON.stringify(await mapAreaWhere({ ...hanoi, lng: 105.95, radiusKm: 20 }, 2))
    expect(narrow).not.toContain('Hà Nội')
    const of = (v: string) => mapAreaWidth(new URLSearchParams({ mapArea: v }))
    expect(of('3.5')).toBe(3.5)
    for (const bad of ['', '0', '-1', '26', 'x', 'Infinity']) expect(of(bad), bad).toBeNull()
  })
  it('does not keep an answer given without the ward centres', async () => {
    groupBy.mockResolvedValue([{ city: 'Đà Nẵng', district: 'Hội An' }])
    raw.mockRejectedValueOnce(new Error('down'))
    await text(hanoi); await text(hanoi)
    expect(groupBy).toHaveBeenCalledTimes(2)
  })
})
