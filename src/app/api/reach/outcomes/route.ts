import { createHash, timingSafeEqual } from 'node:crypto'
import { NextResponse } from 'next/server'
import { EXPORT_SCHEMA_VERSION, minCellFromEnv } from '@/lib/outcome-cohorts'
import { buildReachExport } from '@/lib/outcome-export'
import { prismaSql } from '@/lib/outcome-store'

export const dynamic = 'force-dynamic'

/**
 * WEEKLY OUTCOME COHORTS FOR REACH (task 08). Read-only, aggregate-only, least privilege: channel × landing family × language × market
 * counts with a minimum cell size and complementary suppression. No person, id, query, URL or tracking parameter is in the answer.
 *
 * ⛔ DEFAULT OFF: answers 404 unless REACH_OUTCOMES_EXPORT=1 AND REACH_OUTCOMES_TOKEN is set (>= 32 chars). Reach's SERVER sends
 * `Authorization: Bearer <REACH_OUTCOMES_TOKEN>` (same value in both apps' env, set by the owner on the box; same pattern as
 * /api/partner-inbox/counts). Never cached. Optional env: REACH_OUTCOMES_MIN_CELL (integer >= 5, default 10).
 * Query: from, to (Monday dates YYYY-MM-DD, inclusive, <= 26 weeks, default the last 8 weeks), limit (<=500), cursor.
 * Headers out: ETag (the snapshot digest), X-Reach-Outcomes-Schema, X-Reach-Outcomes-Contract. If-None-Match -> 304.
 */
const NO_STORE = { 'Cache-Control': 'private, no-store' }
const digest = (s: string) => createHash('sha256').update(s).digest()

export async function GET(request: Request) {
  const token = process.env.REACH_OUTCOMES_TOKEN
  if (process.env.REACH_OUTCOMES_EXPORT !== '1' || !token || token.length < 32) return NextResponse.json({ error: 'not_found' }, { status: 404, headers: NO_STORE })
  const got = (request.headers.get('authorization') ?? '').replace(/^Bearer\s+/i, '')
  if (!got || !timingSafeEqual(digest(got), digest(token))) return NextResponse.json({ error: 'unauthorized' }, { status: 401, headers: NO_STORE })

  const url = new URL(request.url)
  const r = await buildReachExport(prismaSql, {
    from: url.searchParams.get('from'), to: url.searchParams.get('to'),
    limit: url.searchParams.get('limit'), cursor: url.searchParams.get('cursor'),
    minCell: minCellFromEnv(process.env.REACH_OUTCOMES_MIN_CELL), now: Date.now(),
  })
  if (!r.ok) return NextResponse.json({ error: r.error }, { status: r.status, headers: NO_STORE })
  const etag = `"${r.body.snapshot}"`
  const headers = { ...NO_STORE, ETag: etag, 'X-Reach-Outcomes-Schema': EXPORT_SCHEMA_VERSION, 'X-Reach-Outcomes-Contract': r.body.contractVersion }
  if (request.headers.get('if-none-match') === etag && !url.searchParams.get('cursor')) return new NextResponse(null, { status: 304, headers })
  return NextResponse.json(r.body, { headers })
}
