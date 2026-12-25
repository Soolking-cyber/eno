import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ search: vi.fn(), detail: vi.fn(), args: [] as unknown[] }))
vi.mock('@/app/api/mcp/search/tools', () => {
  class SearchToolError extends Error { constructor(readonly code: string, m: string) { super(m) } }
  return {
    SearchToolError,
    SEARCH_TOOLS_BY_NAME: new Map([
      ['search_listings', { handler: (a: unknown) => { h.args.push(a); return h.search(a) } }],
      ['get_listing_details', { handler: (a: { id: string }) => h.detail(a, SearchToolError) }],
    ]),
  }
})
const { serviceDocument, listOfferings, getOffering, OdpError, AD_OFFERING_ID } = await import('./service')

const row = (id: string, extra: Record<string, unknown> = {}) => ({
  id, title: `Phone ${id}`, price: 12_000_000, condition: 'used', location: 'Thảo Điền', district: 'Quận 2', city: 'Hồ Chí Minh',
  image: `https://eno.vn/img/${id}.webp`, url: `https://eno.vn/listings/${id}`, ...extra,
})
const u = (q = '') => new URL(`https://eno.vn/api/odp/offerings${q}`)

beforeEach(() => { h.search.mockReset(); h.detail.mockReset(); h.args.length = 0 })

describe('ODP Service Document (draft-01 §Service Document)', () => {
  it('has every required member, list-offerings + get-offering open to all, and nothing it must not carry', () => {
    const d = serviceDocument() as Record<string, any>
    for (const k of ['odp_version', 'name', 'description', 'language', 'localizations', 'operations', 'http']) expect(d, k).toHaveProperty(k)
    expect(d.odp_version).toBe('1.0')
    expect([...d.name].length).toBeLessThanOrEqual(128)
    expect([...d.description].length).toBeLessThanOrEqual(1024)
    expect(d.localizations).toContain(d.language)
    expect(d.operations).toEqual([{ name: 'list-offerings', authentication: 'not-required' }, { name: 'get-offering', authentication: 'not-required' }])
    expect(d.http.endpoint_base).toMatch(/^\/[^/?]/)
    expect(d).not.toHaveProperty('web_url')
    expect(d).not.toHaveProperty('protocols') // discovery only: no payment protocol ODP would read as open
    expect(JSON.stringify(d)).not.toMatch(/USDC|x402|crypto|buy ads/i)
    expect(['image/png', 'image/svg+xml', 'image/webp']).toContain(d.branding.icon.type)
    expect(['image/png', 'image/svg+xml', 'image/webp']).toContain(d.branding.logo.type)
    expect(d.mcp[0]).toMatchObject({ type: 'streamable-http' })
    expect(JSON.stringify(d).length).toBeLessThan(65_536)
  })
})

describe('list-offerings', () => {
  it('page one: the ad offering first, then goods for sale as terse items priced in đồng; a next link that reads back', async () => {
    h.search.mockResolvedValue({ listings: [row('a'), row('b', { price: 0 }), row('c')], next_offset: 3 })
    const page = await listOfferings(u('?limit=3')) as { odp_version: string; items: Record<string, unknown>[]; next?: string }
    expect(page.odp_version).toBe('1.0')
    expect(page.items.map((i) => i.id)).toEqual([AD_OFFERING_ID, 'a', 'c']) // no unpriced row
    expect(page.items[1]).toEqual({ id: 'a', name: 'Phone a', price: { type: 'fixed', amount: '12000000', currency: 'VND' }, images: [{ src: 'https://eno.vn/img/a.webp' }] })
    expect(h.args[0]).toMatchObject({ type: 'sell', price_min: 1, offset: 0 })
    // `next` is a same-origin path, followed unchanged
    expect(page.next).toMatch(/^\/api\/odp\/offerings\?cursor=/)
    h.search.mockResolvedValue({ listings: [row('d')], next_offset: null })
    const two = await listOfferings(new URL(`https://eno.vn${page.next}`)) as { items: { id: string }[]; next?: string }
    expect(h.args.at(-1)).toMatchObject({ offset: 3 })
    expect(two.items.map((i) => i.id)).toEqual(['d']) // the ad only on page one
    expect(two).not.toHaveProperty('next') // the last page has none
  })

  it('a commission listing carries its label, terse, full and alone; no other does', async () => {
    h.search.mockResolvedValue({ listings: [row('a', { sponsored: true }), row('b', { sponsored: false })], next_offset: null })
    for (const q of ['?limit=5', '?representation=full&limit=5']) {
      const { items } = await listOfferings(u(q)) as { items: Record<string, unknown>[] }
      expect(items[1]).toMatchObject({ id: 'a', sponsored: true })
      expect(items[2]).not.toHaveProperty('sponsored')
    }
    h.detail.mockResolvedValue({ listing: { ...row('a', { sponsored: true }), images: [], description: 'd', listing_type: 'sell', status: 'active' } })
    expect(await getOffering('a')).toMatchObject({ id: 'a', sponsored: true })
  })

  it('full items carry odp_version and web_url; terse never actions', async () => {
    h.search.mockResolvedValue({ listings: [row('a')], next_offset: null })
    const full = await listOfferings(u('?representation=full&limit=5')) as { items: Record<string, unknown>[] }
    expect(full.items[1]).toMatchObject({ odp_version: '1.0', id: 'a', web_url: 'https://eno.vn/listings/a' })
    for (const i of full.items) expect(i).not.toHaveProperty('actions')
  })

  it('refuses a bad limit, an unknown or repeated representation, and a foreign cursor (400 INVALID_REQUEST)', async () => {
    for (const q of ['?limit=0', '?limit=101', '?limit=abc', '?representation=pretty', '?representation=terse&representation=full', '?cursor=nope']) {
      await expect(listOfferings(u(q)), q).rejects.toMatchObject({ status: 400, code: 'INVALID_REQUEST' })
    }
    await expect(listOfferings(u('?limit=0'))).rejects.toBeInstanceOf(OdpError)
  })

  it('⛔ `?limit=1` walks forward: the ad alone on page one, then the listings — never the same page again', async () => {
    h.search.mockImplementation(async (a: { offset: number; limit: number }) => ({ listings: [row(`x${a.offset}`)], next_offset: a.offset + 1 }))
    const one = await listOfferings(u('?limit=1')) as { items: { id: string }[]; next: string }
    expect(one.items.map((i) => i.id)).toEqual([AD_OFFERING_ID])
    const two = await listOfferings(new URL(`https://eno.vn${one.next}`)) as { items: { id: string }[]; next: string }
    expect(two.items.map((i) => i.id)).toEqual(['x0'])
    expect(two.next).not.toBe(one.next)
  })

  it('a search page that does not move forward, or refuses, ends the list (no loop, no 500)', async () => {
    h.search.mockResolvedValue({ listings: [row('a')], next_offset: 0 })
    const stuck = await listOfferings(u('?limit=50')) as { items: unknown[]; next?: string }
    expect(h.args).toHaveLength(1)
    expect(stuck).not.toHaveProperty('next')
    const { SearchToolError } = await import('@/app/api/mcp/search/tools')
    h.search.mockRejectedValue(new (SearchToolError as unknown as new (c: string, m: string) => Error)('invalid', 'offset too large'))
    const refused = await listOfferings(u('?limit=5')) as { items: { id: string }[]; next?: string }
    expect(refused.items.map((i) => i.id)).toEqual([AD_OFFERING_ID])
    expect(refused).not.toHaveProperty('next')
  })

  it('a page reads at most two search pages, whatever the limit (1..100 accepted; fewer rows, with next)', async () => {
    h.search.mockImplementation(async (a: { offset: number; limit: number }) => ({ listings: Array.from({ length: a.limit }, (_, i) => row(`x${a.offset + i}`)), next_offset: a.offset + a.limit }))
    const page = await listOfferings(u('?limit=100')) as { items: unknown[]; next?: string }
    expect(h.args).toHaveLength(2)
    expect(page.items.length).toBeLessThanOrEqual(41)
    expect(page.next).toBeDefined()
  })
})

describe('get-offering', () => {
  it('the ad offering, and a live listing for sale as a full Offering', async () => {
    const ad = await getOffering(AD_OFFERING_ID) as Record<string, any>
    expect(ad).toMatchObject({ odp_version: '1.0', id: 'eno-ads', price: { type: 'starting_at', amount: '99000', currency: 'VND' } })
    expect(ad.description).toContain("99,000 đ for 7 days")
    expect(ad.description).not.toMatch(/USDC|x402|crypto/i)
    h.detail.mockResolvedValue({ listing: { ...row('a'), images: Array.from({ length: 20 }, (_, i) => `https://eno.vn/img/${i}.webp`), description: 'Seller text', listing_type: 'sell', status: 'active' } })
    const o = await getOffering('a') as Record<string, any>
    expect(o).toMatchObject({ odp_version: '1.0', id: 'a', name: 'Phone a', description: 'Seller text', web_url: 'https://eno.vn/listings/a', price: { type: 'fixed', amount: '12000000', currency: 'VND' } })
    expect(o.images).toHaveLength(16)
  })

  it('anything else is not found: a rental, a hidden listing, a bad id', async () => {
    h.detail.mockResolvedValue({ listing: { ...row('r'), images: [], description: 'x', listing_type: 'rent', status: 'active' } })
    expect(await getOffering('r')).toBeNull()
    h.detail.mockImplementation(async (_: unknown, E: new (c: string, m: string) => Error) => { throw new E('not_found', 'x') })
    expect(await getOffering('gone')).toBeNull()
    expect(await getOffering('..')).toBeNull()
    expect(await getOffering('a/b')).toBeNull()
  })
})
