import 'server-only'
import { Prisma } from '@/generated/prisma/client'
import { REVER_BUILDINGS } from '@/generated/rever-buildings'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { radiusBoundingBox, type RadiusQuery } from '@/lib/geo-radius'
import { rowPlace } from '@/lib/map-points'
import { unplacedWard } from '@/lib/geo'
import { wardAreasFor } from '@/lib/ward-areas'

/**
 * THE AREA A READER SEARCHES FROM THE BROWSE MAP (`mapArea=<half its width, km>` beside lat/lng/radiusKm, half its height): what the map DRAWS inside it. The plain area
 * filter asks for a stored point, which 45 % of listings do not have — the map showed 20 jobs on Hà Nội and searching there found none
 * (26 Dec 2026). So three things are in: a stored point in the box; a listing with none whose district's or city's centre (where the
 * map stands it) is in the box; and the units of a building whose pin is. ⚠️ "Near you" does not send it: a listing known only as
 * "Hà Nội" is not one within 5 km of anybody.
 */
export const MAP_AREA_PARAM = 'mapArea'

/** Half the searched area's width in km, under the radius's own bound; null when the area is not one searched from the map. */
export function mapAreaWidth(sp: URLSearchParams): number | null {
  const n = Number(sp.get(MAP_AREA_PARAM) || NaN)
  return n > 0 && n <= 25 ? n : null
}

export const NO_POINT: Prisma.ListingWhereInput = { OR: [{ lat: null }, { lng: null }, { lat: 0, lng: 0 }] }

/** The ward centres for the rows that name a ward and no point. Past the bound a row stands on its city. */
export async function wardsOf(rows: readonly { city: string; district: string | null; lat: number | null }[]) {
  const pairs = new Map<string, { city: string; ward: string }>()
  for (const r of rows) {
    const w = r.lat === null || r.lat === 0 ? unplacedWard(r) : null
    if (w) pairs.set(`${w.province}|${w.name}`, { city: w.province, ward: w.name })
  }
  return pairs.size ? wardAreasFor([...pairs.values()].slice(0, 400)) : null
}

type Unplaced = { city: string; district: string | null; lat: number; lng: number }
const TTL_MS = 5 * 60_000
let kept: { at: number; rows: Promise<Unplaced[]> } | null = null

/** Every (city, district) the site's listings without a point name, and where the map stands it. */
async function unplaced(): Promise<Unplaced[]> {
  if (!kept || Date.now() - kept.at > TTL_MS) {
    const mine: { at: number; rows: Promise<Unplaced[]> } = { at: Date.now(), rows: Promise.resolve([]) }
    kept = mine
    mine.rows = (async () => {
      const names = await db.listing.groupBy({ by: ['city', 'district'], where: await scopedListingWhere(NO_POINT) })
      const wards = await wardsOf(names.map((n) => ({ ...n, lat: null })))
      // Without the ward centres this answers, and is asked again next time instead of kept.
      if (wards?.failed && kept === mine) kept = null
      return names.flatMap((n) => {
        const p = rowPlace({ ...n, lat: null, lng: null }, wards?.areas)
        return p ? [{ ...n, lat: p.lat, lng: p.lng }] : []
      })
    })()
    mine.rows.catch(() => { if (kept === mine) kept = null }) // a failed read is asked again
    return mine.rows
  }
  return kept.rows
}

export async function mapAreaWhere(area: RadiusQuery, wideKm: number): Promise<Prisma.ListingWhereInput> {
  const { minLat, maxLat } = radiusBoundingBox(area)
  const { minLng, maxLng } = radiusBoundingBox({ ...area, radiusKm: wideKm })
  const b = { minLat, maxLat, minLng, maxLng }
  const inside = (p: { lat: number; lng: number }) => p.lat >= b.minLat && p.lat <= b.maxLat && p.lng >= b.minLng && p.lng <= b.maxLng
  const towers = Object.values(REVER_BUILDINGS)
  const inTowers = towers.filter(inside).map((t) => t.slug)
  const named = (await unplaced()).filter(inside).map(({ city, district }) => ({ city, district }))
  const loose: Prisma.ListingWhereInput = { OR: [{ buildingKey: null }, { buildingKey: { notIn: towers.map((t) => t.slug) } }] }
  return {
    OR: [
      { AND: [{ lat: { gte: minLat, lte: maxLat }, lng: { gte: minLng, lte: maxLng } }, loose] },
      ...(named.length ? [{ AND: [NO_POINT, loose, { OR: named }] }] : []),
      ...(inTowers.length ? [{ buildingKey: { in: inTowers } }] : []),
    ],
  }
}

/** Tests only. */
export function __resetMapAreaForTests(): void { kept = null }
