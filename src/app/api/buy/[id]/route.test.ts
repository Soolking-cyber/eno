import { beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ row: null as unknown, ops: [] as unknown[], admin: false, throws: false }))
vi.mock('@/lib/db', () => ({ db: { listing: { findFirst: async () => { if (h.throws) throw new Error('down'); return h.row } } } }))
vi.mock('@/lib/edition-scope', () => ({ scopedListingWhere: async (w: unknown) => w }))
vi.mock('@/lib/admin', () => ({ isCurrentUserAdminByClaims: async () => h.admin }))
vi.mock('@/lib/log', () => ({ logError: () => {} }))
vi.mock('@/lib/consent-value', () => ({ isProductionEnoHost: (x: string | null) => x === 'eno.vn' }))
vi.mock('@/lib/rum/store', () => ({ allowBeacon: () => true, limiterKey: (x: string) => x, recordRumOps: (_d: string, _e: string, ops: unknown[]) => { h.ops.push(...ops) } }))
import { NextRequest } from 'next/server'
import { ENO_RUN_PARTNERS } from '@/lib/eno-run-partners'
import { GET } from './route'

const ID = 'cmabc1234567890'
const shop = ENO_RUN_PARTNERS.find((p) => p.name === 'CellphoneS')!
const LIVE = {
  status: 'active', verified: true, sellerId: shop.sellerId, seller: { ownerId: shop.ownerProfileId, officialPartner: true },
  purchaseLink: { url: 'https://go.isclix.com/deep_link/1/2?url=https%3A%2F%2Fcellphones.com.vn%2Fa.html' },
}
const UA = 'Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 Safari/604.1'
const get = (id = ID, headers: Record<string, string> = {}, q = '?from=price') =>
  GET(new NextRequest(`https://eno.vn/api/buy/${id}${q}`, { headers: { host: 'eno.vn', 'user-agent': UA, ...headers } }), { params: Promise.resolve({ id }) })

beforeEach(() => { h.row = LIVE; h.ops = []; h.admin = false; h.throws = false; vi.stubEnv('NODE_ENV', 'production') })

describe('GET /api/buy/<id>', () => {
  it('sends the shopper to the tracked link and counts the tap once', async () => {
    const r = await get()
    expect(r.status).toBe(302)
    const to = new URL(r.headers.get('location')!)
    expect(to.host).toBe('go.isclix.com')
    expect(to.searchParams.get('sub1')).toBe(ID)
    expect(to.searchParams.get('sub2')).toBe('price')
    expect(r.headers.get('cache-control')).toContain('no-store')
    expect(r.headers.get('x-robots-tag')).toBe('noindex, nofollow')
    expect(h.ops).toEqual([{ family: 'buy', dims: 'price|CellphoneS', bucket: 0, delta: 1 }])
  })
  it('sends on but does not count a crawler, a prefetch, an admin or another host', async () => {
    for (const x of [{ 'user-agent': 'Googlebot/2.1' }, { 'sec-purpose': 'prefetch;prerender' }, { host: 'localhost:3000' }] as Record<string, string>[])
      expect(new URL((await get(ID, x)).headers.get('location')!).host).toBe('go.isclix.com')
    h.admin = true
    await get()
    expect(h.ops).toEqual([])
  })
  it('a sold, hidden, foreign or unknown listing goes to its own page, never off-site', async () => {
    const other = { ...LIVE, purchaseLink: { url: 'https://evil.example/x' } }
    for (const row of [null, { ...LIVE, status: 'sold' }, { ...LIVE, verified: false }, { ...LIVE, sellerId: 'cmother' }, other, { ...LIVE, purchaseLink: null }]) {
      h.row = row
      expect((await get()).headers.get('location')).toBe(`/listings/${ID}`)
    }
    h.throws = true
    expect((await get()).headers.get('location')).toBe(`/listings/${ID}`)
    expect((await get('..%2f')).headers.get('location')).toBe('/')
    expect(h.ops).toEqual([])
  })
  it('a guide ticket goes to Klook through its campaign', async () => {
    const to = new URL((await get('klook-cu-chi', {}, '?from=guide')).headers.get('location')!)
    expect(to.searchParams.get('url')).toContain('https://www.klook.com/activity/')
    expect(to.searchParams.get('sub1')).toBe('klook-cu-chi')
    expect(h.ops).toEqual([{ family: 'buy', dims: 'guide|klook-cu-chi', bucket: 0, delta: 1 }])
  })
})
