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
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { wardAreaKey } from '@/lib/geo'
import { boundaryCacheKey, outlineArea } from '@/lib/geo-boundary'
import { provinceOf, wardOf } from '@/lib/vn-ward-pairs'

export const runtime = 'nodejs'

/** Pairs per request: a map page's unplaced rows name a handful of wards; more is not a map. */
const MAX_PAIRS = 40

type Area = { lat: number; lng: number; radiusM: number }

/**
 * Each cached outline's area, worked out once per process (an outline does not change; a re-fetch writes the same shape).
 * ⚠️ Outlines only: a cached miss is read again each time, so a ward OSM gains (the boundary route re-checks a miss after 30
 * days) is drawn without waiting for a restart (Opus gate).
 */
const areaMemo = new Map<string, Area>()

export async function GET(req: NextRequest) {
  const asked = req.nextUrl.searchParams.getAll('w').slice(0, MAX_PAIRS)
  // key → the pair under its official province, for the pairs that are real wards. ⚠️ ONE WARD, MANY SPELLINGS: "Ho Chi Minh
  // City|Sài Gòn" and "Hồ Chí Minh|Sài Gòn" are one outline but two map keys, and each must get its centre (Opus gate).
  const wanted = new Map<string, { areaKeys: Set<string>; name: string; province: string }>()
  for (const raw of asked) {
    if (raw.length > 160) continue
    const bar = raw.indexOf('|')
    if (bar < 1) continue
    const city = raw.slice(0, bar).trim()
    const asWritten = raw.slice(bar + 1).trim()
    const province = provinceOf(city)
    // The ward's own name: every spelling of it is one outline, under the key /api/geo/boundary keeps it by.
    const name = asWritten && province ? wardOf(asWritten, province) : null
    if (!name || !province) continue
    const k = boundaryCacheKey('ward', name, province)
    const w = wanted.get(k) ?? { areaKeys: new Set<string>(), name, province }
    w.areaKeys.add(wardAreaKey(city, asWritten))
    wanted.set(k, w)
  }

  const areas: Record<string, Area> = {}
  const cold: { keys: string[]; name: string; province: string }[] = []
  const unread = [...wanted.keys()].filter((k) => !areaMemo.has(k))
  // Read and known to have no outline (OSM has none), or one that cannot be drawn: the city's centre is all there is.
  const missed = new Set<string>()
  if (unread.length) {
    try {
      const rows = await db.$queryRaw<{ key: string; geojson: unknown; found: boolean }[]>(Prisma.sql`
        SELECT "key", "geojson", "found" FROM "GeoBoundary" WHERE "key" IN (${Prisma.join(unread)})
      `)
      for (const r of rows) {
        const area = r.found ? outlineArea(r.geojson as Parameters<typeof outlineArea>[0]) : null
        if (!area) { missed.add(r.key); continue }
        // Bounded: past 4,000 the oldest goes (there are 3,321 wards, one key each).
        if (areaMemo.size >= 4000) areaMemo.delete(areaMemo.keys().next().value as string)
        areaMemo.set(r.key, area)
      }
    } catch {
      // The cache unreadable: every pin stays on its city's centre, as before — never an error on the map.
      return NextResponse.json({ areas, cold }, { headers: { 'Cache-Control': 'no-store' } })
    }
  }
  for (const [k, w] of wanted) {
    const a = areaMemo.get(k)
    if (a) { for (const ak of w.areaKeys) areas[ak] = a; continue }
    if (!missed.has(k)) cold.push({ keys: [...w.areaKeys], name: w.name, province: w.province })
  }
  return NextResponse.json(
    { areas, cold },
    // A cold ward warms within minutes of the explorer asking for it: then a short edge life, else an hour.
    { headers: { 'Cache-Control': cold.length ? 'public, max-age=60, s-maxage=300' : 'public, max-age=3600, s-maxage=3600, stale-while-revalidate=86400' } },
  )
}
