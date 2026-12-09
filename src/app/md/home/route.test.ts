import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * GET /md/home — the markdown `/` (next.config.ts rewrites an Accept: text/markdown request here, query string kept).
 * Netlify AXIS, 2026-12-10: a filtered home URL answered the site summary with no listing. A filtered URL now answers
 * the feed's listings for the explorer's own request; the unfiltered `/` stays llms.txt byte for byte.
 */
const h = vi.hoisted(() => ({ build: vi.fn(), limited: false }))
vi.mock('@/app/api/listings/feed-payload', () => ({ buildFeedPayload: h.build }))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: vi.fn(async () => ({ success: !h.limited })) }))
vi.mock('@/lib/client-ip', () => ({ clientIp: () => '203.0.113.9' }))

const card = (i: number) => ({ id: `c${i}`, title: `2-bedroom apartment ${i} · District 2`, titleVi: null, price: 20000000 + i, priceUnit: 'VND/month', location: 'Quận 2', city: 'Hồ Chí Minh', listingType: 'rent', subcategorySlug: 'apartment-rental', isSponsored: false, category: { slug: 'rentals' } })
const AXIS = 'category=rentals&district=d2&homes=1&attr_bedrooms=2&subcategory=apartment-rental'
const get = async (qs: string) => {
  const { GET } = await import('./route')
  return GET(new Request(`https://eno.vn/md/home?${qs}`))
}

// The route and the summary it re-serves are heavy to load cold; load them once, before any test's clock starts.
beforeAll(async () => {
  await import('./route')
  await import('@/app/llms.txt/route')
}, 60_000)

beforeEach(() => {
  h.limited = false
  h.build.mockReset()
  h.build.mockImplementation(async (p: URLSearchParams) => {
    const offset = Number(p.get('offset')), limit = Number(p.get('limit'))
    return { body: { total: 45, listings: Array.from({ length: Math.max(0, Math.min(limit, 45 - offset)) }, (_, i) => card(offset + i)) }, cacheControl: '', histogram: false }
  })
})

describe('GET /md/home', () => {
  it('the AXIS URL lists its listings from the explorer\'s own feed request, with a Next page', async () => {
    const res = await get(`lang=en&${AXIS}`)
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('text/markdown; charset=utf-8')
    expect(res.headers.get('cache-control')).toBe('no-store')
    const [params, opts] = h.build.mock.calls[0] as [URLSearchParams, unknown]
    expect(Object.fromEntries(params)).toEqual({ subcategory: 'apartment-rental', category: 'rentals', district: 'd2', sort: 'newest', attr_bedrooms: '2', limit: '20', offset: '0', facets: '0' })
    expect(opts).toEqual({ noAi: true })
    const text = await res.text()
    expect(text).toContain('45 live listings match; the first 20:')
    expect(text).toContain('## 2-bedroom apartment 0 · District 2')
    expect(text).toMatch(/- Source: https:\/\/[^/]+\/listings\/c0/)
    expect(text).toMatch(/Next page: https:\/\/[^ ]+\/\?category=rentals&district=d2&homes=1&attr_bedrooms=2&subcategory=apartment-rental&page=2\n/)
  })

  it('page 3 is the last: offset 40, no Next page', async () => {
    const text = await (await get(`${AXIS}&page=3`)).text()
    expect((h.build.mock.calls[0][0] as URLSearchParams).get('offset')).toBe('40')
    expect(text).toContain('45 live listings match; 41–45:')
    expect(text).not.toContain('Next page:')
  })

  it('the unfiltered home is still llms.txt byte for byte, and never reads the feed', async () => {
    const llms = await (await (await import('@/app/llms.txt/route')).GET()).text()
    for (const qs of ['', 'lang=en', 'lang=vi&view=map']) expect(await (await get(qs)).text(), qs).toBe(llms)
    expect(h.build).not.toHaveBeenCalled()
  })

  it('the teachers view is a pointer: no feed read, no profile listed', async () => {
    const text = await (await get('category=teachers&district=d7')).text()
    expect(text).toContain('Teacher profiles are people, not listings')
    expect(h.build).not.toHaveBeenCalled()
  })

  it('a filtered request is rate-limited; a failed feed is a 503, never the summary posing as an answer', async () => {
    h.limited = true
    expect((await get(AXIS)).status).toBe(429)
    h.limited = false
    vi.spyOn(console, 'error').mockImplementation(() => {})
    h.build.mockRejectedValueOnce(new Error('db down'))
    const res = await get(AXIS)
    expect(res.status).toBe(503)
    expect(res.headers.get('cache-control')).toBe('no-store')
  })
})
