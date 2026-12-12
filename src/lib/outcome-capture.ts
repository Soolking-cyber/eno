// Server decision for the outcome beacon (task 08), separated from the route so it is unit-testable with fakes.
// ⛔ A session exists ONLY when: Analytics consent is in force on THIS request (server cookie, fails closed), the UA is not a crawler,
// the caller is not a staff browser, and the request is same-origin. Everything else returns 'skipped' and stores nothing.
import { labelLanding, type LandingSignals } from './outcome-channel'
import { ACTION_CREDIT_WINDOW_MS } from './outcome-cohorts'
import { insertAction, insertSession, purgeProfileSessions, purgeSession, sessionStartedAt, SID_RE, type Sql } from './outcome-store'

export type BeaconBody = {
  op?: unknown; sid?: unknown; path?: unknown; lang?: unknown
  refHost?: unknown; utmSource?: unknown; utmMedium?: unknown; adClickId?: unknown
  kind?: unknown; listingId?: unknown
}
export type Gate = { consent: boolean; bot: boolean; staff: boolean }
export type OwnershipCheck = (kind: 'listing' | 'contact', listingId: string) => Promise<{ sellerId?: string; conversationId?: string } | null>

const str = (v: unknown, max: number) => (typeof v === 'string' ? v.slice(0, max) : null)

export type Result = { status: 'recorded' | 'skipped' | 'purged' | 'invalid' }

export async function handleBeacon(sql: Sql, body: BeaconBody, gate: Gate, owns: OwnershipCheck, now: number = Date.now(), profileId: string | null = null): Promise<Result> {
  const sid = typeof body.sid === 'string' && SID_RE.test(body.sid) ? body.sid : null
  // A withdrawal is always honoured, consent or not: this tab's session (when it has an id) and, for a signed-in caller, every session
  // tied to their profile. A tab with no id still purges by profile; a signed-out caller with no id has nothing to purge.
  if (body.op === 'revoke') {
    if (sid) await purgeSession(sql, sid)
    if (profileId) await purgeProfileSessions(sql, profileId)
    return sid || profileId ? { status: 'purged' } : { status: 'invalid' }
  }
  if (!sid) return { status: 'invalid' }
  if (!gate.consent || gate.bot || gate.staff) return { status: 'skipped' }

  if (body.op === 'landing') {
    const signals: LandingSignals = {
      refHost: str(body.refHost, 120), utmSource: str(body.utmSource, 60), utmMedium: str(body.utmMedium, 60), adClickId: body.adClickId === true,
    }
    const l = labelLanding({ ...signals, path: str(body.path, 200), htmlLang: str(body.lang, 12) })
    const ok = await insertSession(sql, { id: sid, ...l })
    return { status: ok ? 'recorded' : 'skipped' }
  }

  if (body.op === 'action') {
    const kind = body.kind === 'listing' || body.kind === 'contact' ? body.kind : null
    const listingId = str(body.listingId, 60)
    if (!kind || !listingId || !/^[A-Za-z0-9_-]+$/.test(listingId)) return { status: 'invalid' }
    const started = await sessionStartedAt(sql, sid)
    if (started == null || now < started || now > started + ACTION_CREDIT_WINDOW_MS) return { status: 'skipped' }
    // The claim must be TRUE for the signed-in caller (their listing / their thread); the export re-verifies from the marketplace rows.
    const own = await owns(kind, listingId)
    if (!own) return { status: 'skipped' }
    await insertAction(sql, { sessionId: sid, kind, listingId, conversationId: own.conversationId, sellerId: own.sellerId })
    return { status: 'recorded' }
  }
  return { status: 'invalid' }
}
