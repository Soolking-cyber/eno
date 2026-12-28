import { describe, expect, it } from 'vitest'
import { SITE_NAME } from '@/lib/edition'
import { withinResult } from '@/lib/site-identity'
import { guideContent } from './content'
import { GUIDE_SEARCH, withoutPastYear } from './search-titles'

describe('what Google shows for a library guide (owner, 2026-12-20)', () => {
  it.each(Object.entries(GUIDE_SEARCH))('%s: the guide says it, and a result shows all of it', (slug, t) => {
    const text = JSON.stringify(guideContent(slug))
    for (const s of t.says) expect(text, s).toContain(s)
    const shown = withinResult(`${t.title} | ${SITE_NAME}`, t.description ?? '')
    expect(shown.title.startsWith(t.title)).toBe(true)
    if (t.description) expect(shown.description).toBe(t.description)
  })

  /** Titles whose subject is the year: a car's model year, one year's holidays, one school year's fees (renamed with the guide's next yearly update). */
  const YEAR = ['2008-toyota-camry-for-sale', 'vietnam-public-holidays-2027', 'ngay-nghi-le-viet-nam-2027-tet', 'international-schools-in-ho-chi-minh-city']

  it('no two guides share a name, and none names a year unless the year is its subject', () => {
    const titles = Object.values(GUIDE_SEARCH).map((t) => t.title.toLowerCase())
    expect(new Set(titles).size).toBe(titles.length)
    for (const [slug, t] of Object.entries(GUIDE_SEARCH)) if (!YEAR.includes(slug)) expect(t.title, slug).not.toMatch(/20\d\d/)
  })
})

describe('a year in brackets leaves a title when it is over (owner, 2026-12-29)', () => {
  const dec = new Date('2026-12-31T16:59:00Z'), jan = new Date('2026-12-31T17:01:00Z') // 23:59 and 00:01 in Vietnam
  it.each([
    ['Rents by district (2026)', 'Rents by district'],
    ['Go Vap apartment rent (December 2026)', 'Go Vap apartment rent'],
    ['Giá thuê căn hộ Tân Phú (tháng 12/2026)', 'Giá thuê căn hộ Tân Phú'],
    ['胡志明市租金（2026年12月）', '胡志明市租金'],
  ])('%s', (title, bare) => {
    expect(withoutPastYear(title, dec)).toBe(title)
    expect(withoutPastYear(title, jan)).toBe(bare)
  })
  it.each(['International school fees (2026-27)', 'School fees (2026-2027)', 'Tet holidays (2027)', 'Average Salary in Vietnam (2026): by City and Job', '2008 Camry (11 cars)'])('%s stays', (title) => {
    expect(withoutPastYear(title, jan)).toBe(title)
  })
})
