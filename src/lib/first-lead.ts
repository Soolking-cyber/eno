import { pickLocale } from '@/lib/admin-macros'
import { db } from '@/lib/db'
import { cutText } from '@/lib/feed-text'
import { sendPushToProfile } from '@/lib/push'

export type BegunThread = { conversationId: string; listingId: string; listingTitle: string; sellerProfileId: string }

/**
 * First-lead milestone: if this brand-new thread is the listing's first-ever conversation, celebrate it once for the seller (bell +
 * best-effort push). Fail-quiet by design. One thread per buyer per listing, so "one thread" means exactly this one. Used by
 * POST /api/conversations, and by /api/internal/chat for the threads the Rust service begins.
 */
export async function tellFirstLead({ conversationId, listingId, listingTitle, sellerProfileId }: BegunThread): Promise<void> {
  try {
    const threads = await db.conversation.findMany({ where: { listingId }, select: { id: true }, take: 2 })
    if (threads.length !== 1) return
    const title = 'First interested buyer!'
    const body = `"${cutText(listingTitle, 80)}" just got its first message — reply quickly to keep them.`
    await db.notification.create({
      data: { recipientId: sellerProfileId, type: 'milestone', title, body, conversationId, listingId },
    })
    // The push in the seller's language (the bell row is worded by the bell itself).
    const seller = await db.profile.findUnique({ where: { id: sellerProfileId }, select: { locale: true } })
    const vi = pickLocale(seller?.locale) === 'vi'
    await sendPushToProfile(sellerProfileId, {
      title: vi ? 'Người mua đầu tiên quan tâm!' : title,
      body: vi ? `"${cutText(listingTitle, 80)}" vừa nhận tin nhắn đầu tiên — trả lời sớm để giữ khách.` : body,
      url: `/messages/${conversationId}`,
      tag: `convo-${conversationId}`,
    })
  } catch (e) {
    console.error('[conversations] first-lead milestone', e)
  }
}
