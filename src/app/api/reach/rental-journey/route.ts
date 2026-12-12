import { createHash, timingSafeEqual } from 'node:crypto'
import { NextResponse } from 'next/server'
import { minCellFromEnv, resolveRange } from '@/lib/outcome-cohorts'
import { prismaSql } from '@/lib/outcome-store'
import { rentalJourneyReport } from '@/lib/rental-journey-metrics'

export const dynamic = 'force-dynamic'

/**
 * RENTAL JOURNEY MEASUREMENT FOR REACH (task 18). Read-only, aggregate-only, same gate as /api/reach/outcomes: 404 unless
 * REACH_OUTCOMES_EXPORT=1 and REACH_OUTCOMES_TOKEN (>= 32 chars) are set; Bearer token; never cached. Cells are week x district x kind
 * of home with the same minimum cell size (REACH_OUTCOMES_MIN_CELL) and complementary folding. Query: from, to (Monday dates, <= 26 weeks).
 */
const NO_STORE = { 'Cache-Control': 'private, no-store' }
const digest = (s: string) => createHash('sha256').update(s).digest()

export async function GET(request: Request) {
  const token = process.env.REACH_OUTCOMES_TOKEN
  if (process.env.REACH_OUTCOMES_EXPORT !== '1' || !token || token.length < 32) return NextResponse.json({ error: 'not_found' }, { status: 404, headers: NO_STORE })
  const got = (request.headers.get('authorization') ?? '').replace(/^Bearer\s+/i, '')
  if (!got || !timingSafeEqual(digest(got), digest(token))) return NextResponse.json({ error: 'unauthorized' }, { status: 401, headers: NO_STORE })
  const url = new URL(request.url)
  const now = Date.now()
  const range = resolveRange({ from: url.searchParams.get('from'), to: url.searchParams.get('to') }, now)
  if (!range.ok) return NextResponse.json({ error: range.error }, { status: 400, headers: NO_STORE })
  const report = await rentalJourneyReport(prismaSql, { from: range.from, toExclusive: range.toExclusive, now, floor: minCellFromEnv(process.env.REACH_OUTCOMES_MIN_CELL) })
  return NextResponse.json({ ...report, weeks: range.weekKeys }, { headers: NO_STORE })
}
