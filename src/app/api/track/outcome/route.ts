import { NextRequest, NextResponse } from 'next/server'
import { db } from '@/lib/db'
import { rateLimit } from '@/lib/ratelimit'
import { clientIp } from '@/lib/client-ip'
import { readJsonCapped } from '@/lib/api/body'
import { isBotRequest } from '@/lib/bot-ua'
import { serverConsent } from '@/lib/consent-value'
import { getCurrentProfileId, isCurrentUserAdminByClaims } from '@/lib/admin'
import { handleBeacon, type BeaconBody, type OwnershipCheck } from '@/lib/outcome-capture'
import { prismaSql } from '@/lib/outcome-store'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * Outcome-session beacon (task 08). Always a bodyless 204: analytics must never surface an error. Same-origin only; consent is read
 * from the SERVER cookie (fails closed); crawlers and staff are skipped; a withdrawn consent (`op:'revoke'`) deletes the session.
 * Stores four coarse labels and an opaque tab id: no IP, UA, referrer, URL or query. The per-IP limiter key is not stored.
 * ⛔ DEFAULT OFF: nothing is written unless OUTCOME_SESSIONS=1 (set after scripts/outcome-sessions-ddl.mjs ran on that database).
 */
export async function POST(req: NextRequest) {
  const done = () => new NextResponse(null, { status: 204 })
  const origin = req.headers.get('origin')
  if (origin) {
    let ok = false
    try { ok = new URL(origin).host === req.headers.get('host') } catch { ok = false }
    if (!ok) return done()
  }
  let body: BeaconBody
  try { body = await readJsonCapped<BeaconBody>(req) } catch { return done() }
  if (!body || typeof body !== 'object') return done()
  // A withdrawal is honoured even when the flag is off again (data captured while it was on); a missing table is harmless.
  // ⛔ Every DB-touching path sits behind the per-IP limiter, the revoke too (it deletes rows): only the flag-off, non-revoke case skips it, as it does no work.
  if (body.op !== 'revoke' && process.env.OUTCOME_SESSIONS !== '1') return done()
  const rl = await rateLimit('track-outcome', clientIp(req), 120, '1 m')
  if (!rl.success) return done()
  if (body.op === 'revoke') {
    try { await handleBeacon(prismaSql, body, { consent: false, bot: false, staff: false }, async () => null, Date.now(), await getCurrentProfileId().catch(() => null)) } catch (e) { console.error('[outcome-beacon]', e instanceof Error ? e.message : e) }
    return done()
  }

  const gate = {
    consent: serverConsent(req.headers).a,
    bot: isBotRequest(req),
    staff: body.op === 'action' || body.op === 'landing' ? await isCurrentUserAdminByClaims().catch(() => false) : false,
  }
  const owns: OwnershipCheck = async (kind, listingId) => {
    const me = await getCurrentProfileId()
    if (!me) return null
    if (kind === 'listing') {
      // edition-lint-allow: owner-scoped read, the caller must own the seller of this one listing (ownerId === me); it feeds no feed, search or count.
      const l = await db.listing.findUnique({ where: { id: listingId }, select: { sellerId: true, seller: { select: { ownerId: true } } } })
      return l && l.seller.ownerId === me ? { sellerId: l.sellerId } : null
    }
    const c = await db.conversation.findFirst({ where: { listingId, buyerProfileId: me }, select: { id: true } })
    return c ? { conversationId: c.id } : null
  }
  try { await handleBeacon(prismaSql, body, gate, owns) } catch (e) { console.error('[outcome-beacon]', e instanceof Error ? e.message : e) }
  return done()
}
