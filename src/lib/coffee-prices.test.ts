import { describe, expect, it } from 'vitest'
import { changeOver, coffeeKind, dailySeries, hasMovement, ictDay, isDefectLot } from './coffee-prices'

// 2026-11-30 10:00 ICT
const NOW = new Date('2026-11-30T03:00:00Z')

describe('ictDay', () => {
  it('puts an instant in its Ho Chi Minh City day, not its UTC one', () => {
    expect(ictDay('2026-11-29T16:59:00Z')).toBe('2026-11-29') // 23:59 ICT
    expect(ictDay('2026-11-29T17:00:00Z')).toBe('2026-11-30') // 00:00 ICT next day
  })
})

describe('dailySeries', () => {
  it('⛔ starts on the lot’s creation day, never before it (no invented history)', () => {
    const s = dailySeries([], 109_000, '2026-11-21T02:06:46Z', NOW)
    expect(s[0]).toEqual({ day: '2026-11-21', price: 109_000 })
    expect(s.at(-1)).toEqual({ day: '2026-11-30', price: 109_000 })
    expect(s).toHaveLength(10)
  })

  it('a lot older than the window starts at the window', () => {
    const s = dailySeries([], 100, '2025-01-01T00:00:00Z', NOW, 5)
    expect(s.map((p) => p.day)).toEqual(['2026-11-26', '2026-11-27', '2026-11-28', '2026-11-29', '2026-11-30'])
  })

  it('each day is the price standing at its end; days before the first change take that change’s old price', () => {
    const changes = [
      { oldPrice: 100, newPrice: 110, createdAt: '2026-11-27T05:00:00Z' }, // 12:00 ICT 27th
      { oldPrice: 110, newPrice: 105, createdAt: '2026-11-28T16:30:00Z' }, // 23:30 ICT 28th — still the 28th
    ]
    const s = dailySeries(changes, 105, '2026-11-25T00:00:00Z', NOW)
    expect(s.map((p) => [p.day, p.price])).toEqual([
      ['2026-11-25', 100], ['2026-11-26', 100], ['2026-11-27', 110], ['2026-11-28', 105], ['2026-11-29', 105], ['2026-11-30', 105],
    ])
    expect(hasMovement(s)).toBe(true)
    expect(changeOver(s, 3)).toBe(-5) // the 30th (105) against the 27th (110)
  })

  it('changeOver compares the last day with the day `back` days before it, and is null on a short series', () => {
    const s = [{ day: 'a', price: 100 }, { day: 'b', price: 120 }, { day: 'c', price: 90 }]
    expect(changeOver(s, 2)).toBe(-10)
    expect(changeOver(s, 3)).toBeNull()
  })

  it('a lot with no change has no movement', () => {
    expect(hasMovement(dailySeries([], 1, '2026-11-01T00:00:00Z', NOW))).toBe(false)
  })
})

describe('coffeeKind', () => {
  it.each([
    ['Robusta S18 Wet Polished - Robusta Coffee, Screen Size 18, Wet Polished', 'commercial'],
    ['Robusta Clean 25% Black & Broken - Robusta Coffee 25% Black & Broken', 'commercial'],
    ['Robusta Defect - Defective Robusta Coffee', 'commercial'],
    ['Robusta Honey Smooth - TR4 & Sẻ (Local Robusta)', 'specialty'],
    ['Robusta Anaerobic Natural - TR4 & Sẻ (Local Robusta)', 'specialty'],
    ['Robusta Eco-Premium - TR4 & Sẻ (Local Robusta)', 'specialty'],
    // dry processing is the norm for commercial Robusta (gate review): "natural" alone is not specialty
    ['Robusta S16 Natural 5% Black & Broken', 'commercial'],
    ['Cà phê Robusta chế biến mật ong', 'specialty'],
    ['Cà phê Robusta lên men yếm khí', 'specialty'],
  ])('%s → %s', (title, kind) => expect(coffeeKind(title)).toBe(kind))
})

describe('isDefectLot', () => {
  it('names the sort-outs, in either language, and nothing else', () => {
    expect(isDefectLot('Robusta Defect - Defective Robusta Coffee')).toBe(true)
    expect(isDefectLot('Robusta Defect - Cà phê Robusta lỗi')).toBe(true)
    expect(isDefectLot('Robusta S18 Clean 2% Black & Broken')).toBe(false)
  })
})
