import { buyerHistoryEntry, type SaleFacts } from '@/lib/trade-loop'
import { SERVICE_DEAL } from '@/lib/service-deal'

/**
 * A — "CHATTED WITH THIS SELLER" (owner, 2026-12-08: "both go now"). A buyer who talked with a seller here may rate how the
 * seller dealt with them, without any sale. The review is written with Review.basis = 'chat', reads "Chatted with this
 * seller / Đã trò chuyện với người bán" (never "Verified"), and is ⛔ NEVER A TRUST INPUT (trust.ts reads basis NULL only;
 * the review POST skips recordReview). ⛔ NOR IN THE STARS (owner, 2026-12-08: "yes" to keeping chat reviews out of the star
 * rating): it is listed with the seller's reviews, but Seller.rating and Seller.reviewCount (the shown stars and count, and the
 * business rail's order) leave it out — starReviewsWhere(), used by every recompute. A rival's aged accounts cannot move them.
 *
 * ⛔ A CHAT REVIEW IS FINAL FOR ITS THREAD (plan review, 2026-12-08): one review per conversation (Review.conversationId is
 * unique), so a later sale, accepted offer or confirmed deal in that thread cannot add a "Verified buyer" review there. That
 * is why the rule refuses wherever a stronger way in already stands or is under way: a sale naming this buyer, an accepted
 * offer, any deal row (asked, confirmed, withdrawn or declined), or a "No" on record.
 *
 * Pure: the thread GET (the card) and the review POST (the write) ask the same question with facts they read
 * (chat-review-server.ts).
 */
export const CHAT_REVIEW = {
  /** The seller's FIRST reply in the thread must be at least this old: time to see how they dealt with the buyer. */
  SELLER_REPLY_AGE_DAYS: 3,
  /**
   * The buyer wrote here at least this often (text or offer): the deal loop's own bar (SERVICE_DEAL.MIN_BUYER_MESSAGES), so a
   * thread that qualifies for this final review also qualifies for "I bought this" first — never a buyer offered only the
   * chat review on a short exchange that ended in a sale (commit gate, 2026-12-08). Article 6 says "at least twice".
   */
  MIN_BUYER_MESSAGES: SERVICE_DEAL.MIN_BUYER_MESSAGES,
  /**
   * ⛔ The day Quy chế version 14 (Article 6's chat-review paragraph) is in force, 00:00 ICT: no chat review before it, so a
   * deploy ahead of that day — a notice window — never runs the rule before the published text allows it (commit gate,
   * 2026-12-08). A LITERAL, equal to REGULATIONS_AMENDMENT.inForce while REGULATIONS_VERSION is '14' (chat-review.test.ts):
   * re-date BOTH on the deploy day, and keep this one when the record is re-used for version 15.
   */
  IN_FORCE: '2026-12-09',
} as const

const IN_FORCE_MS = Date.parse(`${CHAT_REVIEW.IN_FORCE}T00:00:00+07:00`)

/**
 * The reviews the shown stars and review count are made of (Seller.rating, Seller.reviewCount): every review but a chat one.
 * ⚠️ `basis: { not: 'chat' }` alone would drop the NULL-basis rows too (SQL: NULL <> 'chat' is not true), hence the OR.
 * Spread into each recompute's where: `{ sellerId, ...starReviewsWhere() }`.
 */
export const starReviewsWhere = () => ({ OR: [{ basis: null }, { basis: { not: 'chat' } }] })

const DAY_MS = 86_400_000

export type ChatReviewContext = {
  /** Who asks. */
  actorProfileId: string
  /** The thread's buyer. */
  buyerProfileId: string | null
  /** The thread's seller profile (who replies) — a thread nobody can reply on has nothing to rate. */
  sellerProfileId: string | null
  /** 'listing' only: a support / visa / itinerary thread is no dealing with a seller. */
  threadKind: string
  /** eno's own desks (rental, jobs, visa / trip storefront): no seller to rate. */
  enoDesk: boolean
  /** The thread's listing as it stands — never a takedown, a licence hold or an unpublished row. */
  listing: { complianceStatus: string | null; verified: boolean | null; verificationNotes: string | null } | null
  /** createdAt of the seller's first non-recalled text / offer message here, or null when they never replied. */
  sellerFirstReplyAt: Date | null
  /** The buyer's non-recalled text / offer messages here. */
  buyerMessages: number
  buyer: { createdAt: Date; phoneVerified: boolean; suspended: boolean }
  blocked: boolean
  threadHasReview: boolean
  /** Any DealConfirmation row on the thread (B's request, a confirmation, a withdrawn or declined one). */
  hasDealRow: boolean
  /** The listing's sale record (sale-loop saleFacts). */
  sale: SaleFacts | null
  /** An accepted offer in this thread. */
  acceptedOffer: boolean
  /**
   * This buyer already left a chat review of this seller, on any thread. ⛔ ONE PER BUYER AND SELLER (commit gate, 2026-12-08;
   * Article 6): a chat review needs no cooperation from the seller, so per-thread uniqueness alone would let one buyer message
   * ten listings and post ten ratings.
   */
  sellerChatReviewed: boolean
  now: Date
}

export type ChatReviewDeny =
  | 'not_the_buyer'
  | 'not_reviewable'
  | 'blocked'
  | 'already_reviewed'
  | 'other_path'
  | 'too_few_messages'
  | 'too_soon'
  | 'not_yet_reviewable'
  | 'not_in_force'

/** A sale naming this buyer, or this buyer's "No" on record (the buyer history keeps every answer). */
export function saleClosesChat(sale: SaleFacts | null, actorProfileId: string): boolean {
  return !!sale && (sale.soldToProfileId === actorProfileId || buyerHistoryEntry(sale.saleBuyerHistory, actorProfileId)?.declinedAt != null)
}

export function mayReviewChat(c: ChatReviewContext): { ok: true } | { ok: false; reason: ChatReviewDeny } {
  const deny = (reason: ChatReviewDeny) => ({ ok: false as const, reason })
  if (c.now.getTime() < IN_FORCE_MS) return deny('not_in_force')
  if (!c.buyerProfileId || c.actorProfileId !== c.buyerProfileId) return deny('not_the_buyer')
  if (c.threadKind !== 'listing' || c.enoDesk || !c.sellerProfileId || c.sellerProfileId === c.actorProfileId) return deny('not_reviewable')
  const l = c.listing
  if (!l || l.complianceStatus === 'taken_down' || l.verified === false || l.verificationNotes === 'licence:held') return deny('not_reviewable')
  if (c.blocked) return deny('blocked')
  if (c.threadHasReview || c.sellerChatReviewed) return deny('already_reviewed')
  // A stronger way in stands or is under way — or this buyer said "No, I didn't buy it".
  if (c.hasDealRow || c.acceptedOffer || saleClosesChat(c.sale, c.actorProfileId)) return deny('other_path')
  if (c.buyerMessages < CHAT_REVIEW.MIN_BUYER_MESSAGES || !c.sellerFirstReplyAt) return deny('too_few_messages')
  if (c.now.getTime() - c.sellerFirstReplyAt.getTime() < CHAT_REVIEW.SELLER_REPLY_AGE_DAYS * DAY_MS) return deny('too_soon')
  // The same bar the deal loop sets a buyer (SERVICE_DEAL): a week-old account or a verified phone, never a suspended one.
  const ageMs = c.now.getTime() - c.buyer.createdAt.getTime()
  if (c.buyer.suspended || (!c.buyer.phoneVerified && ageMs < SERVICE_DEAL.MIN_BUYER_ACCOUNT_DAYS * DAY_MS)) return deny('not_yet_reviewable')
  return { ok: true }
}
