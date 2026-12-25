import 'server-only'
import { db } from './db'
import { scopedListingWhere } from './edition-scope'
import { diverseFeedHead } from './feed-window'
import { cardJobPay } from './job-pay-label'
import { safeParse } from './serialize'
import { JOBS_CATEGORY_SLUG } from './job-pay-param'
import type { Prisma } from '@/generated/prisma/client'

/**
 * JOBS THAT STATE THEIR PAY COME FIRST (owner-approved 2026-12-25, hub question 80): in the default order of the Jobs list, on
 * /c/jobs and in /api/listings alike, and `?pay=stated` lists only them. "States its pay" is what the card can print: a price, or a
 * pay line it reads (job-pay-label.ts cardJobPay). That reading is code, not SQL, so the ids are worked out here, once a minute.
 */
const TTL_MS = 60_000
/** Far above the stock (54 jobs on 2026-12-25); newest first past it. */
const MAX_JOBS = 1_000
let memo: { at: number; ids: Promise<string[]> } | null = null

type PayRow = { title: string; price: number; priceUnit: string; attributes: string | null; affiliateUrl: string | null }

/** Does this job's card print a pay? The card's own rule (serialize.ts cardJobFacts): an employer's own job at 0 is "Negotiable". */
export function statesPay(l: PayRow): boolean {
  if (l.price > 0) return true
  if (!l.affiliateUrl) return false
  const salaryText = safeParse<Record<string, unknown> | null>(l.attributes, null)?.salaryText
  return cardJobPay({ title: l.title, salaryText, price: l.price, priceUnit: l.priceUnit }) !== null
}

async function readPaidJobIds(): Promise<string[]> {
  const rows = await db.listing.findMany({
    where: await scopedListingWhere({ category: { slug: JOBS_CATEGORY_SLUG }, verified: true, status: 'active' }, { teachers: true }),
    orderBy: [{ postedAt: 'desc' }, { id: 'desc' }],
    take: MAX_JOBS,
    select: { id: true, title: true, price: true, priceUnit: true, attributes: true, affiliateUrl: true },
  })
  return rows.filter(statesPay).map((r) => r.id)
}

export function paidJobIds(): Promise<string[]> {
  if (memo && Date.now() - memo.at < TTL_MS) return memo.ids
  const ids = readPaidJobIds()
  const mine = { at: Date.now(), ids }
  memo = mine
  // A failed read is never remembered.
  ids.catch(() => { if (memo === mine) memo = null })
  return ids
}

/** Testing seam. */
export function __resetPaidJobs() { memo = null }

/**
 * The head of the default feed (diverseFeedHead) with the jobs that state their pay dealt first. ⛔ THE PAGE AND THE API CUT THE
 * SAME HEAD: /c/jobs' first page and /api/listings' offsets both come from here, so Show more never repeats or skips a job. Paid jobs
 * past the window are in neither head and come in the tail (feedPageAfterHead excludes the head, nothing else).
 */
export async function paidJobsFirstHead<S extends Prisma.ListingSelect & { id: true }>(
  where: Prisma.ListingWhereInput,
  orderBy: Prisma.ListingOrderByWithRelationInput[],
  select: S,
  opts: { sharedSeats?: boolean; teachers?: boolean },
): Promise<Prisma.ListingGetPayload<{ select: S }>[]> {
  const ids = await paidJobIds()
  const head = (w: Prisma.ListingWhereInput) => diverseFeedHead(w, orderBy, select, { ...opts, goodsSeats: false } as Parameters<typeof diverseFeedHead<S>>[3])
  if (!ids.length) return head(where)
  const [paid, rest] = await Promise.all([
    head({ AND: [where, { id: { in: ids } }] }),
    head({ AND: [where, { id: { notIn: ids } }] }),
  ])
  return [...paid, ...rest]
}
