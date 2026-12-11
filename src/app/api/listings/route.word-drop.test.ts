import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * `GET /api/listings` answers a search still at ZERO after the spelling retry for FEWER of its words (2026-12-11: "womens
 * clothes", "sora skin lounge" found nothing) — through the spelling's own line (`correctedQuery`) and the same `spell=1` opt-in.
 * Mocks are route.spell.test.ts's: nothing reaches a database; `countForQuery` answers each word alone from `h.alone`.
 */

const h = vi.hoisted(() => ({
  totals: {} as Record<string, number>,
  prices: {} as Record<string, number[]>,
  correct: vi.fn(async (_q: string): Promise<string | null> => null),
  alone: {} as Record<string, number>,
  asked: [] as string[],
}))

vi.mock('@/lib/db', () => ({
  db: {
    listing: {
      findMany: vi.fn(async () => []),
      groupBy: vi.fn(async ({ where }: { where: { q?: string } }) =>
        (h.prices[where.q ?? ''] ?? []).map((price) => ({ price, _count: { _all: 1 } }))),
    },
  },
}))
vi.mock('./feed-query', () => {
  const filters = async (sp: URLSearchParams) => ({
    histogram: sp.get('histogram') === '1', where: { q: sp.get('q') ?? '' }, andFilters: [], pgTextFilter: null,
    subcategoryFilter: null, offset: 0, limit: 24, sort: 'recent', q: sp.get('q') ?? undefined, inferredDistrict: null,
  })
  return {
    idsFastPath: async () => null,
    buildFeedFilters: filters,
    resolveFeedFilters: filters,
    buildFeedOrderBy: () => [],
    getSubcategoryCounts: async () => [],
    countListingsCached: async (w: { q?: string }) => h.totals[w.q ?? ''] ?? 0,
    countForQuery: async (_sp: URLSearchParams, q: string) => { h.asked.push(q); return h.alone[q] ?? 0 },
    hiddenShopsParam: () => [],
  }
})
vi.mock('@/lib/core/related-rail', () => ({ relatedRail: async () => null, wantsRelatedRail: () => false }))
vi.mock('@/lib/spell-correct', () => ({ correctQuery: (q: string) => h.correct(q) }))
vi.mock('@/lib/taxonomy', () => ({ migrateLegacyCategoryParams: (p: URLSearchParams) => p }))
vi.mock('@/lib/client-ip', () => ({}))
vi.mock('@/lib/feed-diversity', () => ({ diversityAppliesTo: () => false, diversifyBySeller: (r: unknown[]) => r, sharedSeatsFor: () => true, goodsSeatsFor: () => false }))
vi.mock('@/lib/feed-window', () => ({}))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/serialize', () => ({ serializeListingCard: (r: unknown) => r, LISTING_CARD_SELECT: {} }))
vi.mock('@/lib/phone', () => ({}))
vi.mock('@/lib/publish-guard', () => ({ PublishBlockedError: class extends Error {} }))
vi.mock('@/lib/translate', () => ({ localizeListingTitles: async (l: unknown[]) => l }))
vi.mock('@/lib/handle', () => ({}))
vi.mock('@/lib/admin', () => ({}))
vi.mock('@/lib/enforcement', () => ({}))
vi.mock('@/lib/ratelimit', () => ({}))
vi.mock('@/lib/core/listings', () => ({}))
vi.mock('@/lib/facet-counts', () => ({ computeFacetCounts: async () => ({}), subcategoryDimension: () => ({}) }))
vi.mock('./semantic-rank', () => ({ semanticRank: async () => ({ semanticListings: null, semanticTotal: 0 }) }))
vi.mock('./keyword-rank', () => ({ keywordRank: async () => ({ keywordListings: null }) }))
vi.mock('./resolve-seller', () => ({}))
vi.mock('@/lib/publish-funnel', () => ({}))

import { NextRequest } from 'next/server'
import { GET } from './route'

const get = async (qs: string) => (await GET(new NextRequest(`https://eno.vn/api/listings?${qs}`))).json()

beforeEach(() => {
  h.totals = { clothes: 3, 'clothes for sale': 2, 'skin lounge': 0, skin: 17 }
  h.alone = { clothes: 3, 'clothes for sale': 2, skin: 17, sora: 1, lounge: 4 }
  h.asked = []
  h.prices = {}
  h.correct.mockReset()
  h.correct.mockImplementation(async () => null)
})

describe('GET /api/listings — a search still at zero is answered for fewer of its words', () => {
  it('"womens clothes" → the "clothes" set, said through correctedQuery', async () => {
    const body = await get(`q=${encodeURIComponent('womens clothes')}&spell=1&facets=0`)
    expect(body.total).toBe(3)
    expect(body.correctedQuery).toBe('clothes')
  })

  it('the scope words stay in the shorter query, so "Search instead" and later pages keep the scope', async () => {
    const body = await get(`q=${encodeURIComponent('womens clothes for sale')}&spell=1&facets=0`)
    expect(body.correctedQuery).toBe('clothes for sale')
    expect(h.asked).toEqual(['womens for sale', 'clothes for sale'])
  })

  it('rarest word first, at most two tries: "sora skin lounge" → "skin lounge" (0) → "skin"', async () => {
    const body = await get(`q=${encodeURIComponent('sora skin lounge')}&spell=1&facets=0`)
    expect(body.total).toBe(17)
    expect(body.correctedQuery).toBe('skin')
  })

  it('⛔ without spell=1 the zero is literal, and no word is even counted', async () => {
    const body = await get(`q=${encodeURIComponent('womens clothes')}&facets=0`)
    expect(body.total).toBe(0)
    expect(body.correctedQuery).toBeNull()
    expect(h.asked).toEqual([])
  })

  it('a spelling correction that finds rows wins; the words are not dropped', async () => {
    h.correct.mockImplementation(async () => 'skin')
    const body = await get(`q=${encodeURIComponent('skni lounge')}&spell=1&facets=0`)
    expect(body.correctedQuery).toBe('skin')
    expect(h.asked).toEqual([])
  })

  it('a query naming a district is never shortened; one word is never shortened', async () => {
    expect((await get(`q=${encodeURIComponent('womens quận 7')}&spell=1&facets=0`)).correctedQuery).toBeNull()
    expect((await get('q=japandi&spell=1&facets=0')).correctedQuery).toBeNull()
    expect(h.asked).toEqual([])
  })

  it('never serves a shorter query that now names a district ("sofa binh xyzw thanh" → never "sofa binh thanh")', async () => {
    h.alone = { 'sofa': 9, 'binh': 30, 'thanh': 30 }
    h.totals['sofa binh thanh'] = 5
    const body = await get(`q=${encodeURIComponent('sofa binh xyzw thanh')}&spell=1&facets=0`)
    expect(body.correctedQuery).toBeNull()
    expect(body.total).toBe(0)
  })

  it('a failed count keeps the zero rather than a 500', async () => {
    h.alone = new Proxy({}, { get: () => { throw new Error('db down') } }) as Record<string, number>
    const body = await get(`q=${encodeURIComponent('womens clothes')}&spell=1&facets=0`)
    expect(body.total).toBe(0)
    expect(body.correctedQuery).toBeNull()
  })
})
