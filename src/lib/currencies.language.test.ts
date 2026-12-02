import { describe, expect, it } from 'vitest'
import { LANGS } from './i18n/langs'
import { CURRENCY_CODES, LANG_CURRENCY, currencyLabel, formatMoney } from './currencies'

/** Owner 2026-12-02: every supported language's currency is offered, and choosing the language picks it. */
describe('every language has its currency, and the picker offers it', () => {
  it('all live languages are mapped to a listed currency', () => {
    expect(Object.keys(LANG_CURRENCY).sort()).toEqual([...LANGS].sort())
    for (const lang of LANGS) expect(CURRENCY_CODES, lang).toContain(LANG_CURRENCY[lang])
    expect(LANG_CURRENCY.ru).toBe('RUB')
    expect([LANG_CURRENCY.en, LANG_CURRENCY.vi]).toEqual(['VND', 'VND'])
  })

  it('prints a ruble with its sign, and a currency whose sign the font lacks by its code', () => {
    expect(formatMoney(2_000_000, 'RUB', { RUB: 0.0031 })).toBe('₽6,200')
    expect(formatMoney(2_000_000, 'PHP', { PHP: 0.0024 }).replace(/\u00a0/g, ' ')).toBe('PHP 4,800')
    expect(currencyLabel({ symbol: 'PHP', label: 'PHP' })).toBe('PHP')
    expect(currencyLabel({ symbol: '₽', label: 'RUB' })).toBe('₽  RUB')
  })
})
