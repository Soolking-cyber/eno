import { beforeEach, describe, expect, it, vi } from 'vitest'

/**
 * A — "Chatted with this seller" (owner 2026-12-08), the review POST's path 5c: no sale, no accepted offer, no deal row — the
 * buyer talked with the seller (chat-review.ts mayReviewChat over readChatReviewFacts). Written with basis 'chat', no trust
 * input, under the Conversation lock the deal route's request and confirm take, with the deal row re-read under it.
 */

type Row = Record<string, any>
const BUYER = 'buyer-1'
const DAY = 86_400_000

const h = vi.hoisted(() => ({
  me: 'buyer-1',
  listing: {} as Row,
  acceptedOffers: 0,
  deal: null as Row | null,
  dealInTx: null as Row | null,
  held: { complianceStatus: null, verified: true, verificationNotes: null } as Row | null,
  facts: {} as Row,
  reviews: [] as Row[],
  events: [] as Row[],
  trustCalls: [] as string[],
  locks: [] as string[],
  /** What the listing reads as under the lock, when it changed since the rule read (a sale that landed meanwhile). */
  saleInTx: null as Row | null,
  offersInTx: null as number | null,
  sellerUpdates: [] as Row[],
}))

vi.mock('@/lib/admin', () => ({
  getCurrentProfile: async () => ({ id: h.me, displayName: 'Lan', email: 'lan@example.com', createdAt: new Date(Date.now() - 30 * DAY) }),
  getCurrentProfileId: async () => h.me,
  getAdmin: async () => null,
}))
vi.mock('@/lib/ratelimit', () => ({ rateLimit: async () => ({ success: true, resetSec: 0 }), kv: { incrby: async () => 1 } }))
vi.mock('@/lib/enforcement', () => ({ messagingGate: async () => null }))
vi.mock('@/lib/trust', () => ({ recordReview: async (id: string) => { h.trustCalls.push(id) } }))
vi.mock('@/lib/edition-scope', () => ({ isSellerHiddenHere: async () => false }))
vi.mock('@/lib/ugc-filter', () => ({ refuseObjectionable: async () => false }))
vi.mock('@/lib/chat-review-server', () => ({ readChatReviewFacts: async () => h.facts }))
vi.mock('@/lib/thread-kind', () => ({ threadKind: async () => 'listing' }))
vi.mock('next/server', async (orig) => ({ ...(await orig<Record<string, unknown>>()), after: (fn: () => unknown) => { void fn() } }))
vi.mock('@/lib/db', () => {
  const db: Row = {
    conversation: { findUnique: async () => ({ id: 'c1', buyerProfileId: BUYER, sellerProfileId: 'seller-p', listing: { id: 'L1', sellerId: 'shop-1', ...h.listing } }) },
    message: { count: async () => h.acceptedOffers },
    forumModerationAction: { findFirst: async () => null },
    review: {
      create: async ({ data }: Row) => {
        if (h.reviews.some((r) => r.conversationId === data.conversationId)) throw Object.assign(new Error('Unique'), { code: 'P2002' })
        const r = { id: `r${h.reviews.length + 1}`, ...data }
        h.reviews.push(r)
        return { id: r.id }
      },
      // Applies the where's OR the way Postgres would (NULL basis kept, 'chat' out), so dropping starReviewsWhere() fails a test.
      aggregate: async ({ where }: Row) => {
        const rows = h.reviews.filter((r) => r.sellerId === where.sellerId && (!where.OR || (r.basis ?? null) === null || r.basis !== 'chat'))
        return { _avg: { rating: rows.length ? rows.reduce((a, r) => a + r.rating, 0) / rows.length : null }, _count: { _all: rows.length } }
      },
      findFirst: async ({ where }: Row) => h.reviews.find((r) => r.sellerId === where.sellerId && r.authorProfileId === where.authorProfileId && r.basis === where.basis) ?? null,
    },
    seller: { findUnique: async () => ({ ownerId: 'seller-p' }), update: async ({ data }: Row) => { h.sellerUpdates.push(data); return {} } },
    dealConfirmation: {
      findUnique: async () => (h.deal ? { ...h.deal } : null),
      updateMany: async () => ({ count: 0 }),
    },
    dealConfirmationEvent: { create: async ({ data }: Row) => { h.events.push(data); return {} } },
    listing: { findUnique: async () => h.held },
  }
  db.$queryRaw = async (strings: TemplateStringsArray) => {
    const q = strings.join('?')
    if (q.includes('FROM "Conversation"')) h.locks.push('conversation')
    return q.includes('clock_timestamp()') ? [{ now: new Date() }] : []
  }
  db.$executeRaw = async (strings: TemplateStringsArray, ...values: unknown[]) => {
    if (strings.join('?').includes('pg_advisory_xact_lock')) h.locks.push(`pair:${String(values[0])}`)
    return 1
  }
  db.$transaction = async (fn: (tx: Row) => Promise<unknown>) => {
    const before = h.reviews.length
    const tx: Row = {
      ...db,
      dealConfirmation: { ...db.dealConfirmation, findUnique: async () => (h.dealInTx ?? h.deal) },
      listing: { findUnique: async () => (h.held ? { ...goods(), ...h.held, ...h.saleInTx } : null) },
      message: { count: async () => h.offersInTx ?? h.acceptedOffers },
    }
    try { return await fn(tx) } catch (e) { h.reviews.length = before; throw e }
  }
  return { db }
})

const { POST } = await import('./route')

async function review(as = BUYER) {
  h.me = as
  const res = await POST(new Request('https://eno.vn/api/sellers/shop-1/reviews', { method: 'POST', body: JSON.stringify({ conversationId: 'c1', rating: 4, text: 'Quick and honest' }) }) as never, { params: Promise.resolve({ id: 'shop-1' }) } as never)
  return { status: res.status, body: (await res.json()) as Row }
}

const goods = (over: Row = {}): Row => ({
  listingType: 'sell', category: { slug: 'electronics' }, status: 'active', complianceStatus: null, verified: true, verificationNotes: null,
  soldChannel: null, soldToProfileId: null, soldAt: null, salePrice: null, saleConfirmedAt: null, saleDeclinedAt: null, saleBuyerHistory: null,
  saleConfirmPromptedAt: null, ...over,
})
const chatted = (over: Row = {}): Row => ({
  sellerFirstReplyAt: new Date(Date.now() - 4 * DAY), buyerMessages: 2, acceptedOffer: false, hasDealRow: false, blocked: false, enoDesk: false,
  buyerCreatedAt: new Date(Date.now() - 30 * DAY), phoneVerified: false, sellerChatReviewed: false, ...over,
})

beforeEach(() => {
  h.listing = goods(); h.acceptedOffers = 0; h.deal = null; h.dealInTx = null; h.facts = chatted()
  h.held = { complianceStatus: null, verified: true, verificationNotes: null }
  h.reviews = []; h.events = []; h.trustCalls = []; h.locks = []; h.saleInTx = null; h.offersInTx = null; h.sellerUpdates = []
})

describe('A — the chat review', () => {
  it('201: basis \'chat\' on the thread\'s listing, under the Conversation lock — no trust input, no deal event', async () => {
    expect((await review()).status).toBe(201)
    expect(h.reviews[0]).toMatchObject({ sellerId: 'shop-1', authorProfileId: BUYER, conversationId: 'c1', listingId: 'L1', basis: 'chat', rating: 4 })
    expect(h.locks).toEqual(['conversation', `pair:eno-chat-review:${BUYER}:shop-1`])
    expect(h.trustCalls).toEqual([])
    expect(h.events).toEqual([])
    // ⛔ Nor the stars: Seller.rating / reviewCount are not recomputed for a chat review (owner 2026-12-08).
    expect(h.sellerUpdates).toEqual([])
  })

  it('⛔ not before the seller\'s first reply is 3 days old, nor without one — 403 not_transacted, nothing written', async () => {
    h.facts = chatted({ sellerFirstReplyAt: new Date(Date.now() - DAY) })
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    h.facts = chatted({ sellerFirstReplyAt: null })
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    expect(h.reviews).toEqual([])
  })

  it('⛔ a deal row that appears under the lock (a request or a confirm won) refuses it; so does a takedown there', async () => {
    h.dealInTx = { conversationId: 'c1' }
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    h.dealInTx = null; h.held = { complianceStatus: 'taken_down', verified: true, verificationNotes: null }
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    expect(h.reviews).toEqual([])
  })

  it('a deal row on the thread already: the deal path answers, never the chat (a withdrawn deal → deal_withdrawn)', async () => {
    h.deal = { conversationId: 'c1', listingId: 'L1', sellerId: 'shop-1', sellerProfileId: 'seller-p', buyerProfileId: BUYER, kind: 'purchase', confirmedAt: null, revokedAt: new Date(), declinedAt: null, confirmCount: 1, reviewId: null }
    expect(await review()).toEqual({ status: 403, body: { error: 'deal_withdrawn' } })
    expect(h.reviews).toEqual([])
  })

  it('a sale named to this buyer wins: the plain "Verified buyer" review, a trust input — never the chat one', async () => {
    h.listing = goods({ status: 'sold', soldChannel: 'eno', soldToProfileId: BUYER, soldAt: new Date() })
    expect((await review()).status).toBe(201)
    expect(h.reviews[0]).not.toHaveProperty('basis')
    expect(h.trustCalls).toEqual(['seller-p'])
    expect(h.sellerUpdates).toHaveLength(1)
  })

  it('⛔ the stars leave an earlier chat review out: a later "Verified buyer" review recomputes over the star reviews only', async () => {
    h.reviews = [{ id: 'r0', sellerId: 'shop-1', authorProfileId: 'someone', conversationId: 'c0', basis: 'chat', rating: 1 }]
    h.listing = goods({ status: 'sold', soldChannel: 'eno', soldToProfileId: BUYER, soldAt: new Date() })
    expect((await review()).status).toBe(201)
    expect(h.sellerUpdates).toEqual([{ rating: 4, reviewCount: 1 }])
  })

  it('⛔ a sale to this buyer, their "No" or an accepted offer that landed since the rule read refuses it under the lock', async () => {
    h.saleInTx = { status: 'sold', soldChannel: 'eno', soldToProfileId: BUYER, soldAt: new Date() }
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    h.saleInTx = { saleBuyerHistory: JSON.stringify([{ i: BUYER, a: Date.now(), d: Date.now() }]) }
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    h.saleInTx = null; h.offersInTx = 1
    expect(await review()).toEqual({ status: 403, body: { error: 'not_transacted' } })
    expect(h.reviews).toEqual([])
  })

  it('⛔ one chat review per buyer and seller: one on another thread, found under the pair lock, is 409 already_reviewed', async () => {
    h.reviews = [{ id: 'r0', sellerId: 'shop-1', authorProfileId: BUYER, conversationId: 'c0', basis: 'chat' }]
    expect(await review()).toEqual({ status: 409, body: { error: 'already_reviewed' } })
    expect(h.reviews).toHaveLength(1)
  })

  it('one review per conversation: a second is 409 already_reviewed', async () => {
    await review()
    expect(await review()).toEqual({ status: 409, body: { error: 'already_reviewed' } })
  })
})
