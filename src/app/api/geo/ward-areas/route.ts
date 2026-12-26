/**
 * THE CENTRES OF THE WARDS ON THE BROWSE MAP (owner 2026-12-10: "resolve still open", after a seller's Hội An listing was
 * drawn on the Đà Nẵng city centre). A listing with no stored point is pinned by geo.ts's hand-typed city and district
 * centres; a ward they do not know fell back to its city's centre — every Hội An listing on Đà Nẵng's. The explorer sends
 * the (city, ward) pairs of its unplaced map rows and gets back each ward's centre (geo-boundary.ts outlineArea, from the
 * outline /api/geo/boundary keeps), keyed by geo.ts wardAreaKey.
 *
 * ⛔ READS THE OUTLINE CACHE ONLY, NEVER OPENSTREETMAP: one SELECT for the pairs asked. A known ward with no cached outline
 * comes back in `cold` under its official province, and the explorer asks /api/geo/boundary for it — the one route that may
 * call OSM, with its own allow-list and limits — so a cold ward is fetched once and warm for everyone after.
 * ⛔ ONLY A WARD OF THE PROVINCE THE CITY NAMES reaches the database (vn-ward-pairs.ts provinceOf + isWardOf); anything else is
 * dropped before it, so this answers nothing that is not a real place and adds no cache rows.
 */
import 'server-only'
import { NextRequest, NextResponse } from 'next/server'
import { wardAreasFor } from '@/lib/ward-areas'

export const runtime = 'nodejs'

/** Pairs per request: a map page's unplaced rows name a handful of wards; more is not a map. */
const MAX_PAIRS = 40

export async function GET(req: NextRequest) {
  const asked = req.nextUrl.searchParams.getAll('w').slice(0, MAX_PAIRS)
  const pairs = asked.flatMap((raw) => {
    const bar = raw.indexOf('|')
    return raw.length > 160 || bar < 1 ? [] : [{ city: raw.slice(0, bar).trim(), ward: raw.slice(bar + 1).trim() }]
  })
  const { areas, cold, failed } = await wardAreasFor(pairs)
  if (failed) return NextResponse.json({ areas, cold }, { headers: { 'Cache-Control': 'no-store' } })
  return NextResponse.json(
    { areas, cold },
    // A cold ward warms within minutes of the explorer asking for it: then a short edge life, else an hour.
    { headers: { 'Cache-Control': cold.length ? 'public, max-age=60, s-maxage=300' : 'public, max-age=3600, s-maxage=3600, stale-while-revalidate=86400' } },
  )
}
