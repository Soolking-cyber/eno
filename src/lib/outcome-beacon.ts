// CLIENT half of the outcome-session beacon (task 08). Consent-gated, never throws, never blocks. The tab-session id lives in
// sessionStorage (dies with the tab; not a cookie, so /privacy's cookie list is unchanged). Only the referrer HOST, utm_source,
// utm_medium and a click-id yes/no leave the page: never a URL, query, click id value or search term.
import { hasOutcomeConsent } from './consent'
import { analyticsExcluded } from './analytics-exclude'
import { logError } from './log'

const KEY = 'eno_osid'
/** Build-time switch (twin of the server's OUTCOME_SESSIONS): off = no request and no sessionStorage write from this module (a revoke is sent only by a tab that still holds an id). */
const on = () => process.env.NEXT_PUBLIC_OUTCOME_SESSIONS === '1'

function randomId(): string {
  const b = new Uint8Array(16)
  crypto.getRandomValues(b)
  return Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('')
}
function send(payload: Record<string, unknown>): void {
  try {
    const body = JSON.stringify(payload)
    if (navigator.sendBeacon && navigator.sendBeacon('/api/track/outcome', new Blob([body], { type: 'application/json' }))) return
    void fetch('/api/track/outcome', { method: 'POST', headers: { 'content-type': 'application/json' }, body, keepalive: true }).catch((e) => logError(e, { op: 'outcome-beacon.send' }))
  } catch { /* analytics must never break the page */ }
}
function sid(): string | null {
  try { return sessionStorage.getItem(KEY) } catch { return null }
}

/** Once per tab-session, only with Analytics consent given to a card that names this count (hasOutcomeConsent) and outside staff/preview hosts. */
export function beaconLanding(): void {
  if (typeof window === 'undefined' || !on() || !hasOutcomeConsent() || analyticsExcluded()) return
  try {
    if (sid()) return
    const id = randomId()
    sessionStorage.setItem(KEY, id)
    const p = new URLSearchParams(window.location.search)
    let refHost = ''
    try { refHost = document.referrer ? new URL(document.referrer).hostname : '' } catch { refHost = '' }
    if (refHost === window.location.hostname) refHost = ''
    send({
      op: 'landing', sid: id, path: window.location.pathname, lang: document.documentElement.lang || '',
      refHost, utmSource: p.get('utm_source') || '', utmMedium: p.get('utm_medium') || '',
      adClickId: !!(p.get('gclid') || p.get('gbraid') || p.get('wbraid') || p.get('msclkid')),
    })
  } catch { /* ignore */ }
}

/** An action in this tab-session: the server verifies it is the caller's own listing/thread. */
export function beaconAction(kind: 'listing' | 'contact', listingId: string | undefined): void {
  if (typeof window === 'undefined' || !on() || !listingId || !hasOutcomeConsent() || analyticsExcluded()) return
  const id = sid()
  if (id) send({ op: 'action', sid: id, kind, listingId })
}

/**
 * Consent withdrawn (or declined): delete this tab-session on the server and forget it here.
 * ⛔ WITH THE COLLECTION ON it is always sent, with or without a tab id: a signed-in person's account-level purge (every session tied to
 * their profile, from any tab or earlier visit) must not depend on THIS tab holding an id. The server purges by profile when it has one;
 * for a signed-out caller with no id it does nothing (a tab-session has no other link to a browser: no cookie, no fingerprint, no IP).
 * ⛔ WITH THE COLLECTION OFF (the default build) nothing is sent unless this tab still holds an id recorded while it was on: this runs on
 * EVERY consent answer, so otherwise each "Decline" on the cookie card would post to a tracking endpoint that never recorded anything.
 */
export function beaconRevoke(): void {
  if (typeof window === 'undefined') return
  const id = sid()
  if (!id && !on()) return
  send(id ? { op: 'revoke', sid: id } : { op: 'revoke' })
  try { sessionStorage.removeItem(KEY) } catch { /* ignore */ }
}
