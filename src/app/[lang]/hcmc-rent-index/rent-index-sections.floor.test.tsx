// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { renderToString } from 'react-dom/server'
import { LanguageProvider } from '@/context/language-context'
import { MIN_INDEXABLE_LISTINGS } from '@/lib/index-floor'
import { APARTMENT_BANDS, RENT_TYPES, type DistrictRow, type RentIndex, type Stats } from '@/lib/rent-index'
import { DistrictTable } from './rent-index-sections'

/**
 * ⛔ THE RENT INDEX LINKS A DISTRICT PAGE ONLY AT THE INDEXING FLOOR (SEO wave B, I1).
 *
 * Every row used to link `/c/rentals/<slug>`, including `can-gio` (one house on the 2026-09-27 CSV),
 * whose page is `noindex, follow` below 10 listings. The row's `total` is a subset of that page's
 * scope (the same curated spellings, homes only), so a row at the floor links a page at the floor;
 * below it the name stays, as plain text.
 */
const empty: Stats = { n: 0, median: null, p25: null, p75: null, nArea: 0, medianPerM2: null }
const district = (slug: string, name: string, nameEn: string, total: number): DistrictRow => ({
  slug, name, nameEn, partOf: null, total,
  cells: Object.fromEntries(RENT_TYPES.map((t) => [t, { ...empty, n: t === 'house' ? total : 0 }])) as DistrictRow['cells'],
  bands: Object.fromEntries(APARTMENT_BANDS.map((b) => [b, empty])) as DistrictRow['bands'],
})
const index: RentIndex = {
  rulesVersion: 3,
  computedAt: '2026-09-29T00:00:00.000Z',
  read: 0,
  used: 0,
  excluded: { notResidential: 0, notForRent: 0, currency: 0, unit: 0, belowBand: 0, aboveBand: 0, commercial: 0, crossPosted: 0 },
  cityWide: Object.fromEntries(RENT_TYPES.map((t) => [t, empty])) as RentIndex['cityWide'],
  cityBands: Object.fromEntries(APARTMENT_BANDS.map((b) => [b, empty])) as RentIndex['cityBands'],
  districts: [
    district('cu-chi', 'Củ Chi', 'Cu Chi District', MIN_INDEXABLE_LISTINGS - 1),
    district('can-gio', 'Cần Giờ', 'Can Gio District', 1),
    district('d7', 'Quận 7 (Phú Mỹ Hưng)', 'District 7 (Phu My Hung)', MIN_INDEXABLE_LISTINGS),
  ],
  unassigned: 0,
  sources: [],
}

const render = (lang: 'en' | 'vi') => {
  const el = document.createElement('div')
  el.innerHTML = renderToString(
    <LanguageProvider initialLang={lang} initialViDict={{}}>
      <DistrictTable index={index} lang={lang} locale={lang === 'vi' ? 'vi' : 'en'} />
    </LanguageProvider>,
  )
  return el
}

afterEach(() => { vi.unstubAllEnvs() })

describe('the rent index district table', () => {
  it.each(['en', 'vi'] as const)('%s: rent-check journey OFF (default): no row links to a rent-check state, the homes link stays', (lang) => {
    vi.stubEnv('NEXT_PUBLIC_RENT_CHECK_JOURNEY', '') // whatever the shell exports
    const el = render(lang)
    const doors = [...el.querySelectorAll('tbody a[rel~="nofollow"]')].map((a) => a.getAttribute('href') ?? '')
    expect(doors).toHaveLength(1)
    expect(doors[0]).toMatch(/^\/\?category=rentals&subcategory=apartment-rental&district=d7/)
    expect(el.innerHTML).not.toContain('hcmc-rent-check')
    expect([...el.querySelectorAll('tbody a:not([rel~="nofollow"])')].map((a) => a.getAttribute('href'))).toEqual(['/c/rentals/d7'])
  })
  it.each(['en', 'vi'] as const)('%s: links only the row at the floor, and keeps every name', (lang) => {
    vi.stubEnv('NEXT_PUBLIC_RENT_CHECK_JOURNEY', '1')
    const el = render(lang)
    const links = [...el.querySelectorAll('tbody a:not([rel~="nofollow"])')].map((a) => a.getAttribute('href'))
    expect(links).toEqual(['/c/rentals/d7'])
    // The rental journey's two doors (task 18) sit on the floor row only, and are nofollow: a calculator state / a filtered list is not a page.
    const doors = [...el.querySelectorAll('tbody a[rel~="nofollow"]')].map((a) => a.getAttribute('href') ?? '')
    expect(doors).toHaveLength(2)
    expect(doors[0]).toMatch(/hcmc-rent-check\?district=d7/)
    expect(doors[1]).toMatch(/^\/\?category=rentals&subcategory=apartment-rental&district=d7/)
    const rows = [...el.querySelectorAll('tbody th[scope="row"]')].map((th) => {
      const c = th.cloneNode(true) as HTMLElement
      c.querySelectorAll('span.flex').forEach((n) => n.remove()) // the journey's two doors are not part of the name
      return c.textContent?.trim() // the space that kept the name apart from its links
    })
    expect(rows).toEqual(
      lang === 'vi' ? ['Củ Chi', 'Cần Giờ', 'Quận 7 (Phú Mỹ Hưng)'] : ['Cu Chi District', 'Can Gio District', 'District 7 (Phu My Hung)'],
    )
  })
})
