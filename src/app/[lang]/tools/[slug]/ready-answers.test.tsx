// @vitest-environment jsdom
import { renderToString } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import airCon from '@/content/tools/air-conditioner-running-cost-calculator.json'
import electricity from '@/content/tools/electricity-bill-calculator.json'
import room from '@/content/tools/rental-electricity-bill-calculator.json'
import { LanguageProvider } from '@/context/language-context'
import { VI_OVERRIDES } from '@/generated/vi-overrides'
import type { CalculatorSpec } from '@/lib/tools/spec'
import { readyAnswers } from './ready-answers'

const SPEC = electricity as unknown as CalculatorSpec
/** EVN's five tiers by hand, not through the tool's formula: the two must agree. */
const byHand = (kwh: number, vat: number) => {
  const price = Object.fromEntries((SPEC.rates ?? []).map((r) => [r.id, r.value]))
  let sum = 0
  for (let k = 1; k <= kwh; k++) sum += price[`price${1 + [price.limit1, price.limit2, price.limit3, price.limit4].filter((l) => k > l).length}`]
  return Math.round(sum * (1 + vat / 100))
}

const table = (lang: 'en' | 'vi', spec: CalculatorSpec = SPEC) => {
  const el = document.createElement('div')
  el.innerHTML = renderToString(<LanguageProvider initialLang={lang} initialViDict={VI_OVERRIDES}>{readyAnswers(spec, lang)!.body}</LanguageProvider>)
  return [...el.querySelectorAll('tr')].map((r) => [...r.children].map((c) => (c.textContent ?? '').replace(/\s+/g, ' ').trim()))
}

describe('the electricity calculator’s ready answers', () => {
  it('every bill is EVN’s tiers added up, at 8% and at 10% VAT', () => {
    const [, ...rows] = table('en')
    expect(rows.length).toBeGreaterThan(10)
    for (const [amount, at8, at10] of rows) {
      const kwh = Number(amount.replace(/\D/g, ''))
      expect(Number(at8.replace(/\D/g, '')), amount).toBe(byHand(kwh, 8))
      expect(Number(at10.replace(/\D/g, '')), amount).toBe(byHand(kwh, 10))
    }
  })

  it('Vietnamese says "350 số điện" and names both rates', () => {
    const [head, ...rows] = table('vi')
    expect(head.slice(1)).toEqual(['Tiền điện EVN gồm thuế (8%)', 'Tiền điện EVN gồm thuế (10%)'])
    expect(rows.map((r) => r[0])).toContain('350 số điện')
    expect(rows.map((r) => r[0])).toContain('1.000 số điện')
  })

  it('no other tool gets the table', () => {
    expect(readyAnswers({ ...SPEC, slug: 'fuel-cost-per-month-calculator' }, 'en')).toBeUndefined()
  })
})

const digits = (s: string) => Number(s.replace(/\D/g, ''))
/** A room's bill by hand, a kWh at a time: each declared person brings a quarter of every tier's limit. */
const roomByHand = (kwh: number, people: number) => {
  const rate = Object.fromEntries(((room as unknown as CalculatorSpec).rates ?? []).map((r) => [r.id, r.value]))
  let sum = 0
  for (let k = 1; k <= kwh; k++) sum += rate[`price${1 + [1, 2, 3, 4].filter((n) => k > (rate[`limit${n}`] * people) / 4).length}`]
  return Math.round(sum * 1.1)
}

describe('the room’s and the air conditioner’s ready answers', () => {
  it('the room’s bill is the tiers shrunk to the people declared, with VAT', () => {
    const [head, ...rows] = table('vi', room as unknown as CalculatorSpec)
    expect(head).toEqual(['Số điện đã dùng (kWh)', '1 người', '2 người', '4 người hoặc gia đình'])
    for (const [amount, ...bills] of rows) [1, 2, 4].forEach((people, i) => expect(digits(bills[i]), `${amount}, ${people}`).toBe(roomByHand(digits(amount), people)))
  })

  it('the air conditioner’s cost is kW × hours × 30 × load × price, by size and hours', () => {
    const spec = airCon as unknown as CalculatorSpec
    const [head, ...rows] = table('en', spec)
    expect(head.slice(1)).toEqual(['4 hours', '8 hours', '12 hours'])
    expect(readyAnswers(spec, 'en')!.title.en).toContain('at 70% power')
    const { pricePerKwh } = spec.example.inputs
    const loadPercent = 70
    const kw = [1, 1.26, 1.92, 2.06]
    rows.forEach((r, i) => [4, 8, 12].forEach((h, j) => expect(digits(r[j + 1])).toBe(Math.round(Number((kw[i] * h * 30 * (loadPercent / 100) * pricePerKwh).toFixed(4))))))
  })
})
