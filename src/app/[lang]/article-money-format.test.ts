/**
 * ⛔ AN ENGLISH GUIDE PRINTS ĐỒNG THE ENGLISH WAY: "2,480,000 đ", never a hand-typed "2.480.000 đ".
 *
 * Four English guides carried ~70 figures typed by hand in Vietnamese grouping, on a note claiming
 * đồng "always takes dot separators, per src/lib/vnd.ts" — which says the opposite: it groups by the
 * READER's language (vnd.ts, docs/design-language.md §7 "never hand-format numbers"). On an English
 * page "2.480.000" reads as two-point-four, the same page printed counts with commas, and every other
 * English price on the site is "2,480,000 đ" (L-NUMBERS, 2026-09-29). The figures now go through
 * vnd.ts; this keeps a new one from being typed back in.
 *
 * ⚠️ VIETNAMESE ARTICLES ARE EXEMPT, AND CORRECT: a page whose content root says `lang: 'vi'`
 * (thanh-ly-…, do-cu-…, ban-do-cu-…, dang-tin-…) groups with dots because its reader does.
 * An `alternate: { lang: 'vi', … }` link to a sibling is NOT that marker — it sits on English pages.
 *
 * ⚠️ THE PHONE GUIDES' WORDS ARE DATA SINCE 2026-12-15 (src/content/phone-guides/<slug>.json, rendered by PhoneGuidePage): their
 * page.tsx keeps only code, and the English ones' JSON is scanned here instead — every string in it. A phone guide's language is
 * its registry entry's (src/lib/phone-guides.ts), not a `lang:` line in its page.
 */
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { PHONE_GUIDES } from '@/lib/phone-guides'

const ROOT = 'src/app/[lang]'

function* pages(dir: string): Generator<string> {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) yield* pages(p)
    else if (/^page.*\.tsx$/.test(name)) yield p
  }
}

// Comments may quote the old spelling to explain it; only code and copy count.
const stripComments = (src: string) => src.replace(/\/\*[\s\S]*?\*\/|(^|[^:])\/\/[^\n]*/g, '$1')

/** A dot-grouped figure followed by "đ" or "₫", or opening a range ("3.980.000–7.800.000 đ"). The ₫ form and the model
 *  landing pages (ModelLanding) joined the scan 2026-10-26: the iPhone pages typed "38.999.000 ₫" in English FAQ copy. */
const DOT_GROUPED_MONEY = /\b\d{1,3}(?:\.\d{3})+(?:\s?[đ₫]|–)/g

/** A Vietnamese phone guide, by its folder: its page.tsx has no `lang:` line any more (PhoneGuidePage reads the registry). */
const viPhoneGuide = (p: string) => PHONE_GUIDES.some((g) => g.lang === 'vi' && p === join(ROOT, g.slug, 'page.tsx'))

const englishArticles = [...pages(ROOT)].filter((p) => {
  const src = readFileSync(p, 'utf8')
  return /\b(SeoArticle|SeoLanding|ModelLanding|PhoneGuidePage)\b/.test(src) && !/^\s{2}lang:\s*'vi',?\s*$/m.test(src) && !viPhoneGuide(p)
})

const PHONE_JSON = 'src/content/phone-guides'
/** The English phone guides whose words are data. */
const englishPhoneJson = readdirSync(PHONE_JSON)
  .filter((f) => f.endsWith('.json') && PHONE_GUIDES.find((g) => g.slug === f.slice(0, -5))?.lang === 'en')
  .map((f) => join(PHONE_JSON, f))

/** Every string in a JSON document (keys excluded). */
const strings = (v: unknown): string[] => (typeof v === 'string' ? [v] : Array.isArray(v) ? v.flatMap(strings) : v && typeof v === 'object' ? Object.values(v).flatMap(strings) : [])

describe('English guides format đồng through vnd.ts', () => {
  it('finds the English guides (the scan is not vacuous)', () => {
    expect(englishArticles).toEqual(
      expect.arrayContaining([
        join(ROOT, 'rental-deposit-vietnam/page.tsx'),
        join(ROOT, 'renting-an-apartment-vietnam-foreigner/page.tsx'),
        join(ROOT, 'secondhand-furniture-ho-chi-minh-city/page.tsx'),
        join(ROOT, 'moving-sales-vietnam/page.tsx'),
        join(ROOT, 'iphone-18-pro-vietnam/page.tsx'),
        join(ROOT, 'iphone-duo-vietnam/page.tsx'),
      ]),
    )
    expect(englishArticles).not.toContain(join(ROOT, 'thanh-ly-do-gia-dung-cu-tphcm/page.tsx'))
    expect(englishArticles).not.toContain(join(ROOT, 'hoan-thue-vat-mua-dien-thoai/page.tsx'))
    // The English phone guides' words: eight JSON files, the VAT refund one among them (it prints "2,000,000 ₫").
    expect(englishPhoneJson).toEqual(expect.arrayContaining([join(PHONE_JSON, 'vat-refund-phone-vietnam.json'), join(PHONE_JSON, 'best-place-to-buy-iphone-vietnam.json')]))
    expect(englishPhoneJson.length).toBeGreaterThanOrEqual(8)
    expect(englishPhoneJson).not.toContain(join(PHONE_JSON, 'hoan-thue-vat-mua-dien-thoai.json'))
  })

  it.each(englishArticles)('%s has no hand-typed Vietnamese-grouped amount', (file) => {
    const hits = stripComments(readFileSync(file, 'utf8')).match(DOT_GROUPED_MONEY) ?? []
    expect(hits).toEqual([])
  })

  it.each(englishPhoneJson)('%s has no hand-typed Vietnamese-grouped amount', (file) => {
    const hits = strings(JSON.parse(readFileSync(file, 'utf8'))).flatMap((t) => t.match(DOT_GROUPED_MONEY) ?? [])
    expect(hits).toEqual([])
  })

  it('the JSON scan catches a Vietnamese-grouped amount (and leaves the English one alone)', () => {
    expect(strings({ a: ['at least 2.000.000 ₫'], b: { c: 'at least 2,000,000 ₫' } }).flatMap((t) => t.match(DOT_GROUPED_MONEY) ?? [])).toEqual(['2.000.000 ₫'])
  })
})
