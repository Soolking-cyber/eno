// Server decision for the rental-journey beacon (task 18); the route is a thin shell so this is testable with a fake Sql.
// A row exists ONLY when the tab-session exists (it was created with analytics consent, outcome-capture.ts) and the request passes the
// same gate (consent now, not a crawler, not staff). No consent -> nothing is stored and the report says "not counted".
import { ACTION_CREDIT_WINDOW_MS } from './outcome-cohorts'
import { SID_RE, sessionStartedAt, type Sql } from './outcome-store'
import { RENT_CHECK_KINDS } from './rent-check'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
import type { Gate } from './outcome-capture'

export const JOURNEY_EVENT_KINDS = ['empty_result', 'alternative_opened', 'requirement_saved'] as const
const SLUGS = new Set(DISTRICTS.map((d) => d.slug).filter((s) => s !== 'all'))

export async function handleJourneyBeacon(sql: Sql, body: Record<string, unknown>, gate: Gate, now: number = Date.now()): Promise<{ status: 'recorded' | 'skipped' | 'invalid' }> {
  const sid = typeof body.sid === 'string' && SID_RE.test(body.sid) ? body.sid : null
  const kind = (JOURNEY_EVENT_KINDS as readonly unknown[]).includes(body.kind) ? (body.kind as string) : null
  const district = typeof body.district === 'string' ? body.district : ''
  const band = typeof body.band === 'string' ? body.band : ''
  if (!sid || !kind) return { status: 'invalid' }
  if (district && !SLUGS.has(district)) return { status: 'invalid' }
  if (band && !(RENT_CHECK_KINDS as readonly string[]).includes(band)) return { status: 'invalid' }
  if (!gate.consent || gate.bot || gate.staff) return { status: 'skipped' }
  const started = await sessionStartedAt(sql, sid)
  // Journey events are not bounded by the 24 h action credit, but a session that does not exist (no consent at landing) cannot carry one.
  if (started == null || now < started || now > started + 7 * ACTION_CREDIT_WINDOW_MS) return { status: 'skipped' }
  const n = await sql.exec(
    `INSERT INTO rental_journey_event (session_id, kind, district, band) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING`,
    [sid, kind, district, band],
  )
  return { status: n > 0 ? 'recorded' : 'skipped' }
}
