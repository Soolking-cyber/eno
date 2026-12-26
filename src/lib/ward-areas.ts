import 'server-only'
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { wardAreaKey } from '@/lib/geo'
import { boundaryCacheKey, outlineArea } from '@/lib/geo-boundary'
import { provinceOf, wardOf } from '@/lib/vn-ward-pairs'

/**
 * The centres of wards, from the outlines the site keeps: what /api/geo/ward-areas answers with and what the browse map's places
 * stand on (/api/listings/map). ⛔ The outline cache only, never OpenStreetMap, and only real wards of the province the city names.
 */
type Area = { lat: number; lng: number; radiusM: number }

/**
 * Each cached outline's area, worked out once per process (an outline does not change; a re-fetch writes the same shape).
 * ⚠️ Outlines only: a cached miss is read again each time, so a ward OSM gains (the boundary route re-checks a miss after 30
 * days) is drawn without waiting for a restart (Opus gate).
 */
const areaMemo = new Map<string, Area>()

export type WardAreas = { areas: Record<string, Area>; cold: { keys: string[]; name: string; province: string }[]; failed?: true }

export async function wardAreasFor(pairs: readonly { city: string; ward: string }[]): Promise<WardAreas> {
  // key → the pair under its official province, for the pairs that are real wards. ⚠️ ONE WARD, MANY SPELLINGS: "Ho Chi Minh
  // City|Sài Gòn" and "Hồ Chí Minh|Sài Gòn" are one outline but two map keys, and each must get its centre (Opus gate).
  const wanted = new Map<string, { areaKeys: Set<string>; name: string; province: string }>()
  for (const { city, ward: asWritten } of pairs) {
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
      return { areas, cold, failed: true }
    }
  }
  for (const [k, w] of wanted) {
    const a = areaMemo.get(k)
    if (a) { for (const ak of w.areaKeys) areas[ak] = a; continue }
    if (!missed.has(k)) cold.push({ keys: [...w.areaKeys], name: w.name, province: w.province })
  }
  return { areas, cold }
}
