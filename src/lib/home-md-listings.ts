/**
 * THE MARKDOWN VIEW OF A FILTERED HOME URL — what `/?category=rentals&district=d2&subcategory=apartment-rental&attr_bedrooms=2`
 * answers an agent that asks for markdown (src/app/md/home/route.ts, reached by next.config.ts's Accept rewrite of `/`).
 *
 * Netlify AXIS, measured 2026-12-10: that URL answered the site summary (llms.txt) with no listing at all, while the
 * page a browser draws held 18. An agent that followed a filtered link the site itself publishes learned nothing.
 *
 * ⛔ THE SAME FILTERS AND THE SAME FEED AS THE GRID. The home page's grid is the explorer, which reads the URL
 * (readExplorerUrl, src/lib/explorer-url.ts) and asks /api/listings — buildFeedPayload — with the params its
 * `baseParamsString` builds (listings-explorer.tsx). `homeFeedParams` is that builder's server-side twin, axis by
 * axis, from the same reader: a facet the view does not offer is dropped (applyFilterParams), a brand without a model
 * only boosts its category, the area's codes become the names the feed filters on. The unfiltered home (isSeededFeed —
 * the explorer's own test for "the feed the server seeded") is null: it keeps today's summary.
 * ⚠️ Two deliberate differences from the grid, both the agent doors' own rules (src/app/api/mcp/search/tools.ts): no
 * paid ad slot is asked for, and a listing in an aisle this edition withholds is left out.
 *
 * Pure: the route does the rate limit, the feed call and the ward lookup.
 */
import { applyFilterParams, isSeededFeed, readExplorerUrl } from '@/lib/explorer-url'
import { HOMES_ONLY_PARAM } from '@/lib/rental-homes'
import { provinceByCode } from '@/lib/vn-areas'
import { isPostableSubcategory } from '@/lib/taxonomy'
import { redactContact } from '@/lib/vehicle-rental-listing'
import { stripMarkdown } from '@/lib/strip-md'
import { FREE_WAYS, listingPassage, type AgentListing } from '@/lib/agent-search'
import { districtAfterProvinceChange } from '@/components/marketplace/listings-explorer.constants'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'

export const HOME_MD_PAGE_SIZE = 20
/** A page past this is answered as this one: 1,000 rows is far past any real filtered view. */
export const HOME_MD_PAGE_MAX = 50

/** Params of the request that are not the view's: the rewrite's `lang` (Next appends an unused source param) and our `page`. */
const NOT_THE_VIEW = ['lang', 'page']

/** The 1-based page asked for, within 1..HOME_MD_PAGE_MAX. */
export function homeMdPage(search: URLSearchParams): number {
  const n = Math.trunc(Number(search.get('page') ?? 1))
  return Number.isFinite(n) ? Math.min(Math.max(n, 1), HOME_MD_PAGE_MAX) : 1
}

/**
 * The /api/listings params the explorer sends for this home URL (listings-explorer.tsx `baseParamsString`), without
 * paging — or null for the unfiltered home. `wardName` turns a ward code into the name the feed filters on (the explorer
 * asks /api/geo; the route reads the same data); a ward it cannot name is left out, as the explorer leaves it pending.
 */
export function homeFeedParams(search: URLSearchParams, wardName: (province: string, ward: string) => string | null = () => null): URLSearchParams | null {
  const s = readExplorerUrl(search)
  if (isSeededFeed(s)) return null
  const p = new URLSearchParams()
  if (s.subcategory !== 'all') p.set('subcategory', s.subcategory)
  if (s.brand !== 'all') {
    p.set('brand', s.brand)
    if (s.line) p.set('line', s.line)
    if (s.model !== 'all') {
      p.set('model', s.model)
      if (s.category !== 'all') p.set('category', s.category)
    } else if (s.category !== 'all') {
      // A bare brand is soft on its category (`priorityCategory`), unless a subcategory makes the category a filter.
      p.set(s.subcategory !== 'all' ? 'category' : 'priorityCategory', s.category)
    }
  } else if (s.category !== 'all') {
    p.set('category', s.category)
  }
  const province = provinceByCode(s.province)
  // An HCMC district does not survive another province (the explorer's useDropStaleDistrict; opus review 2026-12-10).
  const district = districtAfterProvinceChange(province?.code ?? null, s.district)
  if (district !== 'all') p.set('district', district)
  if (province) {
    p.set('province', province.nameEn)
    const ward = s.ward ? wardName(province.code, s.ward) : null
    if (ward) p.set('ward', ward)
  }
  if (s.condition !== 'all') p.set('condition', s.condition)
  if (s.goodPrice) p.set('deal', 'good')
  if (s.homesOnly) p.set(HOMES_ONLY_PARAM.key, HOMES_ONLY_PARAM.value)
  if (s.listingType !== 'all') p.set('type', s.listingType)
  if (s.query.trim()) p.set('q', s.query.trim())
  if (s.looseMatch && s.query.trim()) p.set('match', 'any')
  p.set('sort', s.sort)
  if (s.priceRange !== 'all') {
    const [mn, mx] = s.priceRange.split('-')
    if (mn) p.set('priceMin', mn)
    if (mx) p.set('priceMax', mx)
  }
  applyFilterParams(p, s.customFilters, s.category, s.subcategory)
  return p
}

/**
 * ⛔ TEACHER PROFILES ARE NOT LISTED TO AGENTS (the MCP search's rule, tools.ts: they are people, not items, and their
 * cards carry a name). A view of the teachers category answers this pointer instead of its rows (opus review, 2026-12-10).
 */
export const isTeachersView = (params: URLSearchParams) =>
  [params.get('category'), params.get('priorityCategory')].some((c) => c?.trim().toLowerCase() === TEACHERS_CATEGORY_SLUG)

export function renderTeachersPointer(origin: string, search: URLSearchParams): string {
  return [
    '# eno.vn teacher profiles',
    '',
    `> Teacher profiles are people, not listings, so they are not listed here. See them in a browser: ${homeViewUrl(origin, search)}`,
    '',
    '---',
    FREE_WAYS,
    '',
  ].join('\n')
}

/** A feed card (serializeListingCard), as much of it as this view reads. */
export type HomeCard = {
  id?: unknown; title?: unknown; titleVi?: unknown; price?: unknown; priceUnit?: unknown; location?: unknown; district?: unknown; city?: unknown
  listingType?: unknown; subcategorySlug?: unknown; isSponsored?: unknown; postedAt?: unknown; category?: { slug?: unknown } | null
}

const text = (v: unknown) => (typeof v === 'string' ? v : '')
/** Seller text as the agent doors send it: no markdown, no contact details (tools.ts `offSite`). */
const offSite = (v: unknown) => redactContact(stripMarkdown(text(v))).replace(/[ \t]+/g, ' ').trim()

/** A withheld aisle's row (taxonomy.ts POST_HIDDEN_ON_MARKETPLACE) is not served to agents, as the MCP search leaves it out. */
export const withheldCard = (c: HomeCard) => {
  const cat = text(c.category?.slug), sub = text(c.subcategorySlug)
  return !!(cat && sub && !isPostableSubcategory(cat, sub))
}

/** One card as the agent search's passage (title, price, where, kind, its eno.vn page). */
export function cardListing(c: HomeCard, origin: string, lang: 'en' | 'vi'): AgentListing {
  const title = lang === 'vi' ? text(c.titleVi) || text(c.title) : text(c.title)
  return {
    title: offSite(title),
    url: `${origin}/listings/${encodeURIComponent(text(c.id))}`,
    price: c.price,
    price_unit: text(c.priceUnit) || 'VND',
    location: offSite(c.location) || offSite(c.district),
    city: offSite(c.city),
    category: text(c.category?.slug),
    subcategory: text(c.subcategorySlug),
    listing_type: text(c.listingType),
    sponsored: c.isSponsored === true,
    posted_at: c.postedAt instanceof Date ? c.postedAt.toISOString() : text(c.postedAt),
  }
}

/** The view's own address: the request's params without `lang` and `page`, then `page` when it is not the first. */
export function homeViewUrl(origin: string, search: URLSearchParams, page = 1): string {
  const p = new URLSearchParams(search)
  for (const k of NOT_THE_VIEW) p.delete(k)
  if (page > 1) p.set('page', String(page))
  const qs = p.toString().replace(/\+/g, '%20')
  return `${origin}/${qs ? `?${qs}` : ''}`
}

/** The whole markdown answer for one page of a filtered home view. */
export function renderHomeListings(args: {
  origin: string
  search: URLSearchParams
  page: number
  total: number
  listings: AgentListing[]
  /** Whether the feed has rows past this page. */
  more: boolean
}): string {
  const { origin, search, page, total, listings, more } = args
  const view = new URLSearchParams(search)
  for (const k of NOT_THE_VIEW) view.delete(k)
  const filters = [...view.entries()].map(([k, v]) => `${k}=${v}`).join(', ')
  const from = (page - 1) * HOME_MD_PAGE_SIZE + 1
  const out = [
    '# eno.vn listings for this view',
    '',
    `> The live listings on eno.vn that match these filters, as the page shows them in a browser: ${filters.replace(/[\r\n]+/g, ' ')}.`,
    '',
  ]
  if (listings.length) {
    out.push(`${total} live listing${total === 1 ? '' : 's'} match; ${from === 1 ? `the first ${listings.length}` : `${from}–${from + listings.length - 1}`}:`, '', ...listings.map((l) => listingPassage(l) + '\n'))
  } else if (page > 1 && total > 0) {
    out.push(`No more listings: all ${total} matching listings are on the earlier pages.`, '')
  } else {
    out.push('No live listings on eno.vn match these filters right now.', '')
  }
  if (more && page < HOME_MD_PAGE_MAX) out.push(`Next page: ${homeViewUrl(origin, search, page + 1)}`, '')
  out.push(`The same view in a browser: ${homeViewUrl(origin, search)}`, '', '---', FREE_WAYS, '')
  return out.join('\n')
}
