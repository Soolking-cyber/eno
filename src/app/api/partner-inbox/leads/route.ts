import { createHash, timingSafeEqual } from 'node:crypto'
import { NextResponse } from 'next/server'
import { blockedPairs, goneBuyers, MAX_PAGE, NOTICE_FROM, partnerLeadsAfter } from '@/lib/partner-chat-leads'

export const dynamic = 'force-dynamic'

/**
 * THE PARTNER LEADS FOR REACH (owner, 2026-12-15 — src/lib/partner-chat-leads.ts says what a lead carries, and why never a message).
 * Reach's server asks with `Authorization: Bearer <PARTNER_LEADS_TOKEN>` — ITS OWN TOKEN, never the partner-inbox counter's: that
 * one only ever unlocked a number, this one unlocks people's names and contact details (opus plan review 2026-12-15).
 * ⛔ The leads (GET) are OFF (404) unless PARTNER_LEADS_EXPORT=1 AND the token is set (≥ 32 characters). The deleted-accounts check (POST)
 * needs only the token: switching the export off must never stop Reach learning whose details to delete (/privacy's "within a day" —
 * opus review 2026-12-15). Never cached.
 * ⛔ PARTNER_LEADS_FROM (an ISO time, set at the deploy that publishes the /privacy paragraph): no enquiry before it is ever exported
 * (opus gate 2026-12-15). Missing or invalid = the leads stay off. Never earlier than NOTICE_FROM, whatever the setting says. For the
 * owner's 30-day backfill (2026-12-15) set it to 2026-11-15T00:00:00+07:00, NOT the deploy time: the later of the two wins, so a
 * deploy-time value silently drops the backfill.
 *   GET  ?after=<ISO time>&afterId=<chat id>&limit=<≤200> → { leads, next } — the chats first written after that point, oldest first.
 *   POST { buyerIds: [...] } → { gone: [...], blocked: [{ buyerId, sellerId }] } — which of those accounts were deleted, and who has
 *   since blocked a partner shop (or its owner), so Reach removes what it holds about them.
 */
const NO_STORE = { 'Cache-Control': 'private, no-store' }
const digest = (s: string) => createHash('sha256').update(s).digest()

function refused(request: Request, exporting: boolean): NextResponse | null {
  const token = process.env.PARTNER_LEADS_TOKEN
  if ((exporting && process.env.PARTNER_LEADS_EXPORT !== '1') || !token || token.length < 32) return NextResponse.json({ error: 'not_found' }, { status: 404, headers: NO_STORE })
  const got = (request.headers.get('authorization') ?? '').replace(/^Bearer\s+/i, '')
  // Fixed-size digests, so the comparison takes the same time whatever was sent.
  if (!got || !timingSafeEqual(digest(got), digest(token))) return NextResponse.json({ error: 'unauthorized' }, { status: 401, headers: NO_STORE })
  return null
}

export async function GET(request: Request) {
  const no = refused(request, true)
  if (no) return no
  const p = new URL(request.url).searchParams
  const from = new Date(process.env.PARTNER_LEADS_FROM || 'x')
  if (Number.isNaN(from.getTime())) return NextResponse.json({ error: 'not_found' }, { status: 404, headers: NO_STORE })
  const asked = new Date(p.get('after') || 0)
  if (Number.isNaN(asked.getTime())) return NextResponse.json({ error: 'bad_after' }, { status: 400, headers: NO_STORE })
  // Before the floor: from the floor itself, with no key — (first_at, key) > (floor, '') takes an enquiry AT the floor, never one before.
  const floor = from < NOTICE_FROM ? NOTICE_FROM : from
  const after = asked < floor ? floor : asked
  const afterId = asked < floor ? '' : (p.get('afterId') || '').slice(0, 120)
  const limit = Number(p.get('limit')) || MAX_PAGE
  return NextResponse.json(await partnerLeadsAfter(after, afterId, limit), { headers: NO_STORE })
}

export async function POST(request: Request) {
  const no = refused(request, false)
  if (no) return no
  const body = (await request.json().catch(() => null)) as { buyerIds?: unknown } | null
  const ids = Array.isArray(body?.buyerIds) ? (body!.buyerIds as unknown[]).filter((x): x is string => typeof x === 'string') : null
  if (!ids) return NextResponse.json({ error: 'bad_body' }, { status: 400, headers: NO_STORE })
  // Reach asks 1,000 at a time; more is refused, never cut short (an unchecked id would read as "still there").
  if (ids.length > 5000) return NextResponse.json({ error: 'too_many_ids' }, { status: 413, headers: NO_STORE })
  const [gone, blocked] = await Promise.all([goneBuyers(ids), blockedPairs(ids)])
  return NextResponse.json({ gone, blocked }, { headers: NO_STORE })
}
