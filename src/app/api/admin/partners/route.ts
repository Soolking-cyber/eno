import { NextRequest, NextResponse } from 'next/server'
import { getAdmin, getAdminForCount } from '@/lib/admin'
import { db } from '@/lib/db'
import { isLeadStatus, PARTNER_LEAD_KIND } from '@/lib/partner-leads'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const NO_STORE = { 'Cache-Control': 'private, no-store' }

/**
 * Admin › Partners (src/lib/partner-leads.ts): the shops that asked to join through ucp.eno.vn.
 *   GET   → { newLeads } — the nav badge's count (src/hooks/use-admin-count.ts): leads nobody has contacted yet.
 *   PATCH { id, status } → moves one lead along (New / Contacted / Imported / Not a fit). Only a 'business' row can be
 *         changed here, so this never touches the Feedback queue's own rows.
 * Admins only; never cached.
 */
export async function GET() {
  if (!(await getAdminForCount())) return NextResponse.json({ error: 'Forbidden' }, { status: 403, headers: NO_STORE })
  const newLeads = await db.feedback.count({ where: { kind: PARTNER_LEAD_KIND, status: 'open' } })
  return NextResponse.json({ newLeads }, { headers: NO_STORE })
}

export async function PATCH(req: NextRequest) {
  if (!(await getAdmin())) return NextResponse.json({ error: 'Forbidden' }, { status: 403, headers: NO_STORE })
  let body: { id?: unknown; status?: unknown }
  try { body = (await req.json()) as typeof body } catch { return NextResponse.json({ error: 'bad_body' }, { status: 400, headers: NO_STORE }) }
  const id = typeof body?.id === 'string' && body.id.length <= 64 ? body.id : null
  if (!id) return NextResponse.json({ error: 'no_id' }, { status: 400, headers: NO_STORE })
  if (!isLeadStatus(body.status)) return NextResponse.json({ error: 'invalid_status' }, { status: 400, headers: NO_STORE })
  const r = await db.feedback.updateMany({ where: { id, kind: PARTNER_LEAD_KIND }, data: { status: body.status } })
  if (r.count === 0) return NextResponse.json({ error: 'not_found' }, { status: 404, headers: NO_STORE })
  return NextResponse.json({ ok: true, status: body.status }, { headers: NO_STORE })
}
