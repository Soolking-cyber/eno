import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// The listing and brand reads (the facts and the partner policies) run on a real Postgres (src/test/pg8.ts,
// docs/prisma8-move.md) THROUGH THE REAL EDITION SCOPE (`scopedListingWhere`, marketplace edition — the one built and
// deployed): the visa desk's row and a teacher row sit among the search's hits and must get neither facts nor a policy.
// The scope is the real function behind a spy, so the tests also see what each read asked it for. The search tool, the ad
// checks and the log stay stand-ins; ad-item.ts's own Prisma 7 read reads the same database.
const h = vi.hoisted(() => ({
  searchArgs: [] as unknown[], search: vi.fn(), detail: vi.fn(), adCheck: vi.fn(),
  db7: undefined as unknown,
  realScoped: undefined as unknown as typeof import('@/lib/edition-scope').scopedListingWhere,
}))

vi.mock('@/lib/edition', async (orig) => ({ ...(await orig<typeof import('@/lib/edition')>()), IS_SERVICES: false, IS_MARKETPLACE: true, EDITION: 'marketplace' }))
vi.mock('@/lib/visa-shop', () => ({ VISA_SHOP_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('@/lib/trips/dm-thread', () => ({ TRIP_DESK_OWNER_EMAILS: ['visa@desk.test'] }))
vi.mock('react', async (orig) => ({ ...(await orig<typeof import('react')>()), cache: <F,>(f: F) => f }))
vi.mock('@/lib/db', () => ({ db: h.db7 }))
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
vi.mock('@/lib/edition-scope', async (orig) => {
  const real = await orig<typeof import('@/lib/edition-scope')>()
  h.realScoped = real.scopedListingWhere
  return { ...real, scopedListingWhere: vi.fn(real.scopedListingWhere) }
})
vi.mock('@/lib/ads/book', () => ({ checkAdListing: h.adCheck }))
vi.mock('@/lib/log', () => ({ logError: vi.fn() }))

vi.mock('@/app/api/mcp/search/tools', () => {
  class SearchToolError extends Error { constructor(readonly code: string, m: string) { super(m) } }
  return {
    SearchToolError,
    SEARCH_TOOLS_BY_NAME: new Map([
      ['search_listings', { handler: (a: unknown) => { h.searchArgs.push(a); return h.search(a) } }],
      ['get_listing_details', { handler: (a: { id: string }) => h.detail(a, SearchToolError) }],
    ]),
  }
})

type Catalog = typeof import('./catalog')
// Imported once `h.db7` is set: the edition scope's own reads and ad-item.ts bind `@/lib/db` at import.
let ucpProfile: Catalog['ucpProfile'], ucpSearch: Catalog['ucpSearch'], ucpLookup: Catalog['ucpLookup'], ucpProduct: Catalog['ucpProduct']
let UcpRequestError: Catalog['UcpRequestError'], UCP_SEARCH: Catalog['UCP_SEARCH'], UCP_LOOKUP: Catalog['UCP_LOOKUP']
let scoped: ReturnType<typeof vi.mocked<typeof import('@/lib/edition-scope').scopedListingWhere>>

const row = (id: string, extra: Record<string, unknown> = {}) => ({
  id, title: `Phone ${id}`, price: 12_000_000, price_unit: 'VND', negotiable: true, listing_type: 'sell', condition: 'used',
  location: 'Thảo Điền', district: 'Quận 2', city: 'Hồ Chí Minh', category: 'electronics', subcategory: 'phones-tablets',
  image: `https://eno.vn/img/${id}.webp`, posted_at: '2026-11-27T00:00:00.000Z', sponsored: false, url: `https://eno.vn/listings/${id}`, ...extra,
})

const CPS = 'cmt78nvif0000gpq48kvzmxjw' // CellphoneS
const HAGA = 'ed20fff4-0ba5-4ee4-a032-743d9c7cdd4d'
const DESK = '00000000-0000-4000-8000-000000000001'

/** The listings table holds exactly these rows (`over` per row: seller, brand, model, attributes, category). */
async function listings(...rows: [string, Record<string, unknown>?][]) {
  const { db7 } = await pg8()
  await db7.listing.deleteMany({})
  await db7.listing.createMany({
    data: rows.map(([id, over]) => ({
      id, sellerId: 'shop', categoryId: 'electronics', title: `Phone ${id}`, description: 'd', price: 12_000_000, location: 'l', city: 'c', images: '[]',
      verified: true, status: 'active', ...over,
    })),
  })
}

beforeAll(async () => {
  const { db7, reset } = await pg8()
  await reset()
  h.db7 = db7
  vi.stubEnv('HIDDEN_DESK_OWNER_EMAILS', undefined)
  vi.stubEnv('MARKETPLACE_ALLOWED_OWNER_EMAILS', undefined)
  ;({ ucpProfile, ucpSearch, ucpLookup, ucpProduct, UcpRequestError, UCP_SEARCH, UCP_LOOKUP } = await import('./catalog'))
  scoped = vi.mocked((await import('@/lib/edition-scope')).scopedListingWhere)
  await db7.profile.create({ data: { id: DESK, email: 'visa@desk.test' } })
  await db7.seller.createMany({
    data: [{ id: 'shop', name: 'Shop' }, { id: 's1', name: 'S1' }, { id: CPS, name: 'CellphoneS' }, { id: HAGA, name: 'HAGA Smartech' }, { id: 'desk', name: 'Visa desk', ownerId: DESK }],
  })
  await db7.category.createMany({
    data: ['electronics', 'vehicles', 'teachers'].map((slug) => ({ id: slug, name: slug, nameVi: slug, slug, icon: 'i', color: 'c' })),
  })
  await db7.brand.createMany({
    data: [
      { slug: 'apple', name: 'Apple', normalized: 'apple' }, { slug: 'honda', name: 'Honda', normalized: 'honda' },
      { slug: 'samsung', name: 'Samsung', normalized: 'samsung' },
    ],
  })
}, 60_000)
afterAll(async () => {
  vi.unstubAllEnvs()
  await (await pg8()).close()
})

beforeEach(async () => {
  h.searchArgs.length = 0
  h.search.mockReset()
  h.detail.mockReset()
  h.adCheck.mockReset()
  scoped.mockClear()
  scoped.mockImplementation(h.realScoped)
  await listings()
})

describe('UCP profile', () => {
  it('declares the shopping service over REST and MCP, the catalog and checkout capabilities, and VietQR for ads only (2026-08-25)', () => {
    const p = ucpProfile()
    expect(p.ucp.version).toBe('2026-08-25')
    expect(p.ucp.services['dev.ucp.shopping'][0]).toMatchObject({ transport: 'rest', schema: 'https://ucp.dev/2026-08-25/services/shopping/rest.openapi.json' })
    expect(p.ucp.services['dev.ucp.shopping'][0].endpoint).toMatch(/\/api\/ucp$/)
    expect(Object.keys(p.ucp.capabilities).sort()).toEqual(['dev.ucp.shopping.checkout', UCP_LOOKUP, UCP_SEARCH].sort())
    expect(p.ucp.capabilities['dev.ucp.shopping.checkout'][0]).toMatchObject({ version: '2026-08-25', schema: 'https://ucp.dev/2026-08-25/schemas/shopping/checkout.json' })
    expect(p.ucp.services['dev.ucp.shopping'][1]).toMatchObject({ transport: 'mcp', schema: 'https://ucp.dev/2026-08-25/services/shopping/mcp.openrpc.json' })
    expect(p.ucp.services['dev.ucp.shopping'][1].endpoint).toBe(`${p.ucp.services['dev.ucp.shopping'][0].endpoint}/mcp`)
    expect(Object.keys(p.ucp.payment_handlers)).toEqual(['vn.eno.vietqr'])
    expect(p.ucp.payment_handlers['vn.eno.vietqr'][0]).toMatchObject({ id: 'eno_vietqr', available_instruments: [{ type: 'vietqr_transfer' }], config: { item_id_prefix: 'ad:' } })
  })
})

describe('catalog search', () => {
  it('searches goods for sale only, maps rows to products in whole đồng, and pages with an opaque cursor', async () => {
    h.search.mockResolvedValue({ total: 31, listings: [row('a'), row('b', { sponsored: true })], next_offset: 10 })
    const out = await ucpSearch({ query: 'iphone', filters: { categories: ['Electronics'], price: { max: 15_000_000 } }, pagination: { limit: 10 } })
    expect(h.searchArgs[0]).toMatchObject({ q: 'iphone', type: 'sell', category: 'electronics', price_min: 1, price_max: 15_000_000, limit: 10, offset: 0 })
    expect(out.ucp).toEqual({ version: '2026-08-25', status: 'success', capabilities: { [UCP_SEARCH]: [{ version: '2026-08-25' }] } })
    const p = out.products[0]
    expect(p).toMatchObject({ id: 'a', title: 'Phone a', price_range: { min: { amount: 12_000_000, currency: 'VND' }, max: { amount: 12_000_000, currency: 'VND' } } })
    expect(p.description.plain.length).toBeGreaterThan(0)
    expect(p.variants).toHaveLength(1)
    expect(p.variants[0]).toMatchObject({ id: 'a', price: { amount: 12_000_000, currency: 'VND' }, availability: { available: true } })
    expect(out.products[1].tags).toEqual(['used', 'negotiable', 'sponsored'])
    expect(out.pagination).toMatchObject({ has_next_page: true, total_count: 31 })
    // The cursor reads back as the next offset.
    h.search.mockResolvedValue({ total: 31, listings: [row('c')], next_offset: null })
    const next = await ucpSearch({ pagination: { cursor: out.pagination.cursor } })
    expect(h.searchArgs[1]).toMatchObject({ offset: 10 })
    expect(next.pagination).toEqual({ has_next_page: false, total_count: 31 })
  })

  it('caps the page at 20, refuses a bad limit or a foreign cursor, and says when a category is unknown', async () => {
    h.search.mockResolvedValue({ total: 0, listings: [], next_offset: null })
    await ucpSearch({ pagination: { limit: 500 } })
    expect(h.searchArgs[0]).toMatchObject({ limit: 20 })
    await expect(ucpSearch({ pagination: { limit: 0 } })).rejects.toBeInstanceOf(UcpRequestError)
    await expect(ucpSearch({ pagination: { cursor: 'not-ours' } })).rejects.toBeInstanceOf(UcpRequestError)
    const out = await ucpSearch({ filters: { categories: ['Spaceships'] } })
    expect(out.messages?.[0]).toMatchObject({ type: 'info', code: 'not_found' })
    // A next page past the cursor's range is no next page (never a cursor that would be refused).
    h.search.mockResolvedValue({ total: 900, listings: [row('x')], next_offset: 220 })
    expect((await ucpSearch({})).pagination).toEqual({ has_next_page: false, total_count: 900 })
    // A row without a positive price is never published.
    h.search.mockResolvedValue({ total: 2, listings: [row('free', { price: 0 }), row('ok')], next_offset: null })
    expect((await ucpSearch({})).products.map((p) => p.id)).toEqual(['ok'])
  })
})

describe("a partner shop's own return policy (owner 2026-11-28)", () => {
  it('search: partner products name the shop with a refund_policy link; one return policy per shop over its products', async () => {
    h.search.mockResolvedValue({ total: 4, listings: [row('a'), row('b'), row('c'), row('d')], next_offset: null })
    await listings(['a'], ['b', { sellerId: CPS }], ['c', { sellerId: HAGA }], ['d', { sellerId: CPS }], ['e', { sellerId: CPS }]) // e: not a hit
    const out = await ucpSearch({ query: 'phone' })
    // Only partner sellers are asked for: no other seller's id is read — and the read goes through the edition scope.
    const asked = scoped.mock.calls.map(([w]) => w as { id: { in: string[] }; sellerId?: { in: string[] } }).find((w) => w.sellerId)!
    expect(asked.id).toEqual({ in: ['a', 'b', 'c', 'd'] })
    expect(asked.sellerId!.in).toContain(CPS)
    expect(asked.sellerId!.in).not.toContain('shop')
    expect(out.products[0].variants[0]).not.toHaveProperty('seller')
    expect(out.products[1].variants[0].seller).toEqual({ name: 'CellphoneS', links: [{ type: 'refund_policy', url: 'https://cellphones.com.vn/tos?part=refund-policy', title: 'CellphoneS return policy' }] })
    expect(out.policies).toEqual([
      expect.objectContaining({ type: 'dev.ucp.shopping.policy.return', url: 'https://cellphones.com.vn/tos?part=refund-policy', applies_to: ['$.products[1]', '$.products[3]'] }),
      expect.objectContaining({ type: 'dev.ucp.shopping.policy.return', url: 'https://hagasmartech.com/chinh-sach-doi-tra-hang-va-hoan-tien', applies_to: ['$.products[2]'] }),
    ])
    expect(out.policies![0].description.plain).toMatch(/CellphoneS's own policy/)
  })

  it('no partner product, no policies member; product and lookup point at their own nodes', async () => {
    await listings(['a'], ['p', { sellerId: HAGA }])
    h.search.mockResolvedValue({ total: 1, listings: [row('a')], next_offset: null })
    expect(await ucpSearch({})).not.toHaveProperty('policies')
    h.detail.mockResolvedValue({ listing: { ...row('p'), images: [], status: 'active', description: 'x' } })
    const one = (await ucpProduct({ id: 'p' })).body as { product: { variants: { seller?: { name: string } }[] }; policies: { applies_to: string[] }[] }
    expect(one.product.variants[0].seller?.name).toBe('HAGA Smartech')
    expect(one.policies[0].applies_to).toEqual(['$.product'])
    const many = await ucpLookup({ ids: ['p'] })
    expect(many.policies?.[0]).toMatchObject({ applies_to: ['$.products[0]'] })
    // In Vietnamese when the agent asks in Vietnamese.
    const vi = await ucpLookup({ ids: ['p'], context: { language: 'vi-VN' } })
    expect(vi.policies?.[0].description.plain).toMatch(/^Bán bởi HAGA Smartech: đổi trả/)
    expect(vi.products[0].variants[0]).toMatchObject({ seller: { links: [{ title: 'Chính sách đổi trả của HAGA Smartech' }] } })
  })

  it('a failed partner read still returns the products, without policies', async () => {
    await listings(['a', { sellerId: CPS }]) // a partner row: only the failure keeps its policy out
    h.search.mockResolvedValue({ total: 1, listings: [row('a')], next_offset: null })
    scoped.mockImplementation(async (w, o) => { if ((w as { sellerId?: unknown }).sellerId) throw new Error('pool exhausted'); return h.realScoped(w, o) })
    const out = await ucpSearch({})
    expect(out.products.map((p) => p.id)).toEqual(['a'])
    expect(out).not.toHaveProperty('policies')
  })
})

describe("eno.vn's own ad product (ad:<listingId>)", () => {
  const live = (id: string) => ({ listing: { ...row(id), listing_type: 'rent', images: [`https://eno.vn/img/${id}.webp`], status: 'active', description: 'x' } })

  it('lookup: the product id features the week, a variant id is exact; only variants a request named, each with inputs', async () => {
    await listings(['L1', { sellerId: 's1' }])
    h.detail.mockImplementation(async ({ id }: { id: string }) => live(id))
    h.adCheck.mockResolvedValue({ ok: true })
    const out = await ucpLookup({ ids: ['ad:L1', 'ad:L1:quarter'] })
    expect(out.products).toHaveLength(1)
    const p = out.products[0] as unknown as { id: string; variants: { id: string; price: { amount: number }; inputs: unknown[] }[] }
    expect(p.id).toBe('ad:L1')
    expect(p.variants.map((v) => [v.id, v.price.amount, v.inputs])).toEqual([
      ['ad:L1:week', 99_000, [{ id: 'ad:L1', match: 'featured' }]],
      ['ad:L1:quarter', 899_000, [{ id: 'ad:L1:quarter', match: 'exact' }]],
    ])
    // One eligibility read for the listing, with its own shop.
    expect(h.adCheck).toHaveBeenCalledTimes(1)
    expect(h.adCheck).toHaveBeenCalledWith('L1', 's1')
  })

  it('a listing eno.vn may not show or advertise is not_found, and its title is never printed', async () => {
    h.detail.mockImplementation(async (_: unknown, E: new (c: string, m: string) => Error) => { throw new E('not_found', 'x') })
    const hidden = await ucpLookup({ ids: ['ad:DESK:week'] })
    expect(hidden.products).toEqual([])
    expect(hidden.messages).toEqual([{ type: 'info', code: 'not_found', content: 'ad:DESK:week' }])
    await listings(['VISA', { sellerId: 's1' }])
    h.detail.mockImplementation(async ({ id }: { id: string }) => live(id))
    h.adCheck.mockResolvedValue({ ok: false, status: 403, code: 'ads_not_allowed' })
    expect((await ucpProduct({ id: 'ad:VISA' })).body).toMatchObject({ ucp: { status: 'error' }, messages: [{ code: 'not_found' }] })
  })

  it('catalog/product returns all three periods', async () => {
    await listings(['L1', { sellerId: 's1' }])
    h.detail.mockImplementation(async ({ id }: { id: string }) => live(id))
    h.adCheck.mockResolvedValue({ ok: true })
    const body = (await ucpProduct({ id: 'ad:L1', context: { language: 'vi' } })).body as { product: { title: string; variants: { id: string }[] } }
    expect(body.product.variants.map((v) => v.id)).toEqual(['ad:L1:week', 'ad:L1:month', 'ad:L1:quarter'])
    expect(body.product.title).toBe('Quảng cáo trên eno.vn: Phone L1')
  })
})

describe('catalog lookup and product', () => {
  const full = (id: string, extra: Record<string, unknown> = {}) => ({ listing: { ...row(id), images: [`https://eno.vn/img/${id}.webp`], status: 'active', description: 'Seller text', ...extra } })

  it('returns what it finds with its input correlation, and names the rest as info not_found', async () => {
    h.detail.mockImplementation(async ({ id }: { id: string }, E: new (c: string, m: string) => Error) => {
      if (id === 'gone') throw new E('not_found', 'x')
      if (id === 'flat') return full(id, { listing_type: 'rent' })
      return full(id)
    })
    const out = await ucpLookup({ ids: ['a', 'gone', 'flat', 'a'] })
    expect(out.products.map((p) => p.id)).toEqual(['a'])
    expect(out.products[0].variants[0].inputs).toEqual([{ id: 'a', match: 'exact' }])
    expect(out.products[0].description).toEqual({ plain: 'Seller text' })
    expect(out.messages).toEqual([{ type: 'info', code: 'not_found', content: 'gone' }, { type: 'info', code: 'not_found', content: 'flat' }])
    await expect(ucpLookup({ ids: [] })).rejects.toBeInstanceOf(UcpRequestError)
  })

  it('a product that is not a live listing for sale is a UCP error at HTTP 200', async () => {
    h.detail.mockImplementation(async (_: unknown, E: new (c: string, m: string) => Error) => { throw new E('not_found', 'x') })
    const out = await ucpProduct({ id: 'nope' })
    expect(out.status).toBe(200)
    expect(out.body).toMatchObject({ ucp: { status: 'error' }, messages: [{ type: 'error', code: 'not_found', severity: 'unrecoverable' }] })
    h.detail.mockResolvedValue(full('ok'))
    expect((await ucpProduct({ id: 'ok' })).body).toMatchObject({ ucp: { status: 'success' }, product: { id: 'ok' } })
  })
})

const EAN = '4006381333931' // a valid EAN-13 (check digit 1)

describe('what an agent filters on: condition, brand, place, category, barcode (owner 2026-12-06)', () => {
  it('a search product carries the condition tag, metadata, the category path + Google id, a real GTIN and alt text', async () => {
    await listings(['a', { brandSlug: 'apple', model: 'iPhone 15 Pro', attributes: JSON.stringify({ gtin: EAN }) }], ['b', { brandSlug: 'samsung' }])
    h.search.mockResolvedValue({ total: 1, listings: [row('a')], next_offset: null })
    const p = (await ucpSearch({ query: 'iphone' })).products[0] as Record<string, any>
    expect(p.tags).toEqual(['used', 'negotiable'])
    expect(p.categories).toEqual([{ value: 'Electronics > Phones', taxonomy: 'merchant' }, { value: '267', taxonomy: 'google_product_category' }])
    expect(p.metadata).toEqual({
      condition: 'used', brand: 'Apple', model: 'iPhone 15 Pro',
      location: { area: 'Thảo Điền', district: 'Quận 2', city: 'Hồ Chí Minh', country: 'VN' },
      negotiable: true, posted_at: '2026-11-27T00:00:00.000Z',
    })
    expect(p.variants[0].barcodes).toEqual([{ type: 'GTIN', value: EAN }])
    expect(p.media).toEqual([{ type: 'image', url: 'https://eno.vn/img/a.webp', alt_text: 'Phone a' }])
    // The facts read is scoped like every public listing read, and asks only for these ids.
    expect(scoped.mock.calls.map(([w]) => w)).toContainEqual({ id: { in: ['a'] } })
  })

  it('states no guessed fact: no condition when none was given, the seller\'s own words untagged, no barcode from a bad number', async () => {
    await listings(
      ['n', { brandSlug: null, model: null, attributes: JSON.stringify({ gtin: '1234567890123', sku: 'CPS-778' }) }],
      ['g', { brandSlug: null, model: null, attributes: null }],
    )
    h.search.mockResolvedValue({ total: 2, listings: [row('n', { condition: null, negotiable: false }), row('g', { condition: 'Good' })], next_offset: null })
    const [n, g] = (await ucpSearch({})).products as Record<string, any>[]
    expect(n.tags).toEqual([])
    expect(n.metadata.condition).toBeUndefined()
    expect(n.metadata.brand).toBeUndefined()
    expect(n.metadata).not.toHaveProperty('mpn')
    expect(n.variants[0].barcodes).toBeUndefined()
    expect(g.metadata.condition).toBe('Good')
    expect(g.tags).toEqual(['negotiable'])
  })

  it('like new is its own word; an importer\'s MPN is sent and a model that is only the MPN fallback is not repeated', async () => {
    await listings(['l', { brandSlug: 'honda', model: 'Vision 2022', attributes: JSON.stringify({ mpn: 'BJ18A-RD' }) }])
    h.search.mockResolvedValue({ total: 1, listings: [row('l', { condition: 'like_new', category: 'vehicles', subcategory: null })], next_offset: null })
    const p = (await ucpSearch({})).products[0] as Record<string, any>
    expect(p.tags[0]).toBe('like_new')
    expect(p.metadata).toMatchObject({ condition: 'like_new', brand: 'Honda', model: 'Vision 2022', mpn: 'BJ18A-RD' })
    expect(p.categories).toEqual([{ value: 'Vehicles', taxonomy: 'merchant' }, { value: '888', taxonomy: 'google_product_category' }])
  })

  it('a contact line typed into the model never leaves the site', async () => {
    await listings(['c', { brandSlug: 'apple', model: 'iPhone 15\nLiên hệ Zalo 0909 123 456', attributes: null }])
    h.search.mockResolvedValue({ total: 1, listings: [row('c')], next_offset: null })
    const p = (await ucpSearch({})).products[0] as Record<string, any>
    expect(p.metadata.model).toBe('iPhone 15')
    expect(JSON.stringify(p)).not.toContain('0909')
  })

  it('Vietnamese requests get the Vietnamese category path', async () => {
    h.search.mockResolvedValue({ total: 1, listings: [row('v')], next_offset: null })
    const p = (await ucpSearch({ context: { language: 'vi-VN' } })).products[0] as Record<string, any>
    expect(p.categories[0]).toEqual({ value: 'Điện tử > Điện thoại', taxonomy: 'merchant' })
  })

  it('a failed facts read degrades: the products still go out, without brand or barcode', async () => {
    await listings(['d', { brandSlug: 'apple', attributes: JSON.stringify({ gtin: EAN }) }]) // only the failure keeps these out
    scoped.mockImplementation(async (w, o) => { if (!(w as { sellerId?: unknown }).sellerId) throw new Error('db down'); return h.realScoped(w, o) })
    h.search.mockResolvedValue({ total: 1, listings: [row('d')], next_offset: null })
    const p = (await ucpSearch({})).products[0] as Record<string, any>
    expect(p.id).toBe('d')
    expect(p.metadata.brand).toBeUndefined()
    expect(p.metadata.condition).toBe('used')
    expect(p.variants[0].barcodes).toBeUndefined()
  })

  it('lookup and product carry the same fields from the detail read', async () => {
    await listings(['ok', { brandSlug: 'apple', model: 'iPhone 15 Pro', attributes: JSON.stringify({ barcode: EAN }) }])
    h.detail.mockResolvedValue({ listing: { ...row('ok'), images: ['https://eno.vn/1.webp', 'https://eno.vn/2.webp'], status: 'active', description: 'Full text' } })
    const l = (await ucpLookup({ ids: ['ok'] })).products[0] as Record<string, any>
    expect(l.metadata).toMatchObject({ brand: 'Apple', model: 'iPhone 15 Pro', condition: 'used' })
    expect(l.variants[0].barcodes).toEqual([{ type: 'GTIN', value: EAN }])
    expect(l.media.map((m: { alt_text: string }) => m.alt_text)).toEqual(['Phone ok', 'Phone ok (2)'])
    const one = (await ucpProduct({ id: 'ok' })).body.product as Record<string, any>
    expect(one.metadata.brand).toBe('Apple')
    expect(one.categories[1]).toEqual({ value: '267', taxonomy: 'google_product_category' })
  })
})

describe('the facts and policy reads on a real Postgres: the edition scope, and Prisma 7 parity', () => {
  /** The ORIGINAL Prisma 7 reads (before the port), on the same rows through the same real scope. */
  async function original7(ids: string[]) {
    const { db7: db } = await pg8()
    const { feedIdentifiers } = await import('@/lib/product-feed')
    const { stripMarkdown } = await import('@/lib/strip-md')
    const { redactContact } = await import('@/lib/vehicle-rental-listing')
    const { PARTNER_RETURN_POLICIES } = await import('@/lib/partner-return-policies')
    const offSiteOrNull = (v: unknown) => { const t = typeof v === 'string' ? redactContact(stripMarkdown(v)).replace(/[ \t]+/g, ' ').trim() : ''; return t || null }
    const rows = await db.listing.findMany({ where: await h.realScoped({ id: { in: ids } }), select: { id: true, brandSlug: true, model: true, attributes: true } })
    const slugs = [...new Set(rows.map((r) => r.brandSlug).filter((x): x is string => !!x))]
    const brands = slugs.length ? await db.brand.findMany({ where: { slug: { in: slugs } }, select: { slug: true, name: true } }) : []
    const brandName = new Map(brands.map((b) => [b.slug, b.name]))
    const facts = new Map(rows.map((r) => {
      const model = offSiteOrNull(r.model)
      const ident = feedIdentifiers({ model, attributes: r.attributes, brandSlug: r.brandSlug })
      const mpn = ident.mpn && ident.mpn !== model ? offSiteOrNull(ident.mpn) : null
      return [r.id, { brand: (r.brandSlug && brandName.get(r.brandSlug)) || null, model, ...(mpn ? { mpn } : {}), ...(ident.gtin ? { gtin: ident.gtin } : {}) }] as const
    }))
    const partners = await db.listing.findMany({ where: await h.realScoped({ id: { in: ids }, sellerId: { in: Object.keys(PARTNER_RETURN_POLICIES) } }), select: { id: true, sellerId: true } })
    return { facts, policies: new Map(partners.map((r) => [r.id, PARTNER_RETURN_POLICIES[r.sellerId]] as const)) }
  }

  it('⛔ the visa desk\'s row and a teacher row among the hits get no facts and no shop policy; the rest do — as Prisma 7 read them', async () => {
    const ids = ['a', 'b', 'c', 'desk-row', 'teacher-row', 'n', 'l', 'missing']
    await listings(
      ['a', { brandSlug: 'apple', model: 'iPhone 15 Pro', attributes: JSON.stringify({ gtin: EAN }) }],
      ['b', { sellerId: CPS, brandSlug: 'samsung', model: 'Galaxy S25' }],
      ['c', { sellerId: HAGA, brandSlug: 'nobrandrow', model: '**Pixel 9**' }],
      ['desk-row', { sellerId: 'desk', brandSlug: 'apple', model: 'iPhone 14', attributes: JSON.stringify({ gtin: EAN }) }],
      ['teacher-row', { sellerId: CPS, categoryId: 'teachers', brandSlug: 'honda', model: 'Wave' }],
      ['n', { brandSlug: null, model: null, attributes: JSON.stringify({ mpn: 'MPN-1' }) }],
      ['l', { brandSlug: 'honda', model: 'Vision 2022', attributes: JSON.stringify({ mpn: 'BJ18A-RD' }) }],
      ['other', { brandSlug: 'apple', model: 'not asked for', sellerId: CPS }],
    )
    h.search.mockResolvedValue({ total: ids.length, listings: ids.map((id) => row(id)), next_offset: null })
    const out = await ucpSearch({})
    const byId = new Map(out.products.map((p) => [p.id, p as unknown as { metadata: Record<string, unknown>; variants: { barcodes?: { value: string }[]; seller?: { name: string } }[] }]))
    const seen = (id: string) => {
      const p = byId.get(id)!
      return { brand: p.metadata.brand, model: p.metadata.model, mpn: p.metadata.mpn, gtin: p.variants[0]!.barcodes?.[0]?.value, seller: p.variants[0]!.seller?.name }
    }
    expect(seen('a')).toEqual({ brand: 'Apple', model: 'iPhone 15 Pro', gtin: EAN })
    expect(seen('b')).toEqual({ brand: 'Samsung', model: 'Galaxy S25', seller: 'CellphoneS' })
    expect(seen('c')).toMatchObject({ brand: undefined, model: 'Pixel 9', seller: 'HAGA Smartech' })
    expect(seen('desk-row')).toEqual({}) // out of the edition: nothing read about it
    expect(seen('teacher-row')).toEqual({}) // a teacher row: out of the default scope, even on a partner shop
    expect(seen('missing')).toEqual({})
    const o = await original7(ids)
    for (const id of ids) {
      const f = o.facts.get(id)
      expect(seen(id), id).toEqual({ brand: f?.brand || undefined, model: f?.model || undefined, mpn: f?.mpn || undefined, gtin: f?.gtin || undefined, seller: o.policies.get(id)?.name })
    }
    expect(o.facts.has('desk-row') || o.facts.has('teacher-row') || o.policies.has('teacher-row')).toBe(false)
  })
})
