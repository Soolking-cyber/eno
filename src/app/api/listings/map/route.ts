/**
 * THE BROWSE MAP'S PLACES (src/lib/map-points.ts says why): every point the filtered result set stands on, with how many
 * listings are there and what they cost. `?at=<place>` (up to MAX_AT, repeated) answers the cards of those places instead.
 *
 * ⛔ IT SHARES `resolveFeedFilters` AND `scopedListingWhere` WITH THE FEED AND THE BUILDING PINS: a bubble that says 40 must
 * open the 40 the list beside it counts.
 * ⚠️ A unit of a project the building pins draw is left out here (/api/listings/buildings counts it): once, not twice.
 * `towers=0` keeps them: the map asks so when those pins could not be read.
 */
import { NextRequest, NextResponse } from 'next/server'
import { Prisma } from '@/generated/prisma/client'
import { db } from '@/lib/db'
import { scopedListingWhere } from '@/lib/edition-scope'
import { migrateLegacyCategoryParams } from '@/lib/taxonomy'
import { REVER_BUILDINGS } from '@/generated/rever-buildings'
import { mapGlyphFor, type MapGlyph } from '@/lib/listing-map-glyph'
import { logoKey, MAX_AT, parseAt, POINT_LOGOS, pointAt, rowPlace, type MapPoint } from '@/lib/map-points'
import { NO_POINT, wardsOf } from '@/lib/map-area'
import { serializeListingCard, LISTING_CARD_SELECT } from '@/lib/serialize'
import { localizeListingTitles } from '@/lib/translate'
import { priceUnitSuffix } from '@/lib/price-unit'
import { jobLogos } from '@/lib/schools/job-logos'
import { resolveFeedFilters } from '../feed-query'

/** One tapped place's cards: as many as its card's strip shows. */
const CARDS = 12
/** More places than the whole site stands on today, by three times: a bound, not a page. */
const MAX_POINTS = 4000
/** What counts as a home for the monthly rent an area starts at: a motorbike by the month is not one. */
const HOMES: ReadonlySet<MapGlyph> = new Set(['apartment', 'house', 'room'])
/** The jobs whose employers are looked up: six times what is live today. */
const MAX_JOBS = 300

/** As the building pins: a minute old at most in the browser, two at the edge, then refreshed behind the answer. */
const CACHE = { headers: { 'Cache-Control': 'public, max-age=30, s-maxage=120, stale-while-revalidate=300' } }

export async function GET(req: NextRequest) {
  const searchParams = migrateLegacyCategoryParams(req.nextUrl.searchParams)
  try {
    const { andFilters } = await resolveFeedFilters(searchParams)
    const filters: Prisma.ListingWhereInput[] = [...andFilters]
    if (searchParams.get('towers') !== '0') filters.push({ OR: [{ buildingKey: null }, { buildingKey: { notIn: Object.keys(REVER_BUILDINGS) } }] })

    const asked = searchParams.getAll('at')
    if (asked.length) {
      const places = asked.slice(0, MAX_AT).map(parseAt).filter((p) => p !== null)
      if (!places.length) return NextResponse.json({ listings: [] }, { status: 400 })
      const or: Prisma.ListingWhereInput[] = places.filter((p) => !p.approx).map((p) => ({ lat: p.lat, lng: p.lng }))
      // Without the ward centres a ward's place finds nothing: never an answer to keep.
      let answer: typeof CACHE = CACHE
      const centres = new Set(places.filter((p) => p.approx).map((p) => pointAt(p.lat, p.lng, true)))
      if (centres.size) {
        // Which districts fall back to that centre is geo.ts's answer, so the names are read and asked back.
        const names = await db.listing.groupBy({ by: ['city', 'district', 'lat', 'lng'], where: await scopedListingWhere({ AND: [...filters, NO_POINT] }) })
        const wards = await wardsOf(names)
        if (wards?.failed) answer = { headers: { 'Cache-Control': 'no-store' } }
        for (const r of names) {
          const p = rowPlace(r, wards?.areas)
          if (p?.approx && centres.has(pointAt(p.lat, p.lng, true))) or.push({ city: r.city, district: r.district, lat: r.lat, lng: r.lng })
        }
      }
      if (!or.length) return NextResponse.json({ listings: [] }, answer)
      const rows = await db.listing.findMany({
        where: await scopedListingWhere({ AND: [...filters, { OR: or }] }), select: LISTING_CARD_SELECT, take: CARDS, orderBy: [{ rankScore: 'desc' }, { id: 'asc' }],
      })
      return NextResponse.json({ listings: await localizeListingTitles(rows.map(serializeListingCard), searchParams.get('lang') || undefined) }, answer)
    }

    // The unpriced (0: free, or no figure given) apart from the priced, or one free item hides what the others start at.
    const rows = (await Promise.all([{ price: { gt: 0 } }, { price: { lte: 0 } }].map(async (price) => db.listing.groupBy({
      by: ['lat', 'lng', 'city', 'district', 'subcategorySlug', 'listingType', 'currency', 'priceUnit'],
      where: await scopedListingWhere({ AND: [...filters, price] }), _count: { _all: true }, _min: { price: true, id: true }, _max: { price: true },
    })))).flat()
    type Agg = MapPoint & { kinds: Map<MapGlyph, number>; jobs: number; price: number; currency: string; monthly: number; priced: number; pay: [number, number] | null; pers: Set<string> }
    const points = new Map<string, Agg>()
    const wards = await wardsOf(rows)
    for (const r of rows) {
      const place = rowPlace(r, wards?.areas)
      if (!place) continue
      const at = pointAt(place.lat, place.lng, place.approx)
      const n = r._count._all
      const p: Agg = points.get(at) ?? { at, lat: place.lat, lng: place.lng, n: 0, min: null, max: null, glyph: 'other' as MapGlyph, kinds: new Map(), jobs: 0, price: 0, currency: '₫', monthly: 0, priced: 0, pay: null, pers: new Set(), ...(place.approx ? { approx: true as const } : {}) }
      p.n += n
      if (r.listingType === 'job') p.jobs += n
      if (r.listingType === 'job') {
        // Salaries stand apart: beside a sofa they are nobody's price.
        if (r.currency === '₫' && r._max.price) p.pay = [Math.min(p.pay?.[0] ?? Infinity, r._min.price || Infinity), Math.max(p.pay?.[1] ?? 0, r._max.price)]
      } else if (r.currency === '₫' && r._max.price) {
        const low = r._min.price || null
        if (low !== null) p.min = p.min === null ? low : Math.min(p.min, low)
        p.max = Math.max(p.max ?? 0, r._max.price)
        p.priced += n
        p.pers.add(`${r.listingType}/${priceUnitSuffix(r.priceUnit) ?? ''}`)
        if (low !== null && r.listingType === 'rent' && HOMES.has(mapGlyphFor(r.subcategorySlug)) && priceUnitSuffix(r.priceUnit) === 'month') { p.monthly += n; p.mo = Math.min(p.mo ?? low, low) }
      }
      const g = mapGlyphFor(r.subcategorySlug)
      p.kinds.set(g, (p.kinds.get(g) ?? 0) + n)
      p.id = r._min.id ?? undefined
      p.price = r._max.price ?? 0
      p.currency = r.currency
      points.set(at, p)
    }
    // Who is hiring, by the logos /schools already shows. Read only where there are jobs, and a failure costs the logos alone.
    const logos: Record<string, string> = {}
    if (rows.some((r) => r.listingType === 'job')) {
      const jobs = (await db.listing.findMany({
        where: await scopedListingWhere({ AND: [...filters, { listingType: 'job' }, { affiliateUrl: { not: null } }] }), select: LISTING_CARD_SELECT, take: MAX_JOBS, orderBy: [{ rankScore: 'desc' }, { id: 'asc' }],
      }).catch(() => [])).flatMap((row) => { const employer = serializeListingCard(row).jobEmployer; return employer ? [{ row, employer }] : [] })
      Object.assign(logos, await jobLogos(jobs.map((j) => ({ employer: j.employer, city: j.row.city }))))
      const seen = new Map<Agg, Map<string, number>>()
      for (const { row, employer } of jobs) {
        const place = rowPlace(row, wards?.areas), logo = logos[logoKey(employer, row.city)]
        const p = place && logo ? points.get(pointAt(place.lat, place.lng, place.approx)) : undefined
        if (!p) continue
        const of = seen.get(p) ?? new Map<string, number>()
        seen.set(p, of.set(logo, (of.get(logo) ?? 0) + 1))
      }
      // Only where most of what is here are jobs.
      for (const [p, of] of seen) if (p.jobs * 2 >= p.n) p.logos = [...of].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).slice(0, POINT_LOGOS).map(([l]) => l)
    }
    const all = [...points.values()].sort((a, b) => b.n - a.n || a.at.localeCompare(b.at)).slice(0, MAX_POINTS).map(({ kinds, jobs, id, price, currency, monthly, priced, mo, pay, pers, ...p }): MapPoint => ({
      ...p,
      // A price speaks for a place only where it is most of what is there: not one sofa among 30 jobs.
      ...(pers.size === 1 && priced * 2 >= p.n ? { per: [...pers][0] } : {}),
      ...(jobs === p.n && pay ? { min: pay[0], max: pay[1] } : {}),
      ...(mo !== undefined ? { mo, homes: monthly } : {}),
      // The commonest kind here; a tie goes to a named kind, then to the name, so two requests draw one mark.
      glyph: [...kinds.entries()].sort((a, b) => b[1] - a[1] || Number(a[0] === 'other') - Number(b[0] === 'other') || a[0].localeCompare(b[0]))[0][0],
      ...(p.n === 1 && id ? { id } : {}),
      ...(p.n === 1 && currency !== '₫' ? { cur: currency, min: price } : {}),
      ...(jobs === p.n ? { job: true as const } : {}),
    }))
    // Without the ward centres some stand on their city's: shown, never kept.
    return NextResponse.json({ points: all, ...(Object.keys(logos).length ? { logos } : {}) }, wards?.failed ? { headers: { 'Cache-Control': 'no-store' } } : CACHE)
  } catch {
    // Not a 200 with an empty list: the map then keeps the pins of the rows the list has, instead of an empty country.
    return NextResponse.json({ error: 'map_unavailable' }, { status: 503, headers: { 'Cache-Control': 'no-store' } })
  }
}
