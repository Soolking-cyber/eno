import { isIsoDay, validThroughOf } from '@/lib/apply-by'
import { publishesJobPosting } from '@/lib/listing-jsonld'

/**
 * WHEN A LIVE LISTING IS KNOWN TO END — the listing page's `unavailable_after` robots rule (owner, 2026-12-10: "yes tag
 * and deploy"). Google: "Do not show this page in search results after the specified date/time", and it crawls the URL
 * far less after it (developers.google.com/search/docs/crawling-indexing/robots-meta-tag). Google's job rules ask for an
 * expired job to leave Search in time ("Failure to take timely action on expired jobs may result in a manual action").
 *
 * ⛔ ONLY A JOB THAT PUBLISHES A JobPosting AND STATES ITS APPLY-BY DAY (listing-jsonld.ts publishesJobPosting) — the end of
 * that day in Vietnam, the instant its `validThrough` names. Those are exactly the pages Reach reports to Google's Indexing
 * API within the hour when their JobPosting changes (Reach app/api/_google-jobs.ts), so an employer who moves the day later
 * has Google read the new one before the old passes.
 * ⛔ NOT IMPORTED RENTALS, though their sweep looks like a schedule (review, 2026-12-10, REFUTED): a source that re-posts an
 * ad moves its postedAt forward and the row lives on for weeks, while Google — which recrawls a young site slowly, and a
 * URL past its date far less — would keep the first date and drop a page that is still live. Their own 404 at the sweep is
 * the signal Google's docs ask for. Not a job without the markup either: nothing tells Google when its day moves.
 *
 * ISO 8601 in UTC: Google takes ISO 8601, and an RFC 822 date's comma would split the comma-separated robots value.
 */
export type ListingEndFacts = {
  listingType: string | null
  attributes: Record<string, unknown> | null
  imported: boolean
  status: string
  sellerHasOwner: boolean
  sellerIsBusiness: boolean
  sellerOfficialPartner: boolean
}

export function listingEndsAt(l: ListingEndFacts): string | null {
  if (l.listingType !== 'job' || !publishesJobPosting(l)) return null
  const day = l.attributes?.applyBy
  const end = isIsoDay(day) ? validThroughOf(day) : null
  return end ? new Date(end).toISOString() : null
}
