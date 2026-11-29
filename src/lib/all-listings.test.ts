import { describe, expect, it, vi } from 'vitest'

vi.mock('@/lib/db', () => ({ db: {} }))
vi.mock('@/lib/sitemap', () => ({ submittedListingWhere: async () => ({}) }))

import { ALL_LISTINGS_MAX_PAGES, allListingsHref, allListingsPageCount, parseAllListingsPage } from './all-listings'

describe('/all-listings paging', () => {
  it('takes page 2..MAX only — page 1 is the plain URL, so /all-listings/1 is not a page', () => {
    expect(parseAllListingsPage('2')).toBe(2)
    expect(parseAllListingsPage('59')).toBe(59)
    expect(parseAllListingsPage(String(ALL_LISTINGS_MAX_PAGES))).toBe(ALL_LISTINGS_MAX_PAGES)
    for (const bad of ['1', '0', '01', '-2', '2.5', 'abc', '', String(ALL_LISTINGS_MAX_PAGES + 1), '99999']) {
      expect(parseAllListingsPage(bad)).toBeNull()
    }
  })

  it('always has a first page, and never more than MAX', () => {
    expect(allListingsPageCount(0)).toBe(1)
    expect(allListingsPageCount(200)).toBe(1)
    expect(allListingsPageCount(201)).toBe(2)
    expect(allListingsPageCount(11_794)).toBe(59)
    expect(allListingsPageCount(10_000_000)).toBe(ALL_LISTINGS_MAX_PAGES)
  })

  it('links page 1 as the plain URL', () => {
    expect(allListingsHref(1)).toBe('/all-listings')
    expect(allListingsHref(7)).toBe('/all-listings/7')
  })
})
