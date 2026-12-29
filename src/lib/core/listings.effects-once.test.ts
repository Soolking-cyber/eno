import { beforeEach, expect, it, vi } from 'vitest'

/**
 * WHAT FOLLOWS A STATUS OR A DELETE HAPPENS ONCE: the page, the home page, the search index, the shop's webhook. The website, the app, the
 * partner API, the MCP tools and the partner sync all go through these two cores and add nothing of their own.
 */
type Row = Record<string, any>
const h = vi.hoisted(() => ({ row: {} as Record<string, any>, openReport: false, said: [] as string[], afters: [] as Array<() => unknown> }))
vi.mock('server-only', () => ({}))
vi.mock('next/server', () => ({ after: (fn: () => unknown) => { h.afters.push(fn) } }))
vi.mock('next/cache', () => ({ revalidatePath: () => {} }))
vi.mock('@/lib/db', () => {
  const db: Row = {
    $executeRaw: async () => 0,
    listing: {
      findUnique: async () => ({ verified: true, ...h.row }),
      update: async (a: Row) => Object.assign(h.row, a.data),
      updateMany: async (a: Row) => { Object.assign(h.row, a.data); return { count: 1 } },
      findMany: async () => [{ externalId: null, video: null, images: '[]', verified: true, ...h.row }],
      updateManyAndReturn: async (a: Row) => { Object.assign(h.row, a.data); return [{ id: h.row.id }] },
      count: async () => 0,
    },
    profile: { findUnique: async () => ({ enforcementState: 'good_standing' }) },
    report: { count: async () => Number(h.openReport) },
    notification: { deleteMany: async () => ({ count: 0 }) },
  }
  db.$transaction = async (fn: (tx: Row) => Promise<unknown>) => fn(db)
  return { db }
})
vi.mock('@/lib/log', () => ({ logError: () => {} }))
vi.mock('@/lib/brand', async (orig) => ({ ...(await orig<object>()), bumpBrandCount: async (slug: string, by: number) => { h.said.push(`brand ${slug} ${by}`) } }))
vi.mock('@/lib/compliance/audit', () => ({ appendAudit: async () => { h.said.push('audit') } }))
vi.mock('@/lib/compliance/account-state', async (orig) => ({ ...(await orig<object>()), identityGateEnforced: () => false }))
vi.mock('@/lib/compliance/seller-publish-gate', () => ({ sellerPublishDecision: async () => ({ ok: true }), assertSellerMayPublish: async () => {} }))
vi.mock('@/lib/released-charge-gate', () => ({ releasedChargeGate: async () => null, releasedChargeStanding: async () => null, releasedChargeGateFor: async () => null }))
vi.mock('@/lib/ranking', () => ({ browseRankScore: () => 0, recomputeRankScoreForListing: async () => {} }))
vi.mock('@/lib/revalidate-lang', () => ({ revalidatePublicPath: (path: string) => { h.said.push(`page ${path}`) } }))
vi.mock('@/lib/listing-index', () => ({ reindexListing: async (id: string) => { h.said.push(`index ${id}`) }, removeFromIndex: async (id: string) => { h.said.push(`unindex ${id}`) } }))
vi.mock('@/lib/webhooks', () => ({
  dispatchListingEvent: async (event: string, id: string, shop?: string, extra?: Row) => { h.said.push(['webhook', event, id, shop, extra?.status].filter(Boolean).join(' ')) },
  dispatchListingEventsBatch: async () => {},
}))

const { setStatusCore, deleteListingCore } = await import('@/lib/core/listings')

beforeEach(() => { h.said = []; h.afters = []; h.openReport = false })
const from = (status: string) => {
  h.row = { id: 'l1', status, sellerId: 's1', listingType: 'sell', brandSlug: 'acme', soldAt: null, updatedAt: new Date(0), seller: { ownerId: 'p1' }, teacherProfile: null }
}
const followed = async () => { while (h.afters.length) await h.afters.shift()!(); return [...h.said].sort() }

const PAGE = 'page /listings/l1'
it.each([
  ['active', 'sold', [PAGE, 'page /']], ['active', 'hidden', [PAGE, 'page /']], ['sold', 'hidden', [PAGE]], ['hidden', 'sold', [PAGE]], ['hidden', 'active', [PAGE]],
])('%s → %s', async (was, status, pages) => {
  from(was)
  expect(await setStatusCore('l1', status)).toMatchObject({ ok: true })
  expect(await followed()).toEqual([...pages, 'index l1', `webhook listing.status_changed l1 ${status}`].sort())
})

it('sold → sold says nothing to a webhook', async () => {
  from('sold')
  expect(await setStatusCore('l1', 'sold')).toMatchObject({ ok: true })
  expect(await followed()).toEqual(['index l1', PAGE])
})

it('a delete', async () => {
  from('active')
  expect(await deleteListingCore('l1')).toEqual({ ok: true, deleted: true })
  expect(await followed()).toEqual(['audit', 'brand acme -1', 'page /', PAGE, 'unindex l1', 'webhook listing.deleted l1 s1'])
})

it('a delete that only hides', async () => {
  from('active')
  h.openReport = true
  expect(await deleteListingCore('l1')).toMatchObject({ ok: true, hidden: true })
  expect(await followed()).toEqual(['index l1', 'page /', PAGE, 'webhook listing.status_changed l1 hidden'])
})
