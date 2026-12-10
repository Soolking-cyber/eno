import 'server-only'
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { pickLocale } from '@/lib/admin-macros'
import { cutText } from '@/lib/feed-text'
import { reindexListing } from '@/lib/listing-index'
import { revalidatePublicPath } from '@/lib/revalidate-lang'
import { dispatchListingEvent } from '@/lib/webhooks'

/**
 * ⛔ A JOB POST WHOSE POSTER IS GONE LEAVES THE LISTINGS (owner, 2026-12-10: "Expire after 30 days"). Measured that day: 7 of
 * the 9 chats opened on job posts in the 28 days before had no answer, and one recruiter — last seen 11-12 — held 4 of them
 * with 13 unread messages. An applicant writing to a poster who never comes back is the worst first chat the site can give.
 *
 * WHICH ROWS: a live `listingType = 'job'` post written by a person — no `affiliateUrl` (an imported job sends the applicant
 * to its own board and has no poster here to be away) and a seller with an owner — posted more than JOB_POSTER_AWAY_DAYS
 * ago, whose owner has neither signed in (Profile.lastSeenAt, the 5-minute heartbeat) nor written a message within the same
 * window (a poster answering from the email relay never signs in). The SAME "here" as the teacher rank term
 * (src/lib/ranking-formula.ts TEACHER_AWAY_*).
 *
 * WHAT HAPPENS: status 'expired', and one bell for the poster (JOB_EXPIRED_NOTICE_COPY) saying why and how to relist — read
 * when they come back, which is when it matters. The dashboard row says "Expired" and its Relist button runs the ordinary reactivation
 * (src/lib/core/listings.ts setStatusCore, every gate intact). The dead-stock purge never takes these rows: it only deletes
 * rows with an externalId from ownerless importers (src/lib/core/dead-stock.ts deadStockBase). The cached pages that
 * showed the post are purged as setStatusCore purges a takedown: the listing page, the home page, the jobs category.
 *
 * ⚠️ The timestamp columns hold the UTC wall clock (Prisma's write), while now() is in the session's zone (+07 on the box):
 * the write converts explicitly; the 30-day comparisons tolerate the 7-hour skew.
 */
export const JOB_POSTER_AWAY_DAYS = 30

export function awayJobPostsWhere(): Prisma.Sql {
  // An inlined literal, like rankScoreExprSql's: a bound number reaches Postgres typed by the driver, and a make_interval(days => $1)
  // whose parameter arrives as bigint finds no function.
  const since = Prisma.raw(`now() - interval '${JOB_POSTER_AWAY_DAYS} days'`)
  return Prisma.sql`l."status" = 'active' AND l."listingType" = 'job' AND l."affiliateUrl" IS NULL
    AND l."postedAt" < ${since}
    AND EXISTS (SELECT 1 FROM "Seller" s JOIN "Profile" p ON p."id" = s."ownerId" WHERE s."id" = l."sellerId"
      AND (p."lastSeenAt" IS NULL OR p."lastSeenAt" < ${since})
      AND NOT EXISTS (SELECT 1 FROM "Message" m WHERE m."senderProfileId" = p."id" AND m."createdAt" >= ${since}))`
}

/**
 * The poster's bell, in their language — sized like the apply-by notice (src/lib/apply-by-notice.ts: one-line title = the job's
 * own title, a body of about 110 characters). "Relist" / "Đăng lại" and "My listings" / "Tin của tôi" are the dashboard's labels.
 */
export const JOB_EXPIRED_NOTICE_COPY = {
  untitled: { en: 'Your job post', vi: 'Tin tuyển dụng của bạn' },
  body: {
    en: `Taken off the jobs board: ${JOB_POSTER_AWAY_DAYS} days with no sign-in or reply. Choose “Relist” in My listings to post it again.`,
    vi: `Tin đã gỡ khỏi bảng việc làm: ${JOB_POSTER_AWAY_DAYS} ngày không đăng nhập hay trả lời. Chọn “Đăng lại” ở Tin của tôi để đăng tiếp.`,
  },
} as const

/** One bell per post per day it expired — a re-run that day cannot tell them twice. */
export const jobExpiredBellId = (listingId: string, day: string): string => `job-expired-${listingId}-${day}`

/** Expire every job post whose poster is away, and leave each poster a bell; returns the ids. Run once a day (api/cron/daily-reminders). */
export async function expireAwayJobPosts(now: Date = new Date()): Promise<string[]> {
  const rows = await db.$queryRaw<{ id: string; title: string | null; ownerId: string | null; locale: string | null }[]>(Prisma.sql`
    UPDATE "Listing" l SET "status" = 'expired', "updatedAt" = (now() at time zone 'utc')
    WHERE ${awayJobPostsWhere()}
    RETURNING l."id", l."title",
      (SELECT s."ownerId"::text FROM "Seller" s WHERE s."id" = l."sellerId") AS "ownerId",
      (SELECT p."locale" FROM "Seller" s JOIN "Profile" p ON p."id" = s."ownerId" WHERE s."id" = l."sellerId") AS "locale"`)
  const ids = rows.map((r) => r.id)
  if (!ids.length) return ids
  const day = now.toISOString().slice(0, 10)
  const bells = rows.filter((r) => r.ownerId).map((r) => {
    const l = pickLocale(r.locale)
    return {
      id: jobExpiredBellId(r.id, day),
      recipientId: r.ownerId!,
      type: 'system',
      title: cutText((r.title ?? '').trim(), 80) || JOB_EXPIRED_NOTICE_COPY.untitled[l],
      body: JOB_EXPIRED_NOTICE_COPY.body[l],
      listingId: r.id,
      url: '/dashboard/listings',
    }
  })
  // The posts are already off the board; a failed bell is logged, never undoes that or fails the cron.
  if (bells.length) await db.notification.createMany({ data: bells, skipDuplicates: true }).catch((e) => console.error('[job-post-expiry] bells', e))
  for (const id of ids) {
    revalidatePublicPath(`/listings/${id}`)
    await reindexListing(id).catch((e) => console.error('[job-post-expiry] reindex', id, e))
    await dispatchListingEvent('listing.status_changed', id, undefined, { status: 'expired' }).catch((e) => console.error('[job-post-expiry] webhook', id, e))
  }
  revalidatePublicPath('/')
  revalidatePublicPath('/c/jobs')
  return ids
}
