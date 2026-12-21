import { describe, expect, it, vi } from 'vitest'
import { portableAgo, portableCompact, portableDate } from './portable-words'
import { intlLocale } from './langs'
import { timeAgo } from '@/lib/types'
import { compactVnd, hugeVnd } from '@/lib/vnd'

// Node has every locale's data (full ICU), so it is the reference for the hand-written words. ⚠️ If a Node upgrade changes a CLDR word,
// this fails: copy the new word in. The marks Intl puts between words (no-break, word-break) are not words.
const plain = (s: string) => s.replace(/[​⁠]/g, '').replace(/[  ]/g, ' ').trim()
const UNITS = ['minute', 'hour', 'day', 'month', 'year'] as const

// ⛔ NODE'S CLDR IS THE REFERENCE, SO THIS BLOCK RUNS ON NODE (2026-12-21). The words were copied from Node's CLDR 48, close to
// what browsers ship. Bun 1.5 carries ICU 79 (CLDR 49: Tamil short millions "1M", not "1மி") and on macOS Apple's ICU, so under
// Bun this would compare the table to another CLDR. CI runs this file on Node in its own step (ci.yml "…on Node").
describe.skipIf(!!process.versions.bun)('the words a browser may not have are exactly CLDR’s', () => {
  it.each(['km', 'lo', 'my', 'ta', 'zh-Hant'])('%s: "ago"', (lang) => {
    const rtf = new Intl.RelativeTimeFormat(lang === 'my' ? 'my-u-nu-latn' : lang, { numeric: 'auto', style: 'short' })
    expect(portableAgo(lang, 0, 'second')).toBe(plain(rtf.format(0, 'second')))
    for (const u of UNITS) for (const n of [1, 2, 3, 11, 29, 59]) expect(`${u} ${n}: ${portableAgo(lang, n, u)}`).toBe(`${u} ${n}: ${plain(rtf.format(-n, u))}`)
  })

  it.each(['km', 'lo', 'my', 'ta'])('%s: millions and billions', (lang) => {
    const of = (d: 'short' | 'long', f: number) => new Intl.NumberFormat(intlLocale(lang), { notation: 'compact', compactDisplay: d, maximumFractionDigits: f })
    for (const n of [1e6, 1.5e6, 9.999e6, 1.2e7, 2.799e7, 1.25e8, 9.99999e8]) expect(compactVnd(n, lang)).toBe(`${plain(of('short', 5).format(n))} đ`)
    for (const n of [1e9, 1.25e9, 9.5e9]) expect(hugeVnd(n, lang)).toBe(`${plain(of('long', 6).format(n))} đ`)
  })

  it.each([['km', 'long'], ['km', 'short'], ['lo', 'long'], ['lo', 'short'], ['my', 'long'], ['my', 'short'], ['ar', 'long'], ['ar', 'short'], ['ta', 'short'], ['ru', 'short'], ['hi', 'short']] as const)('%s: %s dates', (lang, month) => {
    for (let m = 1; m <= 12; m++) {
      const of = (o: Intl.DateTimeFormatOptions) => plain(new Intl.DateTimeFormat(intlLocale(lang), { ...o, month, timeZone: 'UTC' }).format(Date.UTC(2026, m - 1, 14)))
      expect(portableDate(lang, { y: 2026, m, d: 14 }, month)).toBe(of({ day: 'numeric', year: 'numeric' }))
      // Russian's month alone with a year is another word ("март 2026 г."), which every browser has.
      expect(portableDate(lang, { y: 2026, m }, month)).toBe(lang === 'ru' ? null : of({ year: 'numeric' }))
      expect(portableDate(lang, { m, d: 14 }, month)).toBe(of({ day: 'numeric' }))
    }
  })

  it('leaves every language whose data is the same on both sides to Intl', () => {
    expect(portableAgo('ru', 4, 'hour')).toBeNull()
    expect(portableCompact('ru', 5e6, 'short')).toBeNull()
    expect(portableDate('de', { y: 2026, m: 1, d: 4 }, 'long')).toBeNull()
    expect(portableAgo('constructor', 4, 'hour')).toBeNull()
  })
})

describe('without the locale data (Chrome), the page still reads as the server wrote it', () => {
  it('never asks Intl for these languages', () => {
    const ask = vi.spyOn(Intl, 'RelativeTimeFormat').mockImplementation(() => { throw new Error('asked Intl') })
    try {
      const now = Date.UTC(2026, 11, 15, 12)
      expect(timeAgo(new Date(now - 4 * 3600e3).toISOString(), 'km', now)).toBe('4 ម៉ោងមុន')
      expect(timeAgo(new Date(now - 4 * 3600e3).toISOString(), 'ta', now)).toBe('4 ம. முன்')
      expect(timeAgo(new Date(now - 40 * 86400e3).toISOString(), 'lo', now)).toBe('ເດືອນແລ້ວ')
    } finally { ask.mockRestore() }
  })
})
