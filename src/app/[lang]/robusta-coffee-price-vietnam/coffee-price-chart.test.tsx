// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'
import { render } from '@testing-library/react'

vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en }),
}))

import { PriceChart, chartLots } from './coffee-price-sections'
import type { CoffeeLot } from './load-coffee-prices'

const lot = (id: string, title: string, prices: number[]): CoffeeLot => ({
  id,
  title,
  titleVi: null,
  sellerName: 'eno Trading',
  kind: 'commercial',
  price: prices[prices.length - 1],
  perBag: prices[prices.length - 1] * 60,
  perTonne: prices[prices.length - 1] * 1000,
  series: prices.map((price, i) => ({ day: `2026-11-${String(26 + i).padStart(2, '0')}`, price })),
})

describe('PriceChart', () => {
  const s18 = lot('a', 'Robusta S18 Wet Polished', [114_000, 114_000, 116_000, 116_000, 115_000])
  const s16 = lot('b', 'Robusta S16 Clean 2% Black & Broken', [109_000, 110_000, 110_000, 110_000, 110_000])
  const flat = lot('c', 'Robusta S13 Clean 5% Black & Broken', [106_000, 106_000, 106_000, 106_000, 106_000])
  const defect = lot('d', 'Robusta Defect - Defective Robusta Coffee', [94_000, 90_000, 90_000, 90_000, 90_000])

  it('draws one numbered line per graded lot that moved, names each in the legend, and leaves flat and defect lots out', () => {
    expect(chartLots([s18, s16, flat, defect]).map((l) => l.id)).toEqual(['a', 'b'])
    const { container } = render(<PriceChart lots={[s18, s16, flat, defect]} lang="en" locale="en" />)
    expect(container.querySelectorAll('polyline')).toHaveLength(2)
    const legend = [...container.querySelectorAll('li')].map((li) => li.textContent)
    expect(legend).toEqual(['1 Robusta S18 Wet Polished: 115,000 đ', '2 Robusta S16 Clean 2% Black & Broken: 110,000 đ'])
    expect(container.querySelectorAll('svg text')).toHaveLength(2)
    // dates readable, not ISO
    expect(container.textContent).toContain('26 Nov')
    expect(container.textContent).not.toContain('2026-11-26')
  })

  it('keeps the top number inside the chart and stacks numbers of lots that end on the same point', () => {
    const up = lot('e', 'Robusta S18 Clean', [100_000, 120_000]) // ends at the window's high
    const same = lot('f', 'Robusta S16 Clean', [110_000, 120_000]) // ends on the same day and price
    const { container } = render(<PriceChart lots={[up, same]} lang="en" locale="en" />)
    const ys = [...container.querySelectorAll('svg text')].map((t) => Number(t.getAttribute('y')))
    expect(ys).toHaveLength(2)
    for (const yv of ys) {
      expect(yv).toBeGreaterThanOrEqual(18) // a glyph's height above its baseline stays inside the viewBox
      expect(yv).toBeLessThanOrEqual(240)
    }
    expect(Math.abs(ys[0] - ys[1])).toBeGreaterThanOrEqual(18) // a full line apart, not stacked on each other
  })

  it('draws nothing when no graded lot moved', () => {
    const { container } = render(<PriceChart lots={[flat, defect]} lang="en" locale="en" />)
    expect(container.innerHTML).toBe('')
  })
})
