import { hasRealCoords, placeCoordinates, wardAreaKey } from '@/lib/geo'
import type { MapGlyph } from '@/lib/listing-map-glyph'

/**
 * THE BROWSE MAP'S POINTS: every place the WHOLE result set stands on, in one answer (/api/listings/map).
 *
 * The map used to pin only the rows the list had loaded: 12 of 5,502 rentals, so the view fitted itself to four stray towns
 * and showed China (measured on the live site, 2026-12-26). The live listings stand on ~1,200 distinct places, which the
 * database groups in ~20 ms, so the map gets them all at once and groups them itself (`clusterPoints`): a pan or a zoom
 * asks the server nothing.
 */
export type MapPoint = {
  /** What `?at=` asks for this place's listings by (`pointAt`). */
  at: string
  lat: number
  lng: number
  /** How many listings of the filtered set are here. */
  n: number
  /** The lowest ₫ price here; null when nothing here has one (a free item, a job, another currency). */
  min: number | null
  max: number | null
  glyph: MapGlyph
  /** The listing itself, when there is only one. */
  id?: string
  /** That one listing's currency, when it is not ₫ (`min` is then its price in it). */
  cur?: string
  /** Every listing here is a job (a price of 0 is then "Job", not "Free"). */
  job?: true
  /** The lowest monthly rent of a home here (a bike by the day beside it is left out). */
  mo?: number
  /** How many homes let by the month are here: `startsAt` needs them to be most of the group. */
  homes?: number
  /** What every price here is for: `sell/`, `rent/day`. Absent when they differ (a bike for sale beside one by the day). */
  per?: string
  /** Real logos of the employers hiring here, busiest first (schools/job-logos.ts); at most `POINT_LOGOS`. */
  logos?: string[]
  /** No stored point: this is the centre of the district or city the listings name, never an address. */
  approx?: true
}

/** One place's key: its exact stored point, or `~` and the area centre its rows fall back to. */
export function pointAt(lat: number, lng: number, approx = false): string {
  return `${approx ? '~' : ''}${lat},${lng}`
}

/** At most this many places in one `?at=` question (a tapped group). */
export const MAX_AT = 30

/** `?at=` read back: null for anything that is not a place. */
export function parseAt(value: string): { lat: number; lng: number; approx: boolean } | null {
  const m = /^(~?)(-?\d{1,3}(?:\.\d{1,20})?),(-?\d{1,3}(?:\.\d{1,20})?)$/.exec(value)
  if (!m) return null
  const lat = Number(m[2]), lng = Number(m[3])
  return hasRealCoords(lat, lng) ? { lat, lng, approx: m[1] === '~' } : null
}

/** Where a row stands: its stored point, else its area's centre. ⛔ null when the city is not one we know: a guess is no pin. */
export function rowPlace(
  r: { lat: number | null; lng: number | null; city: string | null; district: string | null },
  /** The centres of wards no hand point places (geo.ts wardAreaKey): Hội An stands in Hội An, not on Đà Nẵng's centre. */
  wardAreas?: Readonly<Record<string, { lat: number; lng: number }>> | null,
): { lat: number; lng: number; approx: boolean } | null {
  if (hasRealCoords(r.lat, r.lng)) return { lat: r.lat as number, lng: r.lng as number, approx: false }
  const ward = r.district ? wardAreas?.[wardAreaKey(r.city, r.district)] : undefined
  if (ward) return { lat: ward.lat, lng: ward.lng, approx: true }
  const p = placeCoordinates(r.city, r.district)
  return p.matched ? { lat: p.lat, lng: p.lng, approx: true } : null
}

/** How a job finds its employer's logo in the map's answer: `ILA Vietnam|Hồ Chí Minh`. */
export const logoKey = (employer: string, city: string | null | undefined): string => `${employer}|${city ?? ''}`

/** As many logos as fit under a count. */
export const POINT_LOGOS = 3

/**
 * What a group "starts at", or null when no one figure says it. ⛔ TRUE FOR WHAT IT NAMES: monthly rents are compared with monthly
 * rents only and one kind of price with its own kind, so 100K-a-day bikes never make an area of homes "from 100K"; and where the dearest is over ten times the cheapest
 * (a cable beside a phone), "from 30K" tells nobody anything, as on the place card (map-building-card.tsx).
 */
export function startsAt(places: readonly Pick<MapPoint, 'n' | 'min' | 'max' | 'mo' | 'homes' | 'per' | 'cur' | 'job'>[], towerMins: readonly number[] = []): number | null {
  const count = (l: readonly { n: number }[]) => l.reduce((s, p) => s + p.n, 0)
  const jobs = places.filter((p) => p.job)
  if (jobs.length) return count(jobs) * 2 >= count(places) ? null : startsAt(places.filter((p) => !p.job), towerMins)
  if (!places.length) return null
  const homes = places.filter((p) => p.mo !== undefined)
  if (homes.length) return homes.reduce((s, p) => s + (p.homes ?? 0), 0) * 2 >= count(places) ? Math.min(...homes.map((p) => p.mo!), ...towerMins) : null
  if (towerMins.length || places.some((p) => p.min === null || p.max === null || p.cur || !p.per || p.per !== places[0].per)) return null
  const low = Math.min(...places.map((p) => p.min!))
  return Math.max(...places.map((p) => p.max!)) > low * 10 ? null : low
}

export type Cluster<T> = { items: T[]; n: number; lat: number; lng: number }

/**
 * Groups the points that would overlap on screen. Greedy, busiest place first, so a group is named by where most of it is.
 * `project` is the map's own (world pixels at one zoom), so the groups depend on the zoom and never on the pan: nothing
 * regroups under a finger that only moves the map. The grid keeps it linear: 1,200 points in ~2 ms.
 */
export function clusterPoints<T extends { lat: number; lng: number; n: number }>(
  points: readonly T[], project: (p: T) => { x: number; y: number }, radius: number,
): Cluster<T>[] {
  const seeds = points.map((p) => ({ p, ...project(p) })).sort((a, b) => b.p.n - a.p.n || a.p.lat - b.p.lat || a.p.lng - b.p.lng)
  const out: (Cluster<T> & { x: number; y: number })[] = []
  const grid = new Map<string, number[]>()
  for (const s of seeds) {
    const cx = Math.floor(s.x / radius), cy = Math.floor(s.y / radius)
    let hit = -1, best = radius * radius
    for (let dx = -1; dx <= 1; dx++) for (let dy = -1; dy <= 1; dy++) {
      for (const i of grid.get(`${cx + dx}|${cy + dy}`) ?? []) {
        const d = (out[i].x - s.x) ** 2 + (out[i].y - s.y) ** 2
        if (d < best) { best = d; hit = i }
      }
    }
    if (hit >= 0) { out[hit].items.push(s.p); out[hit].n += s.p.n; continue }
    const key = `${cx}|${cy}`
    grid.set(key, [...(grid.get(key) ?? []), out.length])
    out.push({ items: [s.p], n: s.p.n, lat: s.p.lat, lng: s.p.lng, x: s.x, y: s.y })
  }
  return out.map(({ items, n, lat, lng }) => ({ items, n, lat, lng }))
}

/** A side of the "one city" window `denseBounds` looks through, in degrees (~55 km). */
const CELL = 0.5

/**
 * The box to open on when the reader named no area: the city with the most results, without its outliers. Fitting ALL points
 * is the map of the whole country, where one listing in Hà Nội takes the streets of Saigon off the screen. ⚠️ Only for a city with
 * CITY_PLACES places to show: 410 phones standing on four city centres opened on one bubble in an empty Hà Nội, so a sparse
 * result opens on everything, a count per city.
 */
const CITY_PLACES = 8
export function denseBounds(points: readonly { lat: number; lng: number; n: number }[]): [[number, number], [number, number]] | null {
  if (!points.length) return null
  const cells = new Map<string, number>()
  const cell = (p: { lat: number; lng: number }) => [Math.floor(p.lat / CELL), Math.floor(p.lng / CELL)] as const
  for (const p of points) { const k = cell(p).join('|'); cells.set(k, (cells.get(k) ?? 0) + p.n) }
  let top = '', topN = -1
  for (const k of cells.keys()) {
    const [a, b] = k.split('|').map(Number)
    let n = 0
    for (let i = -1; i <= 1; i++) for (let j = -1; j <= 1; j++) n += cells.get(`${a + i}|${b + j}`) ?? 0
    // The fuller cell wins a tie of windows, so the window sits on the city and not beside it.
    const score = n * 1e6 + (cells.get(k) ?? 0)
    if (score > topN) { topN = score; top = k }
  }
  const [ta, tb] = top.split('|').map(Number)
  const near = points.filter((p) => { const [a, b] = cell(p); return Math.abs(a - ta) <= 1 && Math.abs(b - tb) <= 1 })
  if (near.length < CITY_PLACES) {
    const lats = points.map((p) => p.lat), lngs = points.map((p) => p.lng)
    return [[Math.min(...lats), Math.min(...lngs)], [Math.max(...lats), Math.max(...lngs)]]
  }
  const total = near.reduce((s, p) => s + p.n, 0)
  const at = (axis: 'lat' | 'lng', q: number) => {
    let seen = 0
    const sorted = [...near].sort((a, b) => a[axis] - b[axis])
    for (const p of sorted) { seen += p.n; if (seen >= total * q) return p[axis] }
    return sorted[sorted.length - 1][axis]
  }
  return [[at('lat', 0.05), at('lng', 0.05)], [at('lat', 0.95), at('lng', 0.95)]]
}

/**
 * The area to search when the reader asks for "this area": what the map shows, as a centre, half its height (`radiusKm`) and half its
 * width (`wideKm`). ⚠️ Not a square inside it: a phone's map is tall and a computer's wide, and a square left out pins in plain sight.
 * null when the view is wider than a search can answer (geo-radius.ts, 25 km); a view of a few houses is searched 200 m around.
 */
export function searchAreaOf(view: { lat: number; lng: number; halfHeightKm: number; halfWidthKm: number }): { lat: number; lng: number; radiusKm: number; wideKm: number } | null {
  const [tall, wide] = [view.halfHeightKm, view.halfWidthKm]
  if (!(tall > 0 && wide > 0) || Math.max(tall, wide) > 25) return null
  const km = (n: number) => Math.max(0.2, Number(n.toFixed(2)))
  return { lat: Number(view.lat.toFixed(4)), lng: Number(view.lng.toFixed(4)), radiusKm: km(tall), wideKm: km(wide) }
}
