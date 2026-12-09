import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * GET /api/agent-search (Netlify AXIS, 2026-12-10): paging reaches the search tool, and the answer carries a ready-to-fetch
 * "More:" line while more listings match. The search is the MCP tool's handler (mocked, with its real paging shape).
 */
const h = vi.hoisted(() => ({ handler: vi.fn() }))
vi.mock('@/app/api/mcp/search/tools', async () => {
  class SearchToolError extends Error { constructor(public code: string, message: string) { super(message) } }
  const { z } = await import('zod')
  const input = z.object({ q: z.string().optional(), lang: z.enum(['en', 'vi']).optional(), limit: z.number().optional(), offset: z.number().optional() })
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
