import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * GET /api/agent-search (Netlify AXIS, 2026-12-10): paging reaches the search tool, and the answer carries a ready-to-fetch
 * "More:" line while more listings match. The search is the MCP tool's handler (mocked, with its real paging shape).
 */
const h = vi.hoisted(() => ({ handler: vi.fn() }))
vi.mock('@/app/api/mcp/search/tools', async () => {
  class SearchToolError extends Error { constructor(public code: string, message: string) { super(message) } }
  const { z } = await import('zod')
  const input = z.object({
    q: z.string().optional(), lang: z.enum(['en', 'vi']).optional(), limit: z.number().optional(), offset: z.number().optional(),
    type: z.enum(['sell', 'rent', 'job', 'wanted']).optional(), category: z.string().optional(), price_min: z.number().optional(),
    price_max: z.number().optional(), sort: z.enum(['best', 'recent', 'price-low', 'price-high']).optional(),
  })
  return { SearchToolError, SEARCH_TOOLS_BY_NAME: new Map([['search_listings', { handler: h.handler, input }]]) }
})
vi.mock('@/lib/ratelimit', () => ({ rateLimit: vi.fn(async () => ({ success: true })) }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.9' }))
vi.mock('@/app/md/markdown-response', () => ({ SITE_ORIGIN: 'https://eno.vn' }))

const rows = (n: number, from = 0) => Array.from({ length: n }, (_, i) => ({ title: `iPhone 15 Pro ${from + i}`, url: `https://eno.vn/listings/p${from + i}`, price: 17000000 }))
const get = async (qs: string) => {
  const { GET } = await import('./route')
  const res = await GET(new Request(`https://eno.vn/api/agent-search?${qs}`))
  return { status: res.status, text: await res.text() }
}

// The route pulls in the guide registry, heavy to load cold: load it once, before any test's clock starts.
beforeAll(async () => {
  await import('./route')
}, 60_000)

beforeEach(() => {
  h.handler.mockReset()
  h.handler.mockImplementation(async (args: { offset: number; limit: number }) => ({ total: 62, listings: rows(Math.max(0, Math.min(args.limit, 62 - args.offset)), args.offset), next_offset: args.offset + args.limit < 62 ? args.offset + args.limit : null, capped: false }))
})

describe('GET /api/agent-search — paging', () => {
  it('the first page: ten listings and a More link to page 2', async () => {
    const { status, text } = await get('q=iPhone%2015%20Pro')
    expect(status).toBe(200)
    expect(h.handler).toHaveBeenCalledWith({ q: 'iPhone 15 Pro', lang: 'en', limit: 10, offset: 0 })
    expect(text).toContain('62 live listings match; the first 10:')
    expect(text).toContain('More: https://eno.vn/api/agent-search?q=iPhone%2015%20Pro&page=2')
  })

  it('page=7 asks the tool from offset 60 and is the last page; offset/limit work too; `query` stands for q', async () => {
    const last = await get('q=iPhone%2015%20Pro&page=7')
    expect(h.handler).toHaveBeenLastCalledWith({ q: 'iPhone 15 Pro', lang: 'en', limit: 10, offset: 60 })
    expect(last.text).toContain('62 live listings match; 61–62:')
    expect(last.text).not.toContain('\nMore: ')
    const byOffset = await get('query=iPhone%2015%20Pro&offset=20&limit=20')
    expect(h.handler).toHaveBeenLastCalledWith({ q: 'iPhone 15 Pro', lang: 'en', limit: 20, offset: 20 })
    expect(byOffset.text).toContain('More: https://eno.vn/api/agent-search?q=iPhone%2015%20Pro&offset=40&limit=20')
  })

  it('an offset past the pages the tool serves is answered with the tool\'s own sentence, not "no match"', async () => {
    const { SearchToolError } = await import('@/app/api/mcp/search/tools')
    h.handler.mockRejectedValueOnce(new SearchToolError('invalid_input', 'This search pages through the first 220 results only.'))
    const { status, text } = await get('q=iphone&offset=500')
    expect(status).toBe(200)
    expect(text).toContain('This search pages through the first 220 results only.')
    expect(text).not.toContain('No live listings')
  })
})

describe('GET /api/agent-search — words read as filters (Netlify AXIS, 2026-12-10, vi-rent)', () => {
  it('"phòng trọ quận 7 dưới 6 triệu giá rẻ": rentals, ≤ 6M, cheapest first, the district as words — and says so', async () => {
    const q = encodeURIComponent('phòng trọ quận 7 dưới 6 triệu giá rẻ')
    const { text } = await get('q=' + q)
    expect(h.handler).toHaveBeenCalledWith({ q: 'quận 7', category: 'rentals', price_max: 6_000_000, sort: 'price-low', lang: 'vi', limit: 10, offset: 0 })
    expect(text).toContain(`Read as: rentals · up to 6,000,000 đ · cheapest first; words searched: "quận 7". As plain words instead: https://eno.vn/api/agent-search?q=${q}&raw=1`)
    // The page's own More link keeps the words: read again, they read the same.
    expect(text).toContain(`More: https://eno.vn/api/agent-search?q=${q}&page=2`)
  })

  it('words that are all read leave no q: the filters alone are browsed', async () => {
    await get('q=' + encodeURIComponent('cho thuê phòng trọ giá rẻ'))
    expect(h.handler).toHaveBeenCalledWith({ type: 'rent', category: 'rentals', sort: 'price-low', lang: 'vi', limit: 10, offset: 0 })
  })

  it('Vietnamese is told by any of its marks, not only its own letters', async () => {
    for (const q of ['bàn gỗ', 'xe máy', 'nhà', 'máy tính', 'áo dài', 'xe máy'.normalize('NFD')]) {
      await get('q=' + encodeURIComponent(q) + '&raw=1')
      expect(h.handler).toHaveBeenLastCalledWith(expect.objectContaining({ lang: 'vi' }))
    }
    for (const q of ['café', 'café tables', 'crème']) {
      await get('q=' + encodeURIComponent(q) + '&raw=1')
      expect(h.handler).toHaveBeenLastCalledWith(expect.objectContaining({ lang: 'en' }))
    }
  })

  it('a plain query reads nothing and says nothing', async () => {
    const { text } = await get('q=iPhone%2015%20Pro')
    expect(text).not.toContain('Read as:')
  })

  it('fields given in the URL are used as given, nothing is read, and the More link carries them', async () => {
    const { text } = await get('q=' + encodeURIComponent('studio dưới 3 triệu') + '&price_max=6000000&type=rent')
    expect(h.handler).toHaveBeenCalledWith({ q: 'studio dưới 3 triệu', price_max: 6_000_000, type: 'rent', lang: 'vi', limit: 10, offset: 0 })
    expect(text).not.toContain('Read as:')
    expect(text).toContain('More: https://eno.vn/api/agent-search?q=studio%20d%C6%B0%E1%BB%9Bi%203%20tri%E1%BB%87u&type=rent&price_max=6000000&page=2')
  })

  it('a field the tool refuses is said with a 400, not searched as "nothing matches"', async () => {
    const { status, text } = await get('q=studio&price_max=6%2C000%2C000&type=Rent')
    expect(status).toBe(400)
    expect(text).toContain('These search fields are not valid')
    expect(text).toContain('price_max')
    expect(text).toContain('type')
    expect(h.handler).not.toHaveBeenCalled()
  })

  it('raw=1 searches the words as typed', async () => {
    await get('q=' + encodeURIComponent('cho thuê phòng quận 7') + '&raw=1')
    expect(h.handler).toHaveBeenCalledWith({ q: 'cho thuê phòng quận 7', lang: 'vi', limit: 10, offset: 0 })
  })

  it('a close match keeps the fields, and its More link carries them as state (never words read again)', async () => {
    h.handler.mockImplementation(async (args: { q?: string; offset: number; limit: number }) =>
      args.q === 'studio thao dien' ? { total: 0, listings: [], next_offset: null, capped: false }
        : { total: 30, listings: rows(10, 100), next_offset: 10, capped: false })
    const { text } = await get('q=' + encodeURIComponent('studio thao dien under 6 million'))
    expect(h.handler).toHaveBeenNthCalledWith(1, { q: 'studio thao dien', price_max: 6_000_000, lang: 'en', limit: 10, offset: 0 })
    expect(h.handler).toHaveBeenNthCalledWith(2, expect.objectContaining({ price_max: 6_000_000, offset: 0 }))
    expect(text).toMatch(/More close matches: https:\/\/eno\.vn\/api\/agent-search\?q=[^&\n]+&price_max=6000000&page=2/)
  })

  it('a close match with nothing read links with raw=1, so dropping words cannot create a reading', async () => {
    h.handler.mockImplementation(async (args: { q?: string; offset: number; limit: number }) =>
      args.q === 'iPhone 15 Pro blue' ? { total: 0, listings: [], next_offset: null, capped: false }
        : { total: 30, listings: rows(10, 100), next_offset: 10, capped: false })
    const { text } = await get('q=iPhone%2015%20Pro%20blue')
    expect(text).toMatch(/More close matches: https:\/\/eno\.vn\/api\/agent-search\?q=[^&\n]+&raw=1&page=2/)
  })
})
