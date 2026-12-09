import 'server-only'
import type { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { pickLocale } from '@/lib/admin-macros'
import { isIsoDay, storedApplyBy, vnDay } from '@/lib/apply-by'
import { scopedListingWhere } from '@/lib/edition-scope'
import { cutText } from '@/lib/feed-text'
import { isHiringPost } from '@/lib/job-listing'

/**
 * ⛔ THE "APPLY BY" NOTICE (owner, 2026-12-09: "tell them"). A first-party job's "Apply by" day (apply-by.ts) closes it the
 * day after: listing-jsonld.ts publishes no JobPosting (Google Jobs drops it) and the jobs board hides it (board.ts) — but
 * the listing itself stays live on eno.vn, and nothing told the employer. This tells them, once.
 *
 *   · WHO: a LIVE (active + verified) hiring post (isHiringPost: Jobs, `job` intent) posted HERE — `affiliateUrl` null, so
 *     never a linked job (scripts/import-jobs.ts expires those itself) — on a storefront someone owns, whose stored day
 *     is a real one BEFORE today in Vietnam (the day itself still takes applications, as the board and the markup read it).
 *   · WHAT: one bell row in the owner's language (EN/VI) — the photo pass's shape (listing-photo-pass.ts PHOTO_BELLS):
 *     type 'system' (eno speaking about the poster's own listing), titled with the job's own title, linking the listing's
 *     edit page, where the day is changed. The body names the other way out: "Mark sold" in My listings, the close a job
 *     has (dashboard-listing-row.tsx). ⛔ THE BELL ONLY — no push (the push opt-in promises what sends one: PushEventList,
 *     push-opt-in-card.tsx, which has no line for this) and no email (eno.vn emails no seller about a listing's state).
 *   · ONCE PER LISTING PER DAY STATED (the Trustpilot invite's D3, trustpilot-invite.ts): a hidden RECORD row
 *     (`apply-by-noticed-<listing>-<day>`, type 'job_apply_by_noticed', read — RECORD_ONLY_NOTIFICATION_TYPES: no bell
 *     shows or deletes it) is inserted ON CONFLICT DO NOTHING, and the bell is written only when this run inserted the
 *     record, in the same transaction. So a re-run, a parallel run or a deleted bell never tells them twice about the same
 *     day — and a day the employer EXTENDS is another record: when that one passes too, they hear again.
 *   · RUN by the daily-reminders cron (09:00 ICT), at most MAX_PER_RUN bells a run (the rest wait for tomorrow, newest
 *     jobs first); FAIL-SOFT per listing — a failed write is logged and retried on the next run, never fails the cron.
 */
export const APPLY_BY_NOTICE = {
  /** The visible row: eno's own copy about the poster's own listing. */
  type: 'system',
  /** The hidden "told" record (notification-scope.ts RECORD_ONLY_NOTIFICATION_TYPES). */
  recordType: 'job_apply_by_noticed',
  /** Bells per run. */
  MAX_PER_RUN: 100,
  /** Rows read per run — every live first-party job that states a day; a run that reads this many logs it. */
  SCAN_MAX: 2000,
} as const

/** The record's id: one per listing per stated day — what makes the notice once-only (an INSERT that conflicts is a no-op). */
export const applyByNoticeRecordId = (listingId: string, applyBy: string): string => `apply-by-noticed-${listingId}-${applyBy}`
/** The bell's id, deterministic for the same reason. */
export const applyByNoticeBellId = (listingId: string, applyBy: string): string => `apply-by-bell-${listingId}-${applyBy}`
/** Where the bell goes: the edit page, where the day is changed. */
export const applyByNoticeUrl = (listingId: string): string => `/listings/${listingId}/edit`

/**
 * The words, in the owner's language. ⚠️ SIZED FOR THE BELL (review, 2026-12-09): a 'system' row's title is ONE line beside
 * its time and its body is clamped to THREE lines of the 320px popover (notification-bell.tsx `line-clamp-3`) — about 110
 * characters — so the body is fixed text that fits (what happened, what it costs, both ways out), and the job is named by
 * the row's TITLE: its own public title, so a poster with several jobs knows which (the line truncates; the link opens it).
 * "Mark sold" / "Đã bán" and "My listings" / "Tin của tôi" are the labels the dashboard shows (dashboard-listing-row.tsx,
 * dashboard-nav.tsx) — the way a job is closed.
 */
export const APPLY_BY_NOTICE_COPY = {
  /** The title when a listing somehow has none. */
  untitled: { en: 'Your job post', vi: 'Tin tuyển dụng của bạn' },
  body: {
    en: '“Apply by” day passed: it’s off Google Jobs and eno’s jobs board. Extend the date, or mark it sold in My listings.',
    vi: 'Quá hạn nộp hồ sơ, tin đã rời Google Jobs và bảng việc làm eno. Hãy gia hạn, hoặc chọn “Đã bán” ở Tin của tôi.',
  },
} as const

/** The bell's title and body for an owner's stored locale (anything but 'vi' reads English — admin-macros.ts pickLocale). */
export function applyByNoticeText(locale: string | null | undefined, jobTitle: string | null | undefined): { title: string; body: string } {
  const l = pickLocale(locale)
  return { title: cutText((jobTitle ?? '').trim(), 80) || APPLY_BY_NOTICE_COPY.untitled[l], body: APPLY_BY_NOTICE_COPY.body[l] }
}

/**
 * The selection, as a filter (the edition scope is added by the read). The stored day is inside the `attributes` JSON
 * string, so the query only narrows to rows that mention it; pastApplyBy reads it properly.
 */
export const APPLY_BY_NOTICE_WHERE = {
  status: 'active',
  verified: true,
  affiliateUrl: null,
  listingType: 'job',
  category: { slug: 'jobs' },
  seller: { ownerId: { not: null } },
  attributes: { contains: '"applyBy"' },
} satisfies Prisma.ListingWhereInput

const NOTICE_SELECT = {
  id: true, title: true, status: true, verified: true, affiliateUrl: true, listingType: true, attributes: true,
  category: { select: { slug: true } },
  seller: { select: { ownerId: true, owner: { select: { locale: true } } } },
} satisfies Prisma.ListingSelect

export type ApplyByNoticeRow = Prisma.ListingGetPayload<{ select: typeof NOTICE_SELECT }>

/**
 * The stored "Apply by" day when it has PASSED (before `today`, a Vietnamese day) on a listing the notice is for — else null.
 * Pure: the read's filter again, field by field, so the claim can re-check a row it re-reads, and a test can reach it.
 */
export function pastApplyBy(row: Pick<ApplyByNoticeRow, 'status' | 'verified' | 'affiliateUrl' | 'listingType' | 'attributes' | 'category' | 'seller'>, today: string): string | null {
  if (row.status !== 'active' || row.verified !== true || row.affiliateUrl != null || !row.seller?.ownerId) return null
  if (!isHiringPost(row.category?.slug, row.listingType)) return null
  const day = storedApplyBy(row.attributes)
  return isIsoDay(day) && day < today ? day : null
}

/**
 * Tell every employer whose job's day has passed and who has not been told about that day: at most MAX_PER_RUN bells.
 * `due` counts the jobs found waiting (this run's bells included).
 */
export async function sendApplyByNotices(now: Date = new Date()): Promise<{ notified: number; due: number }> {
  const today = vnDay(now.getTime())
  const rows = await db.listing.findMany({
    where: await scopedListingWhere(APPLY_BY_NOTICE_WHERE),
    select: NOTICE_SELECT,
    orderBy: [{ postedAt: 'desc' }, { id: 'asc' }],
    take: APPLY_BY_NOTICE.SCAN_MAX,
  })
  if (rows.length >= APPLY_BY_NOTICE.SCAN_MAX) console.warn('[cron] apply-by notices: the read hit SCAN_MAX — the oldest jobs were not looked at', { scanMax: APPLY_BY_NOTICE.SCAN_MAX })
  const past = rows.flatMap((row) => {
    const applyBy = pastApplyBy(row, today)
    return applyBy ? [{ row, applyBy }] : []
  })
  if (!past.length) return { notified: 0, due: 0 }
  // The records already written, in one read, so a day already told costs nothing and never takes a slot in the cap.
  const told = new Set(
    (await db.notification.findMany({
      where: { id: { in: past.map((p) => applyByNoticeRecordId(p.row.id, p.applyBy)) } },
      select: { id: true },
    })).map((n) => n.id),
  )
  const waiting = past.filter((p) => !told.has(applyByNoticeRecordId(p.row.id, p.applyBy)))
  let notified = 0
  for (const p of waiting.slice(0, APPLY_BY_NOTICE.MAX_PER_RUN)) {
    try {
      if (await noticeOnce(p.row.id, p.applyBy, today)) notified++
    } catch (e) {
      console.error('[cron] apply-by notice failed for', p.row.id, e)
    }
  }
  return { notified, due: waiting.length }
}

/**
 * One listing: re-read it (the employer may have changed the day, or closed the job, since the read), then the record and
 * the bell in ONE transaction — the bell only when this call inserted the record. True only when it told them.
 */
export async function noticeOnce(listingId: string, applyBy: string, today: string): Promise<boolean> {
  return db.$transaction(async (tx) => {
    // edition-lint-allow: one listing re-read by id, already selected through scopedListingWhere by sendApplyByNotices.
    const row = await tx.listing.findUnique({ where: { id: listingId }, select: NOTICE_SELECT })
    const ownerId = row?.seller?.ownerId
    if (!row || !ownerId || pastApplyBy(row, today) !== applyBy) return false
    const recorded = await tx.notification.createMany({
      data: [{ id: applyByNoticeRecordId(listingId, applyBy), recipientId: ownerId, type: APPLY_BY_NOTICE.recordType, title: '', listingId, read: true }],
      skipDuplicates: true,
    })
    if (recorded.count === 0) return false
    const { title, body } = applyByNoticeText(row.seller.owner?.locale, row.title)
    await tx.notification.createMany({
      data: [{ id: applyByNoticeBellId(listingId, applyBy), recipientId: ownerId, type: APPLY_BY_NOTICE.type, title, body, listingId, url: applyByNoticeUrl(listingId) }],
      skipDuplicates: true,
    })
    return true
  })
}
