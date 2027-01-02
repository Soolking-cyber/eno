import { scopedListingWhere } from '@/lib/edition-scope'
import { appReviewGate } from '@/lib/app-review-gates'
import 'server-only'
import { cache } from 'react'
import { db } from '@/lib/db'
import type { Prisma } from '@/generated/prisma/client'
import { serializeListingCard, LISTING_CARD_SELECT } from '@/lib/serialize'
import { dayCoarse } from '@/lib/last-seen'
import type { SerializedListingCard } from '@/lib/types'
import { isMissingRelation, reviewBasis, type ReviewBasis } from '@/lib/service-deal'

// ── Seller display metrics (SellerCard / storefront / PDP) ───────────────────────
//
// The ONLY honest-by-construction decomposition of a Seller row into buyer-facing
// signals. Two rules are load-bearing and MUST NOT be softened:
//
//   1. The raw responseRate number NEVER leaves the server. Seller.responseRate
//      defaults to 100 (a lie for a seller with no history), so exposing "100%"
//      would fabricate trust. We only ever emit a coarse bucket label.
//   2. The response bucket is SUPPRESSED (key: null) below RESPONSE_MIN_CONVOS
//      buyer-initiated conversations in the trust window, AND whenever the row lacks
//      a responseMetricAt receipt (the nightly job's n>=5 write marker). NOTE the
//      Wilson bound alone is NOT a substitute for these gates — wilsonLowerBound(3,3)
//      ≈ 0.65, not ~0 — which is why trust.ts gates its responseQ term on the same
//      receipt. A fresh seller shows nothing, never a placeholder.
//
// convoCount is the 90d Conversation count the caller already has (it's computed by
// the trust engine as `conversations90`, or via one indexed
// db.conversation.count({ sellerId, createdAt: gte 90d })). By construction every
// Conversation is buyer-opened, so this IS the buyer-initiated count.

/** Minimum 90d buyer conversations before any responsiveness label is shown. */
export const RESPONSE_MIN_CONVOS = 5
/** responseRate at/above this reads as "responds quickly" with a sub-hour median, and as "usually replies
 *  within a day" without one. ⚠️ src/lib/response-signal.ts mirrors this number by READING this line
 *  (response-signal.test.ts) — keep it a plain `const NAME = <number>`. */
const RESPONSE_FAST_RATE = 80
/** Below this replied-within-24h rate the label says what was measured: most buyers had no reply within a day (owner, 2027-01-02;
 *  it used to show nothing, and two schools with 17 of a month's 19 job chats looked like any other). Never that no reply comes. */
const RESPONSE_DAY_FLOOR = 50
// HONESTY GATE — flipped true 2026-07-23: recomputeResponseRates() (response-rate.ts,
// nightly via the daily-reminders cron, backfilled first) now measures the real
// replied-within-24h rate + median first-reply gap over 90d buyer conversations.
// The flag alone is NOT the whole gate: a seller the job has never written (thin
// history, n<5 at every run) still carries the fabricated =100 DEFAULT, so both the
// display bucket below and the trust responseQ term additionally require a non-null
// Seller.responseMetricAt — the compute job's write receipt. That per-row gate is
// what closes the crossing-the-threshold race (a seller reaching 5 convos midday
// would otherwise pass the live convoCount gate while still holding the default;
// dual external review caught it, 2026-07-23).
export const RESPONSE_METRIC_IS_REAL: boolean = true

/**
 * `key` names the CLAIM, one per label: 'fast' (rate ≥ RESPONSE_FAST_RATE AND a sub-hour median),
 * 'usuallyDay' (rate ≥ RESPONSE_FAST_RATE without it), 'day' (rate ≥ RESPONSE_DAY_FLOOR), 'seldom' (below it). ⚠️ Every
 * consumer today reads only its truthiness — seller-card.tsx, pdp-shop-link.tsx, trust-meta.tsx and
 * /api/sellers/[id] (which ships `{ en, vi }` and never the key) — so every label looks alike: plain grey words, never praise;
 * it exists so a consumer that ever maps keys to text or style cannot give two different claims one
 * look.
 */
export type ResponseBucket = {
  key: 'fast' | 'usuallyDay' | 'day' | 'seldom' | null
  en: string
  vi: string
}

/** Seller fields the responsiveness bucket reads — raw values stay server-side. */
type ResponseSellerInput = {
  responseRate: number | null
  responseTime: string | null
  /** recomputeResponseRates()'s write receipt — null means the row still holds the
   *  fabricated =100 default and MUST stay suppressed regardless of convoCount. */
  responseMetricAt: Date | string | null
}

/**
 * Coarse, honest responsiveness label. Returns key:null (render NOTHING) when there
 * is no real track record. Never exposes the raw responseRate number.
 */
export function responseBucket(seller: ResponseSellerInput, convoCount: number): ResponseBucket {
  const SUPPRESS: ResponseBucket = { key: null, en: '', vi: '' }
  // Flag off = the compute job isn't live anywhere; row-level receipt missing = the
  // job has never measured THIS seller. Either way the stored number is the =100
  // default and any label would launder it — show nothing.
  if (!RESPONSE_METRIC_IS_REAL || !seller.responseMetricAt) return SUPPRESS
  // No current track record → suppress even if once measured (the 90d window slid).
  if (convoCount < RESPONSE_MIN_CONVOS) return SUPPRESS

  // No number is no measurement, never a bad one.
  const rate = seller.responseRate
  if (rate == null) return SUPPRESS
  const time = (seller.responseTime ?? '').toLowerCase()
  // "<1h" signalled by a high replied-within-24h rate AND a sub-hour median gap —
  // either alone can mislead (a seller who answers 1 of 10 threads instantly has a
  // sub-hour median but is not "quick").
  const subHour = time.includes('hour') || time.includes('minute') || time.includes('min')
  // ⚠️ "QUICKLY", NEVER "WITHIN AN HOUR": the evidence is a MEDIAN gap, and a median under an hour does
  // not make "usually replies within an hour" true — half the first replies may take longer.
  if (rate >= RESPONSE_FAST_RATE && subHour) {
    return { key: 'fast', en: 'Responds quickly', vi: 'Phản hồi nhanh' }
  }
  // At RESPONSE_FAST_RATE without the sub-hour median, say what was measured: `responseRate` IS the share
  // of buyer threads answered within 24h, so at ≥80% "usually replies within a day" restates the number
  // rather than rounding it (UX program 2, 2026-10-05). It used to fall through to the 50–79% label, which
  // under-told a seller who answers four buyers in five the same day.
  if (rate >= RESPONSE_FAST_RATE) {
    return { key: 'usuallyDay', en: 'Usually replies within a day', vi: 'Thường trả lời trong ngày' }
  }
  // "Within a day" must be TYPICAL to be claimed: majority replied within 24h.
  if (rate >= RESPONSE_DAY_FLOOR) {
    return { key: 'day', en: 'Responds within a day', vi: 'Phản hồi trong ngày' }
  }
  // The words of src/lib/response-signal.ts, for the same seller.
  return { key: 'seldom', en: 'Often no reply within a day', vi: 'Thường không phản hồi trong ngày' }
}

/** Client-safe metrics bundle for SellerCard / storefront / PDP seller block. */
export type SellerMetrics = {
  responseBucket: ResponseBucket
  /** Presence as a UTC day string ('YYYY-MM-DD') or null — NEVER the raw timestamp.
   *  Day-coarse so the client can compute the bucket at render time (the PDP is
   *  30d-ISR; a server-computed bucket would freeze — see src/lib/last-seen.ts). */
  lastSeenDay: string | null
  memberSinceYear: number
  reviewCount: number
  rating: number
  trustScore: number
  trustTier: string
}

/** Seller fields sellerMetrics reads. Raw responseRate/responseTime/lastSeenAt are
 *  consumed here and only the bucketed/day-coarse results escape — never add the
 *  raw values to the return shape. */
type MetricsSellerInput = ResponseSellerInput & {
  memberSince: Date | string
  reviewCount: number
  rating: number
  trustScore: number
  trustTier: string
  /** The owning Profile's presence heartbeat (seller.owner.lastSeenAt); optional so
   *  guest sellers (no owner) and older call sites simply surface nothing. */
  lastSeenAt?: Date | string | null
}

/**
 * Decompose a Seller row into the display bundle SellerCard/storefront/PDP consume.
 * `convoCount` is the seller's 90d conversation count (see module header).
 */
export function sellerMetrics(seller: MetricsSellerInput, convoCount: number): SellerMetrics {
  const since = seller.memberSince instanceof Date ? seller.memberSince : new Date(seller.memberSince)
  return {
    responseBucket: responseBucket(seller, convoCount),
    lastSeenDay: dayCoarse(seller.lastSeenAt ?? null),
    memberSinceYear: since.getFullYear(),
    reviewCount: seller.reviewCount,
    rating: seller.rating,
    trustScore: seller.trustScore,
    trustTier: seller.trustTier,
  }
}

export type SellerReviewPreview = {
  /**
   * The review's id — present ONLY while the `ugc-safety` review gate is on, for its Report control
   * (plan R5). Off, the preview payload (also served by /api/listings/[id] and /api/sellers/[id]) is
   * byte-for-byte what it was.
   */
  id?: string
  author: string
  rating: number
  text: string
  verified: boolean
  /**
   * What the review is OF when it came through a seller-confirmed service deal (Review.basis — 'rental' | 'lesson' |
   * 'service', src/lib/service-deal.ts): the badge then reads "Confirmed rental / lesson / service" — never "Verified"
   * (spec v3 A1). Present ONLY when set, so a goods review's preview is byte-for-byte what it was.
   */
  basis?: ReviewBasis
  createdAt: string
}

export type TopSellerReviews = {
  reviews: SellerReviewPreview[]
  total: number
  avg: number
}

/**
 * Top `take` reviews for a seller, verified-buyer first then most-recent, plus the
 * denormalized total/avg (read off Seller.reviewCount/rating — zero extra aggregate).
 * Resilient to the pre-migration schema: if the provenance columns don't exist yet,
 * falls back to the legacy select (nothing shows the verified badge). Mirrors the
 * loadReviews pattern in seller-storefront.tsx.
 */
export const topSellerReviews = cache(async (sellerId: string, take = 2, known?: { total: number; avg: number }): Promise<TopSellerReviews> => {
  // Bounded fetch (verified-first can't be expressed as an index-only order without a
  // provenance sort key that may not exist), then stable-sort in JS and slice.
  const SCAN = Math.max(20, take * 5)
  const [seller, rows] = await Promise.all([
    // Skip the seller lookup when the caller already holds reviewCount/rating (the PDP
    // has them on the serialized listing) — otherwise read the denormalized totals.
    known ? Promise.resolve(null) : db.seller.findUnique({ where: { id: sellerId }, select: { reviewCount: true, rating: true } }),
    (async () => {
      // Three column sets, widest first: with Review.basis (scripts/deal-confirmation-ddl.mjs), without it, and the
      // legacy set from before the provenance columns — each step down only when the wider one is not in this database.
      try {
        return await db.review.findMany({
          where: { sellerId },
          orderBy: { createdAt: 'desc' },
          take: SCAN,
          select: { id: true, author: true, rating: true, text: true, createdAt: true, conversationId: true, authorProfileId: true, basis: true },
        })
      } catch (e) {
        // ⛔ ONLY A MISSING COLUMN steps down to the provenance set (codex, 2026-11-11): after any other failure that set would
        // show a confirmed rental as "Verified buyer". Then the no-badge set below — no badge beats a wrong one.
        if (!isMissingRelation(e)) {
          const plain = await db.review.findMany({ where: { sellerId }, orderBy: { createdAt: 'desc' }, take: SCAN, select: { id: true, author: true, rating: true, text: true, createdAt: true } })
          return plain.map((r) => ({ ...r, conversationId: null as string | null, authorProfileId: null as string | null, basis: null as string | null }))
        }
        try {
          const noBasis = await db.review.findMany({
            where: { sellerId },
            orderBy: { createdAt: 'desc' },
            take: SCAN,
            select: { id: true, author: true, rating: true, text: true, createdAt: true, conversationId: true, authorProfileId: true },
          })
          return noBasis.map((r) => ({ ...r, basis: null as string | null }))
        } catch {
          const legacy = await db.review.findMany({
            where: { sellerId },
            orderBy: { createdAt: 'desc' },
            take: SCAN,
            select: { id: true, author: true, rating: true, text: true, createdAt: true },
          })
          return legacy.map((r) => ({ ...r, conversationId: null as string | null, authorProfileId: null as string | null, basis: null as string | null }))
        }
      }
    })(),
  ])

  const withIds = appReviewGate('ugc-safety')
  const mapped: SellerReviewPreview[] = rows.map((r) => {
    const verified = !!(r.conversationId || r.authorProfileId)
    const basis = verified ? reviewBasis(r.basis) : null
    return {
      ...(withIds ? { id: r.id } : {}),
      author: r.author,
      rating: r.rating,
      text: r.text,
      verified,
      ...(basis ? { basis } : {}),
      createdAt: r.createdAt.toISOString(),
    }
  })
  // Verified-buyer first, then most recent (stable — rows already came in desc order).
  mapped.sort((a, b) => (a.verified === b.verified ? 0 : a.verified ? -1 : 1))

  return {
    reviews: mapped.slice(0, take),
    total: known?.total ?? seller?.reviewCount ?? mapped.length,
    avg: known?.avg ?? seller?.rating ?? 0,
  }
})

/**
 * Other verified+active listings from the same seller, excluding the current one,
 * serialized as cards (LISTING_CARD_SELECT — the cheap projection), newest first.
 * For the PDP "More from this seller" shelf; parallelize into the page's Promise.all.
 *
 * `after` (the current listing's `postedAt`) picks the ones posted just BEFORE it instead of the shop's newest, going round to the
 * newest once the oldest is reached. Each listing is then linked from its shop's neighbouring pages that pass `after`: with the newest alone, the 325 pages of
 * one shop all linked the same ten (2026-12-20), and Google asks for a link to every page that matters
 * (developers.google.com/search/docs/crawling-indexing/links-crawlable). A seller with `take` others or fewer gets them all either way.
 */
export const sameSellerListings = cache(
  async (sellerId: string, excludeListingId: string, take = 10, after: Date | null = null): Promise<SerializedListingCard[]> => {
    // ⚠️ scopedListingWhere IS MANDATORY HERE, NOT THE RAW FRAGMENT. This predicate already carries
    // a top-level `sellerId`, so spreading the fragment would either overwrite the exclusion (a leak)
    // or overwrite the caller's sellerId (the wrong shelf). AND-composition keeps both.
    const read = async (narrow: Prisma.ListingWhereInput, n: number) => db.listing.findMany({
      where: await scopedListingWhere({ sellerId, verified: true, status: 'active', ...narrow }),
      // `id` breaks the ties: a shop's import can post hundreds of rows at one instant.
      orderBy: [{ postedAt: 'desc' }, { id: 'desc' }],
      take: n,
      select: LISTING_CARD_SELECT,
    })
    const older = after
      ? await read({ id: { not: excludeListingId }, OR: [{ postedAt: { lt: after } }, { postedAt: after, id: { lt: excludeListingId } }] }, take)
      : []
    // Short of `take`, `older` holds every older row, so the rest are all newer: first, and the shelf stays newest first.
    const newest = older.length < take ? await read({ id: { notIn: [excludeListingId, ...older.map((r) => r.id)] } }, take - older.length) : []
    return [...newest, ...older].map(serializeListingCard)
  },
)
