import 'server-only'
import { db } from '@/lib/db'
import { pickLocale } from '@/lib/admin-macros'
import { sendPushToProfile } from '@/lib/push'
import { isMissingRelation } from '@/lib/service-deal'
import { isBlockedBetween } from '@/lib/user-blocks'

const HOUR_MS = 3_600_000

/**
 * THE SELLER HEARS ABOUT A BUYER'S "I BOUGHT THIS" TWICE AT MOST (owner, 2026-12-08: B "with a reminder").
 * ⚠️ insertMessage gives a plain line only the unread badge (bell rows and pushes are for offers), so the request line alone
 * would wait for the seller to open their inbox (gate review, 2026-12-08). Hence notifyDealRequest at once — a bell row
 * 'deal_request' + a push — and, after REMIND_AFTER_HOURS unanswered, ONE 'deal_request_reminder' (its own type, so the
 * first row never cancels it). ⛔ The bell rows carry NO stored text in any language: the bell words both types itself
 * (notification-bell.tsx), so a Vietnamese seller never reads English; the push is worded in the seller's language here.
 */
export async function notifyDealRequest(r: { sellerProfileId: string; conversationId: string; listingId: string; kind: string }, reminder: boolean): Promise<number> {
  const seller = await db.profile.findUnique({ where: { id: r.sellerProfileId }, select: { locale: true } })
  await db.notification.create({
    data: {
      recipientId: r.sellerProfileId, type: reminder ? 'deal_request_reminder' : 'deal_request',
      // The bell words these types itself; the title is only a fallback for a reader that does not know them.
      title: reminder ? 'A buyer is still waiting for you to confirm' : 'A buyer asked you to confirm',
      body: null, actorName: null, conversationId: r.conversationId, listingId: r.listingId,
    },
  })
  const vi = pickLocale(seller?.locale ?? null) === 'vi'
  const purchase = r.kind === 'purchase'
  return sendPushToProfile(r.sellerProfileId, {
    title: reminder
      ? (vi ? 'Người mua vẫn đang chờ bạn xác nhận' : 'A buyer is still waiting for you to confirm')
      : (vi ? 'Người mua nhờ bạn xác nhận' : 'A buyer asked you to confirm'),
    body: purchase
      ? (vi ? 'Họ cho biết đã mua — xác nhận trong cuộc trò chuyện để họ có thể đánh giá bạn.' : 'They say they bought it — confirm in the chat so they can review you.')
      : (vi ? 'Xác nhận trong cuộc trò chuyện để họ có thể đánh giá bạn.' : 'Confirm in the chat so they can review you.'),
    url: `/messages/${r.conversationId}`,
    tag: `eno-deal-request-${r.conversationId}`,
  })
}

/**
 * THE ONE REMINDER: a request still waiting REMIND_AFTER_HOURS after it was made (the row's updatedAt — service-deal.ts
 * dealRequested). ⛔ ONCE PER REQUEST: skipped when a 'deal_request_reminder' row for this chat exists from after it.
 * ⛔ NOTHING OLDER THAN GIVE_UP_DAYS. ⛔ NOT INTO A CLOSED CHAT: skipped when the two have blocked each other or the listing
 * was taken down, licence-held or unpublished (the seller could not confirm it anyway). Run by the daily-reminders cron;
 * FAIL-SOFT (a missing table, a failed push) — never fails the cron.
 */
export const DEAL_REQUEST_REMINDER = {
  REMIND_AFTER_HOURS: 48,
  GIVE_UP_DAYS: 14,
  MAX_PER_RUN: 500,
} as const

export async function sendDealRequestReminders(now: Date = new Date()): Promise<{ reminded: number; pushed: number }> {
  let reminded = 0
  let pushed = 0
  let rows: Array<{ conversationId: string; listingId: string; sellerProfileId: string; buyerProfileId: string; kind: string; updatedAt: Date }>
  try {
    rows = await db.dealConfirmation.findMany({
      where: {
        confirmedAt: null, revokedAt: null, declinedAt: null, reviewId: null,
        updatedAt: { lte: new Date(now.getTime() - DEAL_REQUEST_REMINDER.REMIND_AFTER_HOURS * HOUR_MS), gte: new Date(now.getTime() - DEAL_REQUEST_REMINDER.GIVE_UP_DAYS * 24 * HOUR_MS) },
      },
      select: { conversationId: true, listingId: true, sellerProfileId: true, buyerProfileId: true, kind: true, updatedAt: true },
      // NEWEST FIRST (gate review): a request reminded on an earlier run stays in the window and is skipped only after it is
      // read, so oldest-first would let 500 already-reminded rows starve every newer one; a daily run meets each new one first.
      orderBy: { updatedAt: 'desc' },
      take: DEAL_REQUEST_REMINDER.MAX_PER_RUN,
    })
  } catch (e) {
    if (!isMissingRelation(e)) console.error('[cron] deal-request reminders read failed', e)
    return { reminded, pushed }
  }
  for (const r of rows) {
    try {
      const already = await db.notification.findFirst({
        where: { recipientId: r.sellerProfileId, type: 'deal_request_reminder', conversationId: r.conversationId, createdAt: { gte: r.updatedAt } },
        select: { id: true },
      })
      if (already) continue
      const [listing, blocked] = await Promise.all([
        // edition-lint-allow: one listing's own state by id (a takedown, a licence hold) for a reminder about a deal on it — never
        // rendered, and no desk thread (where a hidden storefront lives) ever holds a deal row (the deal route's desk check).
        db.listing.findUnique({ where: { id: r.listingId }, select: { complianceStatus: true, verified: true, verificationNotes: true } }),
        isBlockedBetween(r.sellerProfileId, r.buyerProfileId),
      ])
      if (!listing || listing.complianceStatus === 'taken_down' || listing.verified === false || listing.verificationNotes === 'licence:held' || blocked) continue
      pushed += await notifyDealRequest(r, true)
      reminded++
    } catch (e) {
      console.error('[cron] deal-request reminder failed for', r.conversationId, e)
    }
  }
  return { reminded, pushed }
}
