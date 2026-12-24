import { beforeEach, describe, expect, it, vi } from 'vitest'

/** GET /api/listings/[id]: a teacher's profile, uncached; and the "More from this seller" shelf the page shows. */
const h = vi.hoisted(() => ({ row: {} as Record<string, unknown> | null, teacher: null as unknown, scope: [] as unknown[], shelf: [] as unknown[][] }))
vi.mock('@/lib/listing-owner', () => ({ checkListingOwner: async () => ({ ok: false }) }))
vi.mock('@/lib/admin', () => ({ getCurrentProfileId: async () => null }))
vi.mock('@/lib/core/listings', () => ({ deleteListingCore: async () => ({}), updateListingCore: async () => ({}) }))
vi.mock('@/lib/db', () => ({ db: { listing: { findFirst: async () => h.row } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: object, o: unknown) => { h.scope.push(o); return w } }))
vi.mock('@/lib/phone', () => ({ normalizePhone: () => null }))
vi.mock('@/lib/phone-unique', () => ({ phoneTakenByOther: async () => false }))
vi.mock('@/lib/serialize', () => ({ serializeListing: (l: Record<string, unknown>) => ({ id: l.id, description: 'tokens', attributes: { a: 1 }, images: [], video: null }) }))
vi.mock('@/lib/price-stat', () => ({ getPriceBand: async () => null }))
vi.mock('@/lib/seller-metrics', () => ({ topSellerReviews: async () => null, sameSellerListings: async (...a: unknown[]) => { h.shelf.push(a); return [] } }))
vi.mock('@/lib/teachers/page-row', () => ({ getTeacherPageRow: async () => h.teacher }))
vi.mock('@/lib/teachers/app-profile', () => ({ appTeacherProfile: async () => ({ fullName: 'Anna' }), appTeacherListing: (l: { id: string }, teacher: unknown) => ({ id: l.id, teacher }) }))
const { GET } = await import('./route')

const postedAt = new Date('2026-12-01T00:00:00Z')
const base = { id: 'L1', verified: true, status: 'active', sellerId: 's1', listingType: 'sell', affiliateUrl: null, externalId: null, description: 'x', postedAt, category: { slug: 'electronics' }, seller: { reviewCount: 0, rating: 0 } }
const get = () => GET(new Request('https://eno.vn/api/listings/L1') as never, { params: Promise.resolve({ id: 'L1' }) })
beforeEach(() => { h.row = { ...base }; h.teacher = { fullName: 'Anna' }; h.scope = []; h.shelf = [] })

describe('GET /api/listings/[id]', () => {
  it('a teacher goes out as the profile, in no shared cache, without product parts', async () => {
    h.row = { ...base, listingType: 'teacher' }
    const res = await get()
    expect(res.headers.get('cache-control')).toBe('private, no-store')
    expect(await res.json()).toEqual({ listing: { id: 'L1', teacher: { fullName: 'Anna' } }, priceBand: null, reviews: null, sameSellerListings: [] })
    expect(h.shelf).toEqual([])
    expect(h.scope).toEqual([{ teachers: true }])
  })
  it('⛔ a hidden, held or broken teacher is a 404', async () => {
    h.row = { ...base, listingType: 'teacher', status: 'hidden' }
    expect((await get()).status).toBe(404)
    h.row = { ...base, listingType: 'teacher', verified: false }
    expect((await get()).status).toBe(404)
    h.row = { ...base, listingType: 'teacher' }; h.teacher = null
    expect((await get()).status).toBe(404)
  })
  it('the shelf is the page’s: the ones posted before this one; an outside link keeps the newest', async () => {
    expect((await get()).headers.get('cache-control')).toContain('public')
    h.row = { ...base, affiliateUrl: 'https://shop.example/x' }
    await get()
    expect(h.shelf).toEqual([['s1', 'L1', 10, postedAt], ['s1', 'L1', 10, null]])
  })
})
