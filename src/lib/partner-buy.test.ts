import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { pg8 } from '@/test/pg8'

// partnerBuyUrl's read runs on a real Postgres (src/test/pg8.ts, docs/prisma8-move.md), not a mock of the query.
vi.mock('@/lib/db8', async () => (await import('@/test/pg8')).mockDb8())
// The edition scope, in the shape the real scopedListingWhere returns (the desk excluded, the teachers category excluded):
// its own tests cover what it adds; here it proves the read applies it.
vi.mock('@/lib/edition-scope', () => ({
  scopedListingWhere: async (w: Record<string, unknown>) => ({ AND: [w, { sellerId: { notIn: ['desk'] } }, { categoryId: { not: 'teachers' } }] }),
}))

const { ENO_RUN_PARTNERS } = await import('./eno-run-partners')
const { partnerBuyUrl, partnerBuyUrlOf } = await import('./partner-buy')
const { scopedListingWhere } = await import('@/lib/edition-scope')
type PartnerBuyRow = import('./partner-buy').PartnerBuyRow

// The "Buy now" link (owner 2026-11-23): an eno-run partner's live listing, an AccessTrade link over https — nothing else.
const SD = ENO_RUN_PARTNERS.find((p) => p.name === 'ShopDunk')!
const LINK = 'https://go.isclix.com/deep_link/7053736680188167797/6800497735607325103?url=https%3A%2F%2Fshopdunk.com%2Fx'
const row = (over: Partial<PartnerBuyRow> = {}): PartnerBuyRow => ({
  status: 'active', verified: true, sellerId: SD.sellerId,
  seller: { ownerId: SD.ownerProfileId, officialPartner: true },
  purchaseLink: { url: LINK },
  ...over,
})

describe('partnerBuyUrlOf', () => {
  it('a pinned partner\'s live listing with its AccessTrade link → the link', () => {
    expect(partnerBuyUrlOf(row())).toBe(LINK)
  })
  it.each([
    ['sold', row({ status: 'sold' })],
    ['hidden', row({ status: 'hidden' })],
    ['unverified', row({ verified: false })],
    ['no link', row({ purchaseLink: null })],
    ['not an AccessTrade host', row({ purchaseLink: { url: 'https://shopdunk.com/x' } })],
    ['plain http', row({ purchaseLink: { url: LINK.replace('https:', 'http:') } })],
    ['a stranger now owns the storefront (pair broken)', row({ seller: { ownerId: '00000000-0000-4000-8000-000000000000', officialPartner: true } })],
    ['not an official partner', row({ seller: { ownerId: SD.ownerProfileId, officialPartner: false } })],
    ['another storefront', row({ sellerId: 'cmzzzzzzzzzzzzzzzzzzzzzzz' })],
  ])('%s → null', (_, r) => expect(partnerBuyUrlOf(r)).toBeNull())
  it('no row → null', () => expect(partnerBuyUrlOf(null)).toBeNull())
})

const STRANGER = '00000000-0000-4000-8000-000000000002'
const IDS = ['L-live', 'L-sold', 'L-unverified', 'L-nolink', 'L-http', 'L-teachers', 'L-other', 'missing']

describe('partnerBuyUrl', () => {
  beforeEach(async () => {
    const { db7, reset } = await pg8()
    await reset()
    await db7.profile.createMany({ data: [{ id: SD.ownerProfileId }, { id: STRANGER }] })
    await db7.category.createMany({
      data: [
        { id: 'phones', name: 'Phones', nameVi: 'Điện thoại', slug: 'phones', icon: 'i', color: 'c' },
        { id: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', slug: 'teachers', icon: 'i', color: 'c' },
      ],
    })
    await db7.seller.createMany({
      data: [
        { id: SD.sellerId, name: 'ShopDunk', ownerId: SD.ownerProfileId, officialPartner: true },
        { id: 'other', name: 'Other', ownerId: STRANGER, officialPartner: true },
      ],
    })
    const listing = (id: string, over: Record<string, unknown> = {}) => ({
      id, sellerId: SD.sellerId, categoryId: 'phones', status: 'active', verified: true, title: `T ${id}`, description: 'd', price: 1,
      location: 'l', city: 'c', images: '[]', ...over,
    })
    await db7.listing.createMany({
      data: [
        listing('L-live'), listing('L-sold', { status: 'sold' }), listing('L-unverified', { verified: false }), listing('L-nolink'),
        listing('L-http'), listing('L-teachers', { categoryId: 'teachers' }), listing('L-other', { sellerId: 'other' }),
      ],
    })
    await db7.partnerPurchaseLink.createMany({
      data: ['L-live', 'L-sold', 'L-unverified', 'L-teachers', 'L-other'].map((listingId) => ({ listingId, url: LINK }))
        .concat([{ listingId: 'L-http', url: LINK.replace('https:', 'http:') }]),
    })
  }, 60_000) // the first pg8() of the file starts the database
  afterAll(async () => (await pg8()).close())

  it('no listing id → null without a read; an unknown listing → null', async () => {
    const { pool } = await pg8()
    let reads = 0
    const count = () => { reads++ }
    pool.on('acquire', count)
    try {
      expect(await partnerBuyUrl(null)).toBeNull()
      expect(await partnerBuyUrl(undefined)).toBeNull()
      expect(await partnerBuyUrl('')).toBeNull()
      expect(reads).toBe(0)
    } finally { pool.off('acquire', count) }
    expect(await partnerBuyUrl('missing')).toBeNull()
  })

  it('a pinned partner\'s live listing with its AccessTrade link → the link; any other row → null', async () => {
    expect(await partnerBuyUrl('L-live')).toBe(LINK)
    for (const id of ['L-sold', 'L-unverified', 'L-nolink', 'L-http', 'L-other']) expect(await partnerBuyUrl(id), id).toBeNull()
  })

  it('⛔ edition-scoped: a listing the scope leaves out never resolves, however good its link', async () => {
    expect(await partnerBuyUrl('L-teachers')).toBeNull()
  })

  it('returns what the Prisma 7 query returned (removed with Prisma 7)', async () => {
    const { db7 } = await pg8()
    const both = async () => {
      const results: Array<string | null> = []
      for (const id of IDS) {
        const p7 = await db7.listing.findFirst({
          where: await scopedListingWhere({ id }),
          select: {
            status: true, verified: true, sellerId: true,
            seller: { select: { ownerId: true, officialPartner: true } },
            purchaseLink: { select: { url: true } },
          },
        })
        const got = await partnerBuyUrl(id)
        expect(got, id).toBe(partnerBuyUrlOf(p7))
        results.push(got)
      }
      return results.filter(Boolean)
    }
    expect(await both()).toEqual([LINK]) // both answers occur
    // The storefront stops being an official partner: the pair check reads the row's own officialPartner.
    await db7.seller.update({ where: { id: SD.sellerId }, data: { officialPartner: false } })
    expect(await both()).toEqual([])
  })
})
