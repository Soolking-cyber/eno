import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PHONE_GUIDE_PATHS } from './phone-guides'
import { PHONE_GUIDE_RAW } from './phone-guides/content'
import type { PhoneGuideDoc } from './phone-guides/schema'

/**
 * ⛔ A GUIDE MUST NOT PROMISE WHAT THE PRICE PAGE NO LONGER SHOWS (second-hand focus, owner 2026-10-03).
 *
 * The iPhone price pages (/iphone-18-vietnam and its model pages) read SECOND-HAND listings only since the
 * new-goods catalogues were hidden; they quote Apple Vietnam's own prices as Apple's. Twenty-odd guide
 * paragraphs still sent readers there for "what Vietnamese retailers are asking today", "live retailer
 * prices" or prices "read from retailers' listings, not a press release" (review, 2026-10-03). This scans
 * every paragraph of every phone guide that links one of those pages for a claim of that shape, in
 * English and in Vietnamese. A source scan, because the guides are server components that import the DB.
 *
 * Two sources since 2026-12-15: a guide whose words are data (src/content/phone-guides/<slug>.json) is read from its JSON —
 * every paragraph AND every list item (a list item is a paragraph a reader reads too); the others still from their page.tsx.
 */
const PRICE_PAGE = /href="\/iphone-(18|duo)[a-z-]*"/
/** The same link in the JSON's inline grammar: `[text](/iphone-18-…)`. */
const PRICE_PAGE_INLINE = /\]\(\/iphone-(18|duo)[a-z-]*(#[a-z0-9-]+)?\)/
const RETAIL_CLAIM = /retailer|nhà bán lẻ|live (iPhone (18 )?)?price|live retailer|Live prices|giá thực tế|bảng giá niêm yết|press release|thông cáo/i

/** Every paragraph and list item of a JSON guide that links a price page. */
function jsonParagraphs(doc: PhoneGuideDoc): string[] {
  return doc.sections.flatMap((s) => s.blocks.flatMap((b) => (b.type === 'p' ? [b.text] : b.type === 'ul' ? b.items : []))).filter((t) => PRICE_PAGE_INLINE.test(t))
}

describe('phone guides — no retailer-price promise next to a link to the iPhone price pages', () => {
  for (const slug of PHONE_GUIDE_PATHS) {
    it(slug, () => {
      const raw = PHONE_GUIDE_RAW[slug] as PhoneGuideDoc | undefined
      if (raw) {
        for (const p of jsonParagraphs(raw)) expect(p, `${slug}.json`).not.toMatch(RETAIL_CLAIM)
        return
      }
      const src = readFileSync(`src/app/[lang]/${slug}/page.tsx`, 'utf8')
      const paragraphs = [...src.matchAll(/<P>([\s\S]*?)<\/P>/g)].map((m) => m[1]).filter((p) => PRICE_PAGE.test(p))
      for (const p of paragraphs) expect(p.replace(/\s+/g, ' '), `${slug}`).not.toMatch(RETAIL_CLAIM)
    })
  }

  it('the JSON scan is not vacuous: the JSON guides link the price pages from their prose', () => {
    const linking = Object.values(PHONE_GUIDE_RAW).flatMap((d) => jsonParagraphs(d as PhoneGuideDoc))
    expect(linking.length).toBeGreaterThanOrEqual(16)
    // …and a claim of the refused shape would be caught there.
    expect('Live prices from retailers: [the iPhone 18 price page](/iphone-18-vietnam).').toMatch(PRICE_PAGE_INLINE)
  })
})
