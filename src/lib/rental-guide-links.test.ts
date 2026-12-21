import { describe, expect, it } from 'vitest'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import { guidesForCategory, type CategoryGuide } from './category-guides'
import { GUIDE_BASE, UNLISTED_GUIDES, liveGuides } from './guides/registry'
import { RENTAL_GUIDE_LIMIT, aboutHomes, rentalGuides } from './rental-guide-links'

const slugsOf = (gs: readonly CategoryGuide[]) => gs.map((g) => g.href.replace(/^\/(guides|huong-dan)\//, ''))
const handWritten = (lang: 'en' | 'vi') => guidesForCategory('rentals', lang, RENTAL_GUIDE_LIMIT)

describe('rentalGuides — the Guides block on /c/rentals and its HCMC place pages', () => {
  it('the hub leads with the four guides Google had not indexed, then the hand-written ones, in English', () => {
    const en = rentalGuides('en', { handWritten: handWritten('en') })
    expect(slugsOf(en).slice(0, 4)).toEqual(['serviced-apartment', 'studio-apartment', 'serviced-apartment-vs-apartment-ho-chi-minh-city', 'room-rental-contract-vietnam-template'])
    expect(en.map((g) => g.href)).toContain('/renting-an-apartment-vietnam-foreigner')
    expect(en).toHaveLength(RENTAL_GUIDE_LIMIT)
  })

  it('a Vietnamese page shows the Vietnamese pairs only — never an English guide beside them', () => {
    const vi = rentalGuides('vi', { handWritten: handWritten('vi') })
    expect(slugsOf(vi).slice(0, 3)).toEqual(['can-ho-dich-vu-tphcm-la-gi-gia-thue', 'can-ho-studio-la-gi-dien-tich-gia-thue', 'can-ho-dich-vu-hay-can-ho-thuong-tphcm'])
    expect(vi.length).toBeGreaterThan(0)
    for (const g of vi) {
      expect(g.lang).toBe('vi')
      expect(g.href.startsWith(`${GUIDE_BASE.vi}/`)).toBe(true)
    }
    // The hand-written guides are English: handed in, they still stay off a Vietnamese page.
    expect(rentalGuides('vi', { handWritten: handWritten('en') }).every((g) => g.lang === 'vi')).toBe(true)
  })

  it("a district page leads with its own guide, found from the place's spellings", () => {
    expect(slugsOf(rentalGuides('en', { district: 'd2' }))[0]).toBe('district-2-apartment-rents-ho-chi-minh-city')
    expect(slugsOf(rentalGuides('vi', { district: 'd2' }))[0]).toBe('gia-thue-can-ho-quan-2-tphcm-trung-vi')
    expect(slugsOf(rentalGuides('en', { district: 'binh-thanh' }))[0]).toBe('binh-thanh-apartment-rents-ho-chi-minh-city')
    // Thu Duc City takes in the old District 2 (its curated spellings), so its page links the District 2 rents.
    expect(slugsOf(rentalGuides('en', { district: 'thu-duc' }))).toContain('district-2-apartment-rents-ho-chi-minh-city')
  })

  it('whole words only: District 1 never gets District 12, and the reverse', () => {
    expect(slugsOf(rentalGuides('en', { district: 'd1' })).some((s) => /district-12/.test(s))).toBe(false)
    expect(slugsOf(rentalGuides('vi', { district: 'd1' })).some((s) => /quan-12/.test(s))).toBe(false)
    expect(slugsOf(rentalGuides('en', { district: 'd12' })).some((s) => /(^|-)district-1(-|$)/.test(s))).toBe(false)
  })

  it('only guides about renting a home: the car-with-driver guide that names District 2 and 7 stays off', () => {
    for (const d of ['d2', 'd7']) {
      expect(slugsOf(rentalGuides('vi', { district: d }))).not.toContain('thue-xe-co-tai-xe-quan-2-quan-7')
      expect(slugsOf(rentalGuides('en', { district: d }))).not.toContain('private-driver-and-car-rental-in-district-2-and-district-7')
    }
  })

  it('a Vietnamese guide with no English pair counts as a home guide only if its own slug names a home and no vehicle', () => {
    expect(aboutHomes({ slug: 'gia-thue-can-ho-quan-9-tphcm', lang: 'vi' })).toBe(true)
    expect(aboutHomes({ slug: 'thue-xe-co-tai-xe-quan-1', lang: 'vi' })).toBe(false)
    expect(aboutHomes({ slug: 'dich-vu-don-dep-quan-7', lang: 'vi' })).toBe(false)
    expect(aboutHomes({ slug: 'thue-xe-co-tai-xe-quan-2-quan-7', lang: 'vi', pair: 'private-driver-and-car-rental-in-district-2-and-district-7' })).toBe(false)
  })

  it('at most two of the place\'s own, then the general guides', () => {
    const d12 = slugsOf(rentalGuides('en', { district: 'd12' }))
    expect(d12.slice(0, 2).every((s) => /district-12/.test(s))).toBe(true)
    expect(d12[2]).toBe('serviced-apartment')
  })

  it('every link is a live, listed guide, at most RENTAL_GUIDE_LIMIT, none twice — on every curated place', () => {
    const live = new Set(liveGuides().map((e) => e.slug))
    for (const lang of ['en', 'vi'] as const) {
      for (const d of [undefined, ...DISTRICTS.filter((x) => x.slug !== 'all').map((x) => x.slug)]) {
        const gs = rentalGuides(lang, { district: d, handWritten: handWritten(lang) })
        expect(gs.length).toBeLessThanOrEqual(RENTAL_GUIDE_LIMIT)
        expect(new Set(gs.map((g) => g.href)).size).toBe(gs.length)
        for (const s of slugsOf(gs.filter((g) => g.href.startsWith(`${GUIDE_BASE[lang]}/`)))) {
          expect(live.has(s), `${lang} ${d ?? 'hub'} ${s}`).toBe(true)
          expect(UNLISTED_GUIDES.has(s)).toBe(false)
        }
      }
    }
  })

  it('a guide before its release day is not linked', () => {
    const early = new Date('2026-01-01T00:00:00Z')
    expect(rentalGuides('en', { district: 'd2', now: early })).toEqual([])
    expect(rentalGuides('en', { handWritten: handWritten('en'), now: early }).map((g) => g.href)).toEqual(handWritten('en').slice(0, RENTAL_GUIDE_LIMIT).map((g) => g.href))
  })
})
