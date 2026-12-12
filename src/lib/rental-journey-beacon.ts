// CLIENT half of the rental-journey events (task 18). Consent-gated like the outcome beacon (src/lib/outcome-beacon.ts): it can only
// attach to a tab-session that landed WITH analytics consent, and sends two coarse labels (a district slug and a kind), never a budget,
// a rent, a URL, a search or an id. Never throws, never blocks.
import { hasAnalyticsConsent } from './consent'
import { analyticsExcluded } from './analytics-exclude'
import { logError } from './log'

/** The outcome beacon's tab-session key (not exported there; the two must stay equal). */
const SID_KEY = 'eno_osid'
export type JourneyEventKind = 'empty_result' | 'alternative_opened' | 'requirement_saved'

export function beaconJourney(kind: JourneyEventKind, district: string | null, band: string | null): void {
  if (typeof window === 'undefined' || process.env.NEXT_PUBLIC_OUTCOME_SESSIONS !== '1' || !hasAnalyticsConsent() || analyticsExcluded()) return
  try {
    const sid = sessionStorage.getItem(SID_KEY)
    if (!sid) return
    const body = JSON.stringify({ sid, kind, district: district ?? '', band: band ?? '' })
    if (navigator.sendBeacon && navigator.sendBeacon('/api/track/rental-journey', new Blob([body], { type: 'application/json' }))) return
    void fetch('/api/track/rental-journey', { method: 'POST', headers: { 'content-type': 'application/json' }, body, keepalive: true }).catch((e) => logError(e, { op: 'rental-journey-beacon.send' }))
  } catch { /* analytics must never break the page */ }
}
