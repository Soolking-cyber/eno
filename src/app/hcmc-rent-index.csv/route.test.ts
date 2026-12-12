import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { buildReferenceAggregate, referenceCsv, type RefInputRow } from '@/lib/rent-reference'

/** The CSV route (task 21): without RENT_REFERENCE_ASSET=1 the `revision` parameter changes nothing; with it only an APPROVED revision is served. */
const h = vi.hoisted(() => ({ approved: new Map<string, unknown>(), current: null as unknown, live: 0 }))
vi.mock('@/app/[lang]/hcmc-rent-index/load-rent-index', () => ({ loadRentIndex: async () => { h.live++; return { known: false } } }))
vi.mock('@/lib/rent-reference-store', () => ({
  approvedRevision: async (_s: unknown, r: string) => h.approved.get(r) ?? null,
  currentApproved: async () => (h.current ? { aggregate: h.current } : null),
}))
vi.mock('@/lib/outcome-store', () => ({ prismaSql: {} }))

let n = 0
const rows: RefInputRow[] = Array.from({ length: 12 }, () => ({
  id: `c-${++n}`, price: 10_000_000 + n * 1000, priceUnit: 'VND/month', currency: '₫', listingType: 'rent', subcategorySlug: 'apartment-rental',
  district: 'Quận 1', areaM2: 40, sellerId: `s-${n}`, attributes: '{"bedrooms":"1"}', affiliateUrl: null, postedAt: null, status: 'active', verified: true,
}))
const agg = buildReferenceAggregate(rows, { now: new Date('2026-12-13T05:00:00Z') })
const get = async (qs: string) => (await import('./route')).GET(new Request(`https://eno.vn/hcmc-rent-index.csv${qs}`))

beforeEach(() => { h.approved = new Map([[agg.revision, agg]]); h.current = agg; h.live = 0; vi.resetModules(); vi.stubEnv('NEXT_PUBLIC_ENO_EDITION', 'marketplace') })
afterEach(() => { vi.unstubAllEnvs() })

describe('hcmc-rent-index.csv with ?revision=', () => {
  it('flag off: the parameter is ignored, the live index path answers', async () => {
    const r = await get(`?revision=${agg.revision}`)
    expect(h.live).toBe(1)
    expect(r.status).toBe(503) // the stub loader says known:false
  })
  it('flag on: an approved revision is served byte-for-byte from the aggregate; current and json too', async () => {
    vi.stubEnv('RENT_REFERENCE_ASSET', '1')
    const r = await get(`?revision=${agg.revision}`)
    expect(r.status).toBe(200)
    expect(await r.text()).toBe(referenceCsv(agg))
    expect((await (await get('?revision=current')).text())).toBe(referenceCsv(agg))
    const j = await get(`?revision=${agg.revision}&format=json`)
    expect(JSON.parse(await j.text()).revision).toBe(agg.revision)
    expect(h.live).toBe(0)
  })
  it('flag on: an unapproved or malformed revision is 404; nothing approved: current is 404', async () => {
    vi.stubEnv('RENT_REFERENCE_ASSET', '1')
    expect((await get('?revision=r-aaaaaaaaaaaa')).status).toBe(404)
    expect((await get('?revision=../etc')).status).toBe(404)
    h.current = null
    expect((await get('?revision=current')).status).toBe(404)
  })
})
