import { describe, expect, it } from 'vitest'
import { CHAT_REVIEW, mayReviewChat, starReviewsWhere, type ChatReviewContext } from './chat-review'
import { REGULATIONS_AMENDMENT } from './compliance/legal-amendment'
import { REGULATIONS_VERSION } from './site-legal'

// A — "Chatted with this seller" (owner 2026-12-08): the rule the thread GET's card and the review POST's write both ask.

const DAY = 86_400_000
const now = new Date('2026-12-09T10:00:00Z')
const base: ChatReviewContext = {
  actorProfileId: 'b', buyerProfileId: 'b', sellerProfileId: 's', threadKind: 'listing', enoDesk: false,
  listing: { complianceStatus: null, verified: true, verificationNotes: null },
  sellerFirstReplyAt: new Date(now.getTime() - 4 * DAY), buyerMessages: 2,
  buyer: { createdAt: new Date(now.getTime() - 30 * DAY), phoneVerified: false, suspended: false },
  blocked: false, threadHasReview: false, hasDealRow: false, sale: null, acceptedOffer: false, sellerChatReviewed: false, now,
}
const sale = (over: Record<string, unknown> = {}) => ({
  status: 'active', complianceStatus: null, soldChannel: null, soldToProfileId: null, soldAt: null, salePrice: null,
  saleConfirmedAt: null, saleDeclinedAt: null, saleBuyerHistory: null, ...over,
}) as unknown as NonNullable<ChatReviewContext['sale']>

describe('mayReviewChat', () => {
  it('the thread\'s buyer, three days after the seller first replied, with nothing stronger on the thread', () => {
    expect(mayReviewChat(base)).toEqual({ ok: true })
  })

  it('⛔ only the buyer; never a desk, a non-listing thread, a thread nobody can answer, or the seller reviewing themselves', () => {
    expect(mayReviewChat({ ...base, actorProfileId: 's' })).toEqual({ ok: false, reason: 'not_the_buyer' })
    expect(mayReviewChat({ ...base, enoDesk: true })).toEqual({ ok: false, reason: 'not_reviewable' })
    expect(mayReviewChat({ ...base, threadKind: 'visa' })).toEqual({ ok: false, reason: 'not_reviewable' })
    expect(mayReviewChat({ ...base, sellerProfileId: null })).toEqual({ ok: false, reason: 'not_reviewable' })
    expect(mayReviewChat({ ...base, sellerProfileId: 'b' })).toEqual({ ok: false, reason: 'not_reviewable' })
  })

  it('⛔ never on a taken-down, licence-held or unpublished listing', () => {
    expect(mayReviewChat({ ...base, listing: null }).ok).toBe(false)
    expect(mayReviewChat({ ...base, listing: { ...base.listing!, complianceStatus: 'taken_down' } }).ok).toBe(false)
    expect(mayReviewChat({ ...base, listing: { ...base.listing!, verified: false } }).ok).toBe(false)
    expect(mayReviewChat({ ...base, listing: { ...base.listing!, verificationNotes: 'licence:held' } }).ok).toBe(false)
  })

  it('⛔ a chat review is final, so never where a stronger way in stands: a deal row, an accepted offer, a sale to me, my "No"', () => {
    expect(mayReviewChat({ ...base, hasDealRow: true })).toEqual({ ok: false, reason: 'other_path' })
    expect(mayReviewChat({ ...base, acceptedOffer: true })).toEqual({ ok: false, reason: 'other_path' })
    expect(mayReviewChat({ ...base, sale: sale({ status: 'sold', soldChannel: 'eno', soldToProfileId: 'b', soldAt: now }) })).toEqual({ ok: false, reason: 'other_path' })
    expect(mayReviewChat({ ...base, sale: sale({ saleBuyerHistory: JSON.stringify([{ i: 'b', a: now.getTime(), d: now.getTime() }]) }) }))
      .toEqual({ ok: false, reason: 'other_path' })
    // Sold to someone else: this buyer only chatted, which is what the review says.
    expect(mayReviewChat({ ...base, sale: sale({ status: 'sold', soldChannel: 'eno', soldToProfileId: 'x', soldAt: now }) })).toEqual({ ok: true })
  })

  it('a block, or a review already on the thread', () => {
    expect(mayReviewChat({ ...base, blocked: true })).toEqual({ ok: false, reason: 'blocked' })
    expect(mayReviewChat({ ...base, threadHasReview: true })).toEqual({ ok: false, reason: 'already_reviewed' })
  })

  it('⛔ one chat review per buyer and seller: one already on another thread refuses the next (Article 6)', () => {
    expect(mayReviewChat({ ...base, sellerChatReviewed: true })).toEqual({ ok: false, reason: 'already_reviewed' })
  })

  it('⛔ never before version 14 is in force (00:00 ICT that day); the literal follows the record while version 14 stands', () => {
    const start = new Date(`${CHAT_REVIEW.IN_FORCE}T00:00:00+07:00`)
    expect(mayReviewChat({ ...base, now: new Date(start.getTime() - 1), sellerFirstReplyAt: new Date(start.getTime() - 4 * DAY), buyer: { ...base.buyer, createdAt: new Date(start.getTime() - 30 * DAY) } }))
      .toEqual({ ok: false, reason: 'not_in_force' })
    expect(mayReviewChat({ ...base, now: start, sellerFirstReplyAt: new Date(start.getTime() - 4 * DAY), buyer: { ...base.buyer, createdAt: new Date(start.getTime() - 30 * DAY) } }))
      .toEqual({ ok: true })
    if (REGULATIONS_VERSION === '14') expect(CHAT_REVIEW.IN_FORCE).toBe(REGULATIONS_AMENDMENT.inForce)
  })

  it('the conversation must have happened: the buyer wrote, the seller replied, and that reply is 3 days old', () => {
    expect(mayReviewChat({ ...base, buyerMessages: 0 })).toEqual({ ok: false, reason: 'too_few_messages' })
    // The deal loop's bar: one message is not yet a conversation that could have ended in a sale ("I bought this" needs two).
    expect(mayReviewChat({ ...base, buyerMessages: 1 })).toEqual({ ok: false, reason: 'too_few_messages' })
    expect(mayReviewChat({ ...base, sellerFirstReplyAt: null })).toEqual({ ok: false, reason: 'too_few_messages' })
    const justUnder = new Date(now.getTime() - CHAT_REVIEW.SELLER_REPLY_AGE_DAYS * DAY + 60_000)
    expect(mayReviewChat({ ...base, sellerFirstReplyAt: justUnder })).toEqual({ ok: false, reason: 'too_soon' })
    expect(mayReviewChat({ ...base, sellerFirstReplyAt: new Date(now.getTime() - CHAT_REVIEW.SELLER_REPLY_AGE_DAYS * DAY) })).toEqual({ ok: true })
  })

  it('the deal loop\'s bar for the buyer: a week-old account or a verified phone, never a suspended one', () => {
    const young = { ...base.buyer, createdAt: new Date(now.getTime() - 2 * DAY) }
    expect(mayReviewChat({ ...base, buyer: young })).toEqual({ ok: false, reason: 'not_yet_reviewable' })
    expect(mayReviewChat({ ...base, buyer: { ...young, phoneVerified: true } })).toEqual({ ok: true })
    expect(mayReviewChat({ ...base, buyer: { ...base.buyer, suspended: true } })).toEqual({ ok: false, reason: 'not_yet_reviewable' })
  })
})

describe('starReviewsWhere — what the shown stars and count are made of', () => {
  it('every review but a chat one, and ⛔ the NULL-basis ("Verified buyer") rows stay in (a bare `not` would drop them)', () => {
    expect(starReviewsWhere()).toEqual({ OR: [{ basis: null }, { basis: { not: 'chat' } }] })
  })
})
