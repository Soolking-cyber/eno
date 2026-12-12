import { firstValidListingBySeller, type ListingEvent } from '@/lib/outcome-contract'

/**
 * COMPLETION AND QUALITY OF THE SECOND-HAND SELLER JOURNEY (task 17), from journey events of LOCAL TEST LISTINGS only. Pure.
 * Quality is reported WITH completion, never instead: a funnel that only counts publishes rewards junk, so the rejection and duplicate
 * rates and the abandonment rate sit in the same answer.
 *  · first valid publication: the outcome contract's rule (task 07): one per seller, held/rejected/removed/staff/test/bot/retry never count
 *  · time to completion: journey start -> that first valid publication
 *  · rejection rate: journeys with at least one refused submission / journeys that submitted at least once
 *  · duplicate rate: duplicate-blocked submissions / all submissions (a double tap or a repeat of a live listing)
 *  · abandonment rate: journeys with no valid publication whose last event is older than `abandonAfterMs` / journeys that started
 * Rates are `null` with a zero denominator, never 0%.
 */
export type JourneyKind = 'started' | 'submitted' | 'rejected' | 'duplicate_blocked' | 'published' | 'held' | 'removed'
export type JourneyEvent = {
  journeyId: string
  sellerId: string
  at: number
  kind: JourneyKind
  listingId?: string
  /** Shared by retries of one publish. */
  attemptKey?: string
  /** Test / staff / bot flags, as the contract has them. */
  isTest?: boolean
  isStaff?: boolean
}

export type JourneyMetrics = {
  started: number
  submitted: number
  validPublications: number
  firstValidPublications: { sellerId: string; listingId: string; at: number }[]
  /** ms from a journey's start to its seller's first valid publication; null when none. */
  timeToCompletionMs: Record<string, number | null>
  medianTimeToCompletionMs: number | null
  rejectionRate: { num: number; den: number; rate: number | null }
  duplicateRate: { num: number; den: number; rate: number | null }
  abandonmentRate: { num: number; den: number; rate: number | null }
}

const rate = (num: number, den: number) => ({ num, den, rate: den === 0 ? null : num / den })

export function journeyMetrics(events: readonly JourneyEvent[], now: number, abandonAfterMs = 24 * 3600_000): JourneyMetrics {
  const byJourney = new Map<string, JourneyEvent[]>()
  for (const e of events) {
    if (!byJourney.has(e.journeyId)) byJourney.set(e.journeyId, [])
    byJourney.get(e.journeyId)!.push(e)
  }
  const stateOf = (k: JourneyKind): ListingEvent['state'] | null => (k === 'published' ? 'public' : k === 'held' ? 'held' : k === 'rejected' ? 'rejected' : k === 'removed' ? 'removed' : null)
  const listingEvents: ListingEvent[] = events.flatMap((e) => {
    const state = stateOf(e.kind)
    return state ? [{ sellerId: e.sellerId, listingId: e.listingId ?? e.journeyId, publicAt: e.at, state, attemptKey: e.attemptKey ?? null, isTest: false, isStaff: !!e.isStaff }] : []
  })
  // `isTest` is how a LOCAL test listing is marked here; the whole data set is local, so the flag excludes nothing by itself.
  const { firsts } = firstValidListingBySeller(listingEvents)
  const firstBySeller = new Map(firsts.map((f) => [f.sellerId, f]))

  let started = 0, submitted = 0, rejectedJ = 0, abandoned = 0, dupes = 0, submissions = 0
  const timeToCompletionMs: Record<string, number | null> = {}
  for (const [id, evs] of byJourney) {
    evs.sort((a, b) => a.at - b.at)
    const start = evs.find((e) => e.kind === 'started')
    if (start) started++
    const subs = evs.filter((e) => e.kind === 'submitted').length
    const dup = evs.filter((e) => e.kind === 'duplicate_blocked').length
    submissions += subs + dup
    dupes += dup
    if (subs + dup > 0) submitted++
    if (evs.some((e) => e.kind === 'rejected')) rejectedJ++
    const first = firstBySeller.get(evs[0].sellerId)
    const done = !!first && evs.some((e) => e.kind === 'published' && e.listingId === first.listingId)
    timeToCompletionMs[id] = done && start ? first!.publicAt - start.at : null
    if (start && !done && now - evs[evs.length - 1].at >= abandonAfterMs) abandoned++
  }
  const times = Object.values(timeToCompletionMs).filter((t): t is number => t !== null).sort((a, b) => a - b)
  const median = times.length === 0 ? null : times.length % 2 ? times[(times.length - 1) / 2] : (times[times.length / 2 - 1] + times[times.length / 2]) / 2
  return {
    started, submitted,
    validPublications: firsts.length,
    firstValidPublications: firsts.map((f) => ({ sellerId: f.sellerId, listingId: f.listingId, at: f.publicAt })),
    timeToCompletionMs, medianTimeToCompletionMs: median,
    rejectionRate: rate(rejectedJ, submitted),
    duplicateRate: rate(dupes, submissions),
    abandonmentRate: rate(abandoned, started),
  }
}
