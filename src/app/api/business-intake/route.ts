import { NextRequest, NextResponse } from 'next/server'
import { clientIp } from '@/lib/client-ip'
import { db } from '@/lib/db'
import { rateLimit } from '@/lib/ratelimit'
import { intakeMessage, validateIntake, type IntakeInput } from '@/lib/business-intake'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

/**
 * POST /api/business-intake — ucp.eno.vn's form: a shop's website and an email or Vietnamese phone number; staff import the
 * products by hand (owner, 2026-12-09). One Feedback row, kind 'business', worked in Admin › Partners (src/lib/partner-leads.ts).
 *
 * ⛔ ANONYMOUS BY DESIGN: called from ucp.<base> (proxy.ts SUBDOMAIN_SELF_WRITES admits it there), where no session exists, and
 * it never reads one — the tripwire in proxy.test.ts scans this file and its @/lib imports.
 * The gates, for an unauthenticated write a human triages (no mail or SMS is sent, so a flood costs rows, never money):
 *   · strict per-IP limit, 5 an hour, and a strict site-wide 300 a day — both FAIL CLOSED;
 *   · a hidden field and a minimum fill time — a bot is answered 201 and saved nowhere, so it learns nothing;
 *   · the proxy's cross-origin write guard (only eno's own pages may post here from a browser).
 * No Turnstile (plan review asked for it; dropped 2026-12-09): the widget's hostname list does not name ucp.eno.vn, so a
 * refusal there would turn away every real lead, and this route's worst case is the same as /api/feedback's, which has none.
 * The IP is used for the limit only, never stored (Decree 13/2023: data kept is what the stated purpose needs).
 */
export async function POST(req: NextRequest) {
  const ip = clientIp(req)
  const perIp = await rateLimit('business-intake', ip, 5, '1 h', { strict: true })
  if (!perIp.success) return NextResponse.json({ error: 'rate_limited' }, { status: 429 })

  let body: IntakeInput
  try { body = (await req.json()) as IntakeInput } catch { return NextResponse.json({ error: 'bad_body' }, { status: 400 }) }
  if (!body || typeof body !== 'object') return NextResponse.json({ error: 'bad_body' }, { status: 400 })

  const r = validateIntake(body)
  if (r.ok === 'drop') return NextResponse.json({ ok: true }, { status: 201 })
  if (!r.ok) return NextResponse.json({ error: r.error }, { status: 400 })
  // The site-wide cap bounds what a spread-out flood can write, and counts only leads about to be saved: a dropped bot or a
  // refused form never spends it (gate review, 2026-12-09). Reached, the form says "try later" — visible, never a fake success.
  const perDay = await rateLimit('business-intake-day', 'all', 300, '1 d', { strict: true })
  if (!perDay.success) {
    // 'busy', not 'rate_limited': the per-IP message ("too many tries from this connection") would be false for this sender,
    // and the form offers the email address instead, so a real lead still has a way in.
    console.warn('[business-intake] site-wide day cap reached')
    return NextResponse.json({ error: 'busy' }, { status: 429 })
  }

  try {
    await db.feedback.create({
      data: {
        kind: 'business',
        message: intakeMessage(r),
        email: r.contact.kind === 'email' ? r.contact.value : null,
        url: r.website,
        userAgent: req.headers.get('user-agent')?.slice(0, 400) || null,
      },
    })
  } catch (e) {
    console.error('[business-intake] create failed', (e as Error)?.message)
    return NextResponse.json({ error: 'save_failed' }, { status: 503 })
  }
  return NextResponse.json({ ok: true }, { status: 201 })
}
