/**
 * OPTIONAL SECONDHAND STUDY GATE (task 21). ⛔ GATE ONLY: no page, no export, no figure. `secondhandStudyGate` answers "enough evidence"
 * or "insufficient evidence" with the reason, from summary counts of the listing data (no listing text, ids or sellers cross this
 * function). A study may be written only while it returns ok; a gate that cannot be read or is missing a number says insufficient.
 *
 * Thresholds (documented here, one place; change = a decision, not a tweak):
 *  - at least 6 groups (model or kind x condition) each with >= 30 distinct listings and >= 10 distinct sellers,
 *  - no seller above 25% of any counted group's listings (one shop must not be the study),
 *  - a stated condition on >= 80% of the counted listings (a "used" price needs to say how used),
 *  - the listings span >= 60 days (a snapshot is not a trend),
 *  - at most 10% of the counted listings are imports of a partner's own feed (it is their pricing, not the market's).
 */
export const SECONDHAND_THRESHOLDS = {
  minGroups: 6, minListingsPerGroup: 30, minSellersPerGroup: 10, maxTopSellerShare: 0.25, minConditionShare: 0.8, minSpanDays: 60, maxImportShare: 0.1,
} as const

export type SecondhandGroup = { listings: number; sellers: number; topSellerListings: number }
export type SecondhandEvidence = { groups: SecondhandGroup[]; withCondition: number; total: number; spanDays: number; imported: number }
export type SecondhandGate = { ok: true } | { ok: false; reason: string }

export function secondhandStudyGate(e: SecondhandEvidence | null | undefined): SecondhandGate {
  const t = SECONDHAND_THRESHOLDS
  if (!e || !Array.isArray(e.groups) || ![e.withCondition, e.total, e.spanDays, e.imported].every(Number.isFinite)) return { ok: false, reason: 'insufficient evidence: the listing data could not be read' }
  const solid = e.groups.filter((g) => g.listings >= t.minListingsPerGroup && g.sellers >= t.minSellersPerGroup)
  if (solid.length < t.minGroups) return { ok: false, reason: `insufficient evidence: ${solid.length} group(s) with >= ${t.minListingsPerGroup} listings from >= ${t.minSellersPerGroup} sellers, need ${t.minGroups}` }
  const dominated = solid.filter((g) => g.topSellerListings / g.listings > t.maxTopSellerShare)
  if (dominated.length) return { ok: false, reason: `insufficient evidence: ${dominated.length} group(s) where one seller is over ${t.maxTopSellerShare * 100}% of the listings` }
  if (e.total <= 0 || e.withCondition / e.total < t.minConditionShare) return { ok: false, reason: `insufficient evidence: condition is stated on under ${t.minConditionShare * 100}% of listings` }
  if (e.spanDays < t.minSpanDays) return { ok: false, reason: `insufficient evidence: data spans ${e.spanDays} days, need ${t.minSpanDays}` }
  if (e.imported / e.total > t.maxImportShare) return { ok: false, reason: `insufficient evidence: over ${t.maxImportShare * 100}% of listings are imported feeds` }
  return { ok: true }
}
