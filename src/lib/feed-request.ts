import { applyFilterParams, type ExplorerSort } from '@/lib/explorer-url'
import { HIDDEN_SELLERS_PARAM } from '@/lib/hidden-sellers'
import { HOMES_ONLY_PARAM } from '@/lib/rental-homes'

/**
 * THE EXPLORER'S REQUEST FOR ONE SET OF FILTERS, AS ONE PURE FUNCTION (2026-12-15; moved from listings-explorer.tsx, where each
 * rule's history stays in git). The browser asks `/api/listings` with it, and a filtered link rendered on the server
 * (src/lib/browse-document.ts) reads the same question in process — so the rows in the HTML are the rows the page would have
 * fetched, and it has nothing to fetch again. ⛔ Change a parameter HERE, never in one caller.
 */
export type FeedFilters = {
  sellerId?: string
  category: string
  subcategory: string
  homesOnly: boolean
  brand: string
  line: string
  model: string
  lang: string
  district: string
  /** Names, as the feed matches them (Geo.nameEn), never codes. */
  province: string | null
  ward: string | null
  nearby: { lat: number; lng: number; radiusKm: number; wideKm?: number } | null
  condition: string
  goodPrice: boolean
  listingType: string
  query: string
  looseMatch: boolean
  sort: ExplorerSort
  verifiedOnly: boolean
  priceRange: string
  customFilters: Record<string, string>
}

export function feedFilterParams(f: FeedFilters): URLSearchParams {
  // ⛔ THE SHOP FIRST: on a storefront it is the boundary of the page, and a request without it returns the whole marketplace.
  const params = new URLSearchParams(f.sellerId ? { seller: f.sellerId } : undefined)
  // ⛔ THE SUBCATEGORY IS SENT WHATEVER ELSE IS PICKED (owner, 2026-08-25: a brand pick silently dropped it). The hierarchy is
  // category → subcategory → brand → model, and every level a person chose must AND with the rest.
  if (f.subcategory !== 'all') params.set('subcategory', f.subcategory)
  if (f.homesOnly) params.set(HOMES_ONLY_PARAM.key, HOMES_ONLY_PARAM.value)
  if (f.brand !== 'all') {
    params.set('brand', f.brand)
    if (f.line) params.set('line', f.line)
    if (f.model !== 'all') {
      params.set('model', f.model)
      if (f.category !== 'all') params.set('category', f.category)
    } else if (f.category !== 'all') {
      // A bare brand search is deliberately SOFT on category (`priorityCategory` boosts, never filters, so "Apple" does not hide Apple
      // listings elsewhere) — but a picked subcategory implies its category, which then filters hard.
      params.set(f.subcategory !== 'all' ? 'category' : 'priorityCategory', f.category)
    }
  } else if (f.category !== 'all') {
    params.set('category', f.category)
  }
  // Language in the CACHE KEY (audit P2): the body varies on it for non-en/vi viewers and the edge caches by URL; en/vi share one entry.
  if (f.lang !== 'en' && f.lang !== 'vi') params.set('lang', f.lang)
  if (!f.nearby && f.district !== 'all') params.set('district', f.district)
  if (!f.nearby && f.province) params.set('province', f.province)
  if (!f.nearby && f.ward) params.set('ward', f.ward)
  // ⛔ THE AREA IS A SERVER FILTER: filtered in the browser, an area search considered page one and nothing else.
  if (f.nearby) {
    params.set('lat', String(f.nearby.lat))
    params.set('lng', String(f.nearby.lng))
    params.set('radiusKm', String(f.nearby.radiusKm))
    // Searched from the map: what the map draws there, exact point or not (src/lib/map-area.ts MAP_AREA_PARAM).
    if (f.nearby.wideKm) params.set('mapArea', String(f.nearby.wideKm))
  }
  if (f.condition !== 'all') params.set('condition', f.condition)
  if (f.goodPrice) params.set('deal', 'good')
  if (f.listingType !== 'all') params.set('type', f.listingType)
  if (f.query.trim()) params.set('q', f.query.trim())
  if (f.looseMatch && f.query.trim()) params.set('match', 'any')
  params.set('sort', f.sort)
  params.set('verified', f.verifiedOnly ? 'true' : 'all')
  if (f.priceRange !== 'all') {
    const [mn, mx] = f.priceRange.split('-')
    if (mn) params.set('priceMin', mn)
    if (mx) params.set('priceMax', mx)
  }
  applyFilterParams(params, f.customFilters, f.category, f.subcategory)
  return params
}

/** Rows in one page of results: the request's, the server render's and the skeleton's (listings-explorer.tsx) one number. */
export const FIRST_PAGE_SIZE = 12

/**
 * One tower's units. ⚠️ An area searched on the map (`mapArea`) steps aside: the map keeps every tower's pin, so the tapped one may
 * stand outside it, and tower AND area is an empty list under a card that says 12. It returns when the tower closes.
 */
export function towerParams(params: URLSearchParams, building: string): void {
  if (params.has('mapArea')) for (const k of ['lat', 'lng', 'radiusKm', 'mapArea']) params.delete(k)
  params.set('building', building)
}

/** One page of that feed: the filters plus what only a page request carries. */
export function feedPageParams(filters: string | URLSearchParams, page: { page: number; size: number; lang: string; hiddenShops?: string; spell?: boolean; adPreview?: boolean; building?: string | null }): URLSearchParams {
  const params = new URLSearchParams(filters)
  params.set('limit', String(page.size))
  params.set('offset', String((page.page - 1) * page.size))
  // ⛔ THE VIEWER'S LANGUAGE, AND IT IS A PAYLOAD FIX, NOT A CORRECTNESS ONE: without it the feed attaches `titleI18n` for every
  // prewarmed language (21% of a measured response) to a reader who needs one.
  params.set('lang', page.lang)
  // ⛔ The shops this viewer blocked leave the feed server-side too (App Store 1.2; src/lib/hidden-sellers.ts).
  if (page.hiddenShops) params.set(HIDDEN_SELLERS_PARAM, page.hiddenShops)
  // A worded feed opts in to the zero-result spelling correction on EVERY page: page 2 of "iphnoe" is page 2 of "iphone".
  if (page.spell) params.set('spell', '1')
  // This client draws a creative ad (AdCreativeCard): the feed may pick one for page 1 (src/lib/ads/serve.ts). On every page, so every
  // page of one result set shares one shape of URL; the server reads it on page 1 only.
  params.set('adc', '1')
  // The creative ads' private test (src/lib/ads/creative-gate.ts).
  if (page.adPreview) params.set('adpreview', '1')
  // Drill-in to one BUILDING, applied by the same builder /api/listings/buildings counts with, so the pin and its list agree.
  if (page.building) towerParams(params, page.building)
  return params
}
