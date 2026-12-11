import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * Intent words (2026-12-11): "house for rent" found 1 listing because almost no rental SAYS "for rent". The words leave the
 * text and choose the listing type — unless the reader picked a type — and the type gives way when it finds nothing
 * (resolveFeedFilters: "house for sale", where every house is for rent).
 */
const h = vi.hoisted(() => ({ empty: (_w: string): boolean => false }))
vi.mock('@/lib/db', () => ({
  db: {
    listing: {
      groupBy: vi.fn(async () => []),
      findFirst: vi.fn(async ({ where }: { where: unknown }) => (h.empty(JSON.stringify(where)) ? null : { id: 'x' })),
    },
    category: { findUnique: vi.fn(async () => null) },
  },
}))
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: any) => w,
  marketplaceListingScope: async () => ({}),
  teacherExclusion: async () => null,
}))
vi.mock('@/lib/serialize', () => ({ LISTING_CARD_SELECT: {}, serializeListingCard: (r: any) => r }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: any) => l }))

import { buildFeedFilters, resolveFeedFilters } from './feed-query'

const build = (qs: string, opts = {}) => buildFeedFilters(new URLSearchParams(qs), opts)
const types = (andFilters: unknown[]) => andFilters.flatMap((f) => (f && typeof f === 'object' && 'listingType' in f ? [(f as { listingType: unknown }).listingType] : []))

beforeEach(() => {
  h.empty = () => false
})

describe('buildFeedFilters — intent words in q', () => {
  it('"house for rent" searches "house" among the rentals', async () => {
    const f = await build(`q=${encodeURIComponent('house for rent')}`)
    expect(f.q).toBe('house')
    expect(f.intentScopeFromWords).toBe('rent')
    expect(types(f.andFilters)).toEqual(['rent'])
    expect(f.pgTextFilter).toEqual((await build('q=house')).pgTextFilter)
  })

  it('"rentals" alone browses the rentals; "teaching jobs" is "teaching" among the jobs', async () => {
    const a = await build('q=rentals')
    expect(a.q).toBeUndefined()
    expect(a.pgTextFilter).toBeNull()
    expect(types(a.andFilters)).toEqual(['rent'])
    const b = await build(`q=${encodeURIComponent('teaching jobs')}`)
    expect(b.q).toBe('teaching')
    expect(types(b.andFilters)).toEqual(['job'])
  })

  it('a picked type wins and the words still leave the text (opus: no AND on "for" and "rent" under a pick)', async () => {
    const f = await build(`q=${encodeURIComponent('house for rent')}&type=sell`)
    expect(f.q).toBe('house')
    expect(f.intentScopeFromWords).toBeNull()
    expect(types(f.andFilters)).toEqual(['sell'])
  })

  it('intentScope: false keeps the words out of the text and applies no type', async () => {
    const f = await build(`q=${encodeURIComponent('house for sale')}`, { intentScope: false })
    expect(f.q).toBe('house')
    expect(f.intentScopeFromWords).toBeNull()
    expect(types(f.andFilters)).toEqual([])
  })

  it('condition words beside intent words: the intent decides, no sale scope of their own', async () => {
    const f = await build(`q=${encodeURIComponent('used rentals')}`)
    expect(f.saleScopeFromWords).toBe(false)
    expect(types(f.andFilters)).toEqual(['rent'])
    // condition words alone are still the goods browse
    expect(types((await build('q=used')).andFilters)).toEqual(['sell'])
  })

  it('a query without intent words is untouched', async () => {
    const f = await build('q=iphone')
    expect(f.intentScopeFromWords).toBeNull()
    expect(types(f.andFilters)).toEqual([])
  })
})

describe('resolveFeedFilters — the type is a hint, never a wall', () => {
  it('serves the words unscoped when the scoped search finds nothing and the unscoped one finds something', async () => {
    h.empty = (w) => w.includes('"listingType":"sell"')
    const f = await resolveFeedFilters(new URLSearchParams({ q: 'house for sale' }))
    expect(f.q).toBe('house')
    expect(f.intentScopeFromWords).toBeNull()
    expect(types(f.andFilters)).toEqual([])
  })

  it('drops the type before the place: "house for sale phú nhuận" keeps Phú Nhuận (opus, commit gate)', async () => {
    h.empty = (w) => w.includes('"listingType":"sell"')
    const scoped = await buildFeedFilters(new URLSearchParams({ q: 'house for sale phú nhuận' }))
    expect(scoped.inferredDistrict).toBeTruthy()
    const f = await resolveFeedFilters(new URLSearchParams({ q: 'house for sale phú nhuận' }))
    expect(f.inferredDistrict).toBe(scoped.inferredDistrict)
    expect(f.intentScopeFromWords).toBeNull()
  })

  it('keeps the scope when it finds something, and when neither finds anything', async () => {
    expect((await resolveFeedFilters(new URLSearchParams({ q: 'house for rent' }))).intentScopeFromWords).toBe('rent')
    h.empty = () => true
    expect((await resolveFeedFilters(new URLSearchParams({ q: 'zzzz for sale' }))).intentScopeFromWords).toBe('sell')
  })
})
