// Display-currency support. Listing prices are STORED in VND; the viewer can pick
// a display currency (independent of UI language) and we convert with live rates
// from /api/fx. Conversion is DISPLAY-ONLY — offers and transactions stay in VND.

import type { Language } from './i18n/langs'
import { formatMoneyFull, type MoneyLocale } from './vnd'

export type CurrencyCode =
  | 'VND' | 'USD' | 'EUR' | 'GBP' | 'CNY' | 'KRW' | 'JPY'
  | 'THB' | 'MYR' | 'SGD' | 'INR' | 'RUB' | 'AUD' | 'KHR'
  | 'TWD' | 'HKD' | 'PHP' | 'IDR' | 'LAK' | 'PLN' | 'MMK' | 'TRY' | 'AED' | 'SAR' | 'ILS'

// Curated to the nationalities eno.vn serves (mirrors the UI languages) + a few
// common ones. Flag makes the picker instantly recognizable across languages.
export const CURRENCIES: { code: CurrencyCode; symbol: string; label: string }[] = [
  { code: 'VND', symbol: '₫', label: 'VND' },
  { code: 'USD', symbol: '$', label: 'USD' },
  { code: 'EUR', symbol: '€', label: 'EUR' },
  { code: 'GBP', symbol: '£', label: 'GBP' },
  { code: 'CNY', symbol: '¥', label: 'CNY' },
  { code: 'KRW', symbol: '₩', label: 'KRW' },
  { code: 'JPY', symbol: '¥', label: 'JPY' },
  { code: 'THB', symbol: '฿', label: 'THB' },
  { code: 'MYR', symbol: 'RM', label: 'MYR' },
  { code: 'SGD', symbol: 'S$', label: 'SGD' },
  { code: 'INR', symbol: '₹', label: 'INR' },
  { code: 'RUB', symbol: '₽', label: 'RUB' },
  { code: 'AUD', symbol: 'A$', label: 'AUD' },
  { code: 'KHR', symbol: '៛', label: 'KHR' },
  // The currencies of the languages added 2026-12-02 (owner: "make sure all currencies of those supported languages are present").
  // ⚠️ A sign outside the app's font subset (₱ ₺ ₪ ₭ zł) is written as its code, here and in CODE_DISPLAY below: no new glyph to download.
  { code: 'TWD', symbol: 'NT$', label: 'TWD' },
  { code: 'HKD', symbol: 'HK$', label: 'HKD' },
  { code: 'PHP', symbol: 'PHP', label: 'PHP' },
  { code: 'IDR', symbol: 'Rp', label: 'IDR' },
  { code: 'LAK', symbol: 'LAK', label: 'LAK' },
  { code: 'PLN', symbol: 'PLN', label: 'PLN' },
  { code: 'MMK', symbol: 'MMK', label: 'MMK' },
  { code: 'TRY', symbol: 'TRY', label: 'TRY' },
  { code: 'AED', symbol: 'AED', label: 'AED' },
  { code: 'SAR', symbol: 'SAR', label: 'SAR' },
  { code: 'ILS', symbol: 'ILS', label: 'ILS' },
]

/** A currency as a picker lists it: its sign and code, or the code alone where that is all it has. */
export const currencyLabel = (c: { symbol: string; label: string }) => (c.symbol === c.label ? c.label : `${c.symbol}  ${c.label}`)

/**
 * ⛔ THE CURRENCY BESIDE THE ĐỒNG PRICE FOR EACH LANGUAGE (owner 2026-12-02: "respective currency is picked when language is
 * selected — example russian vnd price alongside ruble"). Every live language, or tsc fails. English and Vietnamese stay on đồng,
 * which shows dollars beside it, as it always has. A language of many countries takes one; the reader can pick another.
 */
export const LANG_CURRENCY: Readonly<Record<Language, CurrencyCode>> = {
  en: 'VND', vi: 'VND', 'zh-Hans': 'CNY', ko: 'KRW', ja: 'JPY', ru: 'RUB', km: 'KHR', ms: 'MYR', th: 'THB', fr: 'EUR', hi: 'INR',
  'zh-Hant': 'TWD', fil: 'PHP', id: 'IDR', lo: 'LAK', de: 'EUR', pl: 'PLN', ta: 'INR', es: 'EUR', my: 'MMK', tr: 'TRY', ar: 'AED', he: 'ILS',
}

export const CURRENCY_CODES = CURRENCIES.map((c) => c.code)

/**
 * ONE FORMATTER PER CURRENCY, kept (2026-10-29). <Price>'s "≈ $" line calls formatMoney for EVERY viewer on every card
 * render, and a new Intl.NumberFormat is ~80x a cached one in V8: measured on the Android app's feed (4x CPU),
 * formatMoney was a top-ten JS self-time function — 84 ms on home and 162 ms on rentals per scroll run. A currency Intl
 * refuses throws here as it did inline (the caller falls back to VND), and is never kept.
 */
/** Printed as "PHP 4,000": their signs are not in the font subset (currencies.font-coverage.test.ts). */
const CODE_DISPLAY: ReadonlySet<string> = new Set(['PHP', 'LAK', 'PLN', 'MMK', 'TRY', 'AED', 'SAR', 'ILS'])
const MONEY_FORMATS = new Map<string, Intl.NumberFormat>()
function moneyFormat(currency: string): Intl.NumberFormat {
  let f = MONEY_FORMATS.get(currency)
  if (!f) {
    f = new Intl.NumberFormat('en-US', {
      style: 'currency',
      currency,
      maximumFractionDigits: 0,
      // Intl's English spells the ruble "RUB 6,300"; its own sign is in the font.
      currencyDisplay: currency === 'RUB' ? 'narrowSymbol' : CODE_DISPLAY.has(currency) ? 'code' : 'symbol',
    })
    MONEY_FORMATS.set(currency, f)
  }
  return f
}

/** A currency's mark as `formatMoney` prints it (Intl en-US): "$", "€", "₩", "CN¥"; a bare code gets a trailing space
 *  ("THB "). For a compact figure the formatter cannot draw — a map pin's "€1.7k" (listings-map.tsx pinLabel). */
export function currencyMark(currency: string): string {
  try {
    const mark = moneyFormat(currency).formatToParts(0).find((x) => x.type === 'currency')?.value
    return mark && !/^[A-Z]{3}$/.test(mark) ? mark : `${currency} `
  } catch {
    return `${currency} `
  }
}

/**
 * Format a VND amount in the chosen display currency. `rates` are "currency per
 * 1 VND" (from /api/fx). VND keeps the app's locale-aware suffix style
 * ("12,000,000 đ" en / "12.000.000 đ" vi — see vnd.ts); other currencies use
 * their native symbol via Intl (rounded to whole units — cleaner for marketplace
 * prices; a viewer who picked a foreign display currency gets its international
 * rendering regardless of UI language). Falls back to VND if the rate isn't
 * loaded yet.
 */
export function formatMoney(amountVnd: number, currency: string, rates: Record<string, number>, locale: MoneyLocale = 'en'): string {
  if (currency === 'VND' || currency === '₫') return formatMoneyFull(amountVnd, '₫', locale)
  const rate = rates[currency]
  if (!rate || !Number.isFinite(rate)) return formatMoneyFull(amountVnd, '₫', locale)
  try {
    return moneyFormat(currency).format(amountVnd * rate)
  } catch {
    return formatMoneyFull(amountVnd, '₫', locale)
  }
}
