import { NextRequest, NextResponse } from 'next/server'
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { readJsonCapped } from '@/lib/api/body'
import { isBotRequest } from '@/lib/bot-ua'
import { serverConsent } from '@/lib/consent-value'
import { isCurrentUserAdminByClaims } from '@/lib/admin'
import { handleJourneyBeacon } from '@/lib/rental-journey-capture'
import { prismaSql } from '@/lib/outcome-store'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * Rental-journey event beacon (task 18). Always a bodyless 204. ⛔ DEFAULT OFF: nothing is written unless OUTCOME_SESSIONS=1 AND
 * RENTAL_JOURNEY_EVENTS=1 (set after scripts/rental-journey-ddl.mjs ran on that database). Same gate as /api/track/outcome.
 */
export async function POST(req: NextRequest) {
  const done = () => new NextResponse(null, { status: 204 })
  if (process.env.OUTCOME_SESSIONS !== '1' || process.env.RENTAL_JOURNEY_EVENTS !== '1') return done()
  const origin = req.headers.get('origin')
  if (origin) {
    let ok = false
    try { ok = new URL(origin).host === req.headers.get('host') } catch { ok = false }
    if (!ok) return done()
  }
  let body: Record<string, unknown>
  try { body = await readJsonCapped<Record<string, unknown>>(req) } catch { return done() }
  if (!body || typeof body !== 'object') return done()
  const rl = await rateLimit('track-rental-journey', clientIp(req), 60, '1 m')
  if (!rl.success) return done()
  const gate = { consent: serverConsent(req.headers).a, bot: isBotRequest(req), staff: await isCurrentUserAdminByClaims().catch(() => false) }
  try { await handleJourneyBeacon(prismaSql, body, gate) } catch (e) { console.error('[rental-journey-beacon]', e instanceof Error ? e.message : e) }
  return done()
}
