import { describe, expect, it, vi } from 'vitest'

vi.mock('server-only', () => ({}))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true }) }))
vi.mock('@/lib/db', () => ({ db: { listing: { findMany: async () => [] } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/brand', () => ({ matchBrand: async () => null, categoryHasBrand: () => true }))
vi.mock('@/lib/brand-category', () => ({ dominantCategory: async () => null }))

const { GET } = await import('./route')

describe('GET /api/search/resolve', () => {
  it('every query without a match answers { brand: null }, not only the first', async () => {
    for (const q of ['zzzz', 'yyyy', 'x']) {
      const res = await GET(new Request(`https://eno.vn/api/search/resolve?q=${q}`))
      expect(res.status).toBe(200)
      expect(await res.json()).toEqual({ brand: null })
    }
  })
})
