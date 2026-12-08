import 'server-only'
import { db } from '@/lib/db'
import { isBlockedBetween } from '@/lib/user-blocks'
import { isMissingRelation } from '@/lib/service-deal'
import { isEnoDeskThread } from '@/lib/service-deal-server'

/**
 * The facts chat-review.ts mayReviewChat needs beyond the thread and listing a caller already holds — read the SAME way for
 * the card (the thread GET's one-time open) and for the write (the review POST), so the card never offers what the route
 * refuses. Messages count as the deal loop counts them: non-recalled 'text' / 'offer' rows.
 */
export async function readChatReviewFacts(t: {
  conversationId: string
  buyerProfileId: string
  sellerProfileId: string | null
  sellerId: string
  listingId: string | null
}): Promise<{
  sellerFirstReplyAt: Date | null
  buyerMessages: number
  acceptedOffer: boolean
  hasDealRow: boolean
  blocked: boolean
  enoDesk: boolean
  buyerCreatedAt: Date | null
  phoneVerified: boolean
  sellerChatReviewed: boolean
}> {
  const talk = { conversationId: t.conversationId, deletedAt: null, kind: { in: ['text', 'offer'] } }
  const [firstReply, buyerMessages, accepted, dealRow, blocked, enoDesk, buyer, phone, chatReview] = await Promise.all([
    t.sellerProfileId
      ? db.message.findFirst({ where: { ...talk, senderProfileId: t.sellerProfileId }, orderBy: { createdAt: 'asc' }, select: { createdAt: true } })
      : null,
    db.message.count({ where: { ...talk, senderProfileId: t.buyerProfileId } }),
    db.message.findFirst({ where: { conversationId: t.conversationId, kind: 'offer', offerStatus: 'accepted' }, select: { id: true } }),
    // A database without the deal table has no deal on this thread.
    db.dealConfirmation.findUnique({ where: { conversationId: t.conversationId }, select: { conversationId: true } })
      .catch((e) => { if (isMissingRelation(e)) return null; throw e }),
    t.sellerProfileId ? isBlockedBetween(t.buyerProfileId, t.sellerProfileId) : false,
    isEnoDeskThread(t.sellerId, t.listingId),
    db.profile.findUnique({ where: { id: t.buyerProfileId }, select: { createdAt: true } }),
    db.trustEvent.findFirst({ where: { subjectProfileId: t.buyerProfileId, reason: 'phone_verified' }, select: { id: true } }),
    // One chat review per buyer and seller (chat-review.ts sellerChatReviewed) — the review POST re-reads it under a pair lock.
    db.review.findFirst({ where: { sellerId: t.sellerId, authorProfileId: t.buyerProfileId, basis: 'chat' }, select: { id: true } }),
  ])
  return {
    sellerFirstReplyAt: firstReply?.createdAt ?? null,
    buyerMessages,
    acceptedOffer: !!accepted,
    hasDealRow: !!dealRow,
    blocked,
    enoDesk,
    buyerCreatedAt: buyer?.createdAt ?? null,
    phoneVerified: !!phone,
    sellerChatReviewed: !!chatReview,
  }
}
