import { describe, expect, it } from 'vitest'
import { NAMED_RENTAL_PARTNERS, RENTALS_FAQ, rentalsFaqJsonLd } from '@/lib/rentals-faq'
import { PARTNER_SOURCES } from '@/lib/partner-source-link'
import { POSTING_IS_FREE } from '@/lib/site-identity'
import { localizedHref } from '@/lib/lang-pinned'

describe('the rentals hub questions', () => {
  it('every question and answer is in English and Vietnamese, with no number that could go stale', () => {
    for (const f of RENTALS_FAQ) {
      expect(f.q.en && f.q.vi && f.a.en && f.a.vi).toBeTruthy()
      // Prices and counts live in the Rent Index (recalculated daily); a cached hub must state standing facts only. "11 languages" is the one count, a fixed fact.
      expect(f.a.en.replace('23 languages', '').replace('listings in 11,', '').replace('1-, 2- and 3-bedroom', '')).not.toMatch(/\d/)
      expect(f.a.vi.replace('23 ngôn ngữ', '').replace('11 ngôn ngữ', '').replace(/1, 2 và 3/, '')).not.toMatch(/\d/)
    }
  })

  it('is FAQPage JSON-LD in the page language, one Question per row', () => {
    const en = rentalsFaqJsonLd('en') as { '@type': string; inLanguage: string; url: string; mainEntity: { name: string; acceptedAnswer: { text: string } }[] }
    const vi = rentalsFaqJsonLd('vi') as typeof en
    expect(en['@type']).toBe('FAQPage')
    expect(en.mainEntity).toHaveLength(RENTALS_FAQ.length)
    expect(en.inLanguage).toBe('en')
    expect(en.url).toMatch(/\/c\/rentals$/)
    expect(vi.inLanguage).toBe('vi')
    // The Vietnamese address is whatever the site's own twin rule gives (/vi/c/rentals on the marketplace), never hand-built.
    expect(vi.url.endsWith(localizedHref('/c/rentals', 'vi'))).toBe(true)
    expect(vi.mainEntity[0].name).toBe(RENTALS_FAQ[0].q.vi)
    expect(en.mainEntity[3].acceptedAnswer.text).toBe(RENTALS_FAQ[3].a.en)
  })

  // ⛔ TRIPWIRES for the two standing claims the answers make (commit gate, opus): the day posting stops being free, or a named
  // agency leaves the partner registry, this fails and the copy has to change with it.
  it('says "free" only while posting is free', () => {
    const saysFree = RENTALS_FAQ.some((f) => /\bfree\b/i.test(f.a.en) || /miễn phí/.test(f.a.vi))
    expect(saysFree && !POSTING_IS_FREE).toBe(false)
  })

  it('names only agencies that are in the partner registry', () => {
    for (const key of NAMED_RENTAL_PARTNERS) expect(PARTNER_SOURCES[key], key).toBeDefined()
  })
})
