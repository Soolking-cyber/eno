import { DISPLAY_STEP_VND, MAX_MONTHLY_VND, MIN_MONTHLY_VND, MIN_CELL_N, type ApartmentBand } from '@/lib/rent-index'
import { RENT_CHECK_KINDS, rentPosition, type RentCheckData, type RentCheckKind, type RentPosition } from '@/lib/rent-check'
import { rentToolPath } from '@/lib/rent-tools/registry'
import { localizedHref } from '@/lib/lang-pinned'
import { toUrlParams, type SavedSearchParams } from '@/lib/saved-search'
import { canonicalDistrictSlug } from '@/lib/district-canonical'
import { FRESH_DAYS, WINDOW_DAYS_BY_SELLER } from '@/lib/apartment-freshness'

/**
 * THE RENTAL JOURNEY (task 18): guide -> HCMC rent index -> rent check -> filtered active homes, carrying three things and nothing else:
 * a district, a kind of home (the index's bedroom class) and a CONFIRMED monthly budget in whole đồng.
 *
 * ⛔ NO NEW PARAMETERS. The state travels in the explorer's own, already validated filter names (src/lib/explorer-url.ts): `district`,
 * `subcategory`, `attr_bedrooms` / `attr_aptType`, `priceMax`. A value the explorer would not accept is dropped here too; nothing
 * free-form (no text, no id, no rent the reader was asked) is ever read from or written to a URL.
 * ⛔ A CALCULATOR STATE IS NEVER A PAGE: a rent-check URL that carries any of these keys is `noindex, follow` with the canonical on the
 * bare tool (rentCheckRobots), and every link to one is rel="nofollow". The bare URL stays the only indexable one, so the states
 * cannot grow an unbounded indexable set; the sitemap lists only the bare tool.
 * ⛔ CONFIRMED MEANS READ AND LEFT: a budget enters the URL, the saved state and the filtered link only after the field has been left
 * with a value that reads (the rent tools' own `readMoney`), never while it is being typed and never when it is out of range.
 */

export type JourneyState = { district: string | null; kind: RentCheckKind | null; budget: number | null }
export const EMPTY_JOURNEY: JourneyState = { district: null, kind: null, budget: null }

/** The URL keys a journey state uses (and the only ones read): the explorer's own. */
export const JOURNEY_KEYS = ['district', 'subcategory', 'attr_bedrooms', 'attr_aptType', 'priceMax'] as const

/**
 * A confirmed budget: a whole, in-range monthly amount (the index's own bounds: below 1 million or above 500 million is a typo or a commercial
 * lease), SNAPPED to the index's 100,000 ₫ step (the step every printed figure uses). ⛔ The snap is what bounds the work: the stock probe runs
 * ~10 COUNTs per distinct budget and is cached per budget, so free-form amounts in the URL would each be a cache miss; with the snap there are
 * at most 4,991 distinct budgets, and every surface (URL, stock count, explorer link, saved alert) reads the same snapped figure.
 */
export function confirmedBudget(v: unknown): number | null {
  const n = typeof v === 'number' ? v : typeof v === 'string' && /^\d{1,11}$/.test(v.trim()) ? Number(v.trim()) : NaN
  if (!Number.isInteger(n) || n < MIN_MONTHLY_VND || n > MAX_MONTHLY_VND) return null
  return Math.round(n / DISPLAY_STEP_VND) * DISPLAY_STEP_VND
}

type Filters = { subcategory: string; bedrooms?: string; aptType?: string }
/** A kind of home as the explorer's filters say it (the facet values of src/lib/taxonomy.ts apartment-rental / house-rental / room-rental). */
export function kindFilters(kind: RentCheckKind): Filters {
  switch (kind) {
    case 'studio': return { subcategory: 'apartment-rental', aptType: 'studio' }
    case 'br1': return { subcategory: 'apartment-rental', bedrooms: '1' }
    case 'br2': return { subcategory: 'apartment-rental', bedrooms: '2' }
    case 'br3plus': return { subcategory: 'apartment-rental', bedrooms: '3+' }
    case 'apartment': return { subcategory: 'apartment-rental' }
    case 'house': return { subcategory: 'house-rental' }
    default: return { subcategory: 'room-rental' }
  }
}

/** The kind the explorer's filters name, or null when they name none of the rent check's kinds (an unknown bedroom count is never guessed). */
export function filtersKind(f: { subcategory?: string | null; bedrooms?: string | null; aptType?: string | null }): RentCheckKind | null {
  if (f.subcategory === 'house-rental') return 'house'
  if (f.subcategory === 'room-rental') return 'room'
  if (f.subcategory !== 'apartment-rental') return null
  if (f.aptType === 'studio') return 'studio'
  // A literal `+` in a query string decodes to a space ("3+" arrives as "3 ").
  const b = (f.bedrooms ?? '').trim()
  const raw = f.bedrooms ?? ''
  if (b === '1' && raw === '1') return 'br1'
  if (b === '2' && raw === '2') return 'br2'
  if (/^3(\+|plus)?$/i.test(raw) && raw !== '3') return 'br3plus'
  if (raw === '3 ') return 'br3plus'
  return b ? null : 'apartment'
}

const slugOk = (s: string | null | undefined, known: readonly string[]): string | null => (s && known.includes(s) ? s : null)

/** Read a journey state from a URL's query. A district the rent check does not print, or any invalid value, reads as unset. */
export function parseJourney(sp: URLSearchParams | Record<string, string | string[] | undefined>, districts: readonly string[]): JourneyState {
  const get = (k: string): string | null => {
    if (sp instanceof URLSearchParams) return sp.get(k)
    const v = sp[k]
    return typeof v === 'string' ? v : Array.isArray(v) ? v[0] ?? null : null
  }
  const kind = filtersKind({ subcategory: get('subcategory'), bedrooms: get('attr_bedrooms'), aptType: get('attr_aptType') })
  return { district: slugOk(get('district'), districts), kind, budget: confirmedBudget(get('priceMax')) }
}

/** Does this query carry any journey key? (A state is not a page: see the header.) */
export function hasJourneyKeys(sp: URLSearchParams | Record<string, string | string[] | undefined>): boolean {
  return JOURNEY_KEYS.some((k) => {
    if (sp instanceof URLSearchParams) return sp.has(k)
    const v = sp[k]
    return v !== undefined && v !== ''
  })
}

/** The robots rule of a rent-check URL: a state is noindex, follow (canonical stays on the bare tool); the bare tool takes the page default. */
export function rentCheckRobots(sp: URLSearchParams | Record<string, string | string[] | undefined>): { index: false; follow: true } | undefined {
  return hasJourneyKeys(sp) ? { index: false, follow: true } : undefined
}

/** The query string of a state, in the explorer's names. Unset parts are left out. */
export function journeyQuery(s: JourneyState): URLSearchParams {
  const q = new URLSearchParams()
  if (s.district) q.set('district', s.district)
  if (s.kind) {
    const f = kindFilters(s.kind)
    q.set('subcategory', f.subcategory)
    if (f.bedrooms) q.set('attr_bedrooms', f.bedrooms)
    if (f.aptType) q.set('attr_aptType', f.aptType)
  }
  const b = confirmedBudget(s.budget)
  if (b !== null) q.set('priceMax', String(b))
  return q
}

/** The rent check at a state (the Vietnamese twin for `vi`). Callers add rel="nofollow": it is a calculator state, not a page. */
export function rentCheckHref(s: JourneyState, lang: string): string {
  const qs = journeyQuery(s).toString()
  return rentToolPath('hcmc-rent-check', lang) + (qs ? `?${qs}` : '')
}

/**
 * ⛔ Release control NEXT_PUBLIC_RENT_CHECK_JOURNEY (default OFF, build-time). Off: the rent check is the bare tool and reads no state from
 * its URL, so NO PAGE LINKS TO A RENT-CHECK STATE: a district row's "Check a rent" would open the tool on its own example, not that
 * district. Every caller of `rentCheckHref` outside the rent check itself asks this first (the filtered-homes links do not depend on it).
 */
export const rentCheckJourneyOn = (): boolean => process.env.NEXT_PUBLIC_RENT_CHECK_JOURNEY === '1'

/** The saved-search shape of a state: what the explorer link, the alert and the stock count all read, so they cannot disagree. */
export function journeySearch(s: JourneyState): SavedSearchParams {
  const f = kindFilters(s.kind ?? 'apartment')
  const attrs: Record<string, string> = {}
  if (f.bedrooms) attrs.bedrooms = f.bedrooms
  if (f.aptType) attrs.aptType = f.aptType
  const budget = confirmedBudget(s.budget)
  return {
    category: 'rentals',
    subcategory: f.subcategory,
    ...(s.district ? { district: s.district } : {}),
    ...(budget !== null ? { priceMax: budget } : {}),
    ...(Object.keys(attrs).length ? { attrs } : {}),
  }
}

/** The explorer showing the active homes for a state (it canonicalises to `/`, so it is never an indexable page of its own). */
export function homesHref(s: JourneyState, lang: string): string {
  return localizedHref(`/?${toUrlParams(journeySearch(s))}`, lang)
}

/**
 * "Homes in district X" as the followed link it is: the district's own indexable page (`/c/rentals/<canonical slug>`, which ignores filters and
 * canonicalises to itself). ⛔ ONLY FOR A DISTRICT AT THE INDEXING FLOOR — the rule the district chips use (index-floor.ts): below 10 listings that
 * page is `noindex, follow`, so callers pass only districts the rent check prints (a printed cell needs >= 10 listings, a subset of that page's
 * scope). The filtered explorer link (homesHref) stays the nofollow "with your filters" link.
 */
export function districtPageHref(slug: string, lang: string): string {
  return localizedHref(`/c/rentals/${canonicalDistrictSlug(slug)}`, lang)
}

// ─────────────────────── what is live ───────────────────────

/**
 * ⛔ A HOME IS "ACTIVE" ONLY IF IT IS ACTIVE AND STILL FRESH. The status alone is not enough: an imported rental stays `active` until the
 * daily sweep (src/lib/rental-sweep.ts) takes it down, so for up to a day a row can be active with a source date past its window. It is
 * not counted as a match (availability unknown), and the page says stock is checked at the time it loads.
 */
export function freshCutoffs(now: number): { defaultCutoff: Date; longWindow: { sellers: string[]; cutoff: Date }[] } {
  const day = 86_400_000
  const byDays = new Map<number, string[]>()
  for (const [seller, days] of Object.entries(WINDOW_DAYS_BY_SELLER as Readonly<Record<string, number>>)) {
    const list = byDays.get(days) ?? []
    list.push(seller)
    byDays.set(days, list)
  }
  return {
    defaultCutoff: new Date(now - FRESH_DAYS * day),
    longWindow: [...byDays.entries()].map(([days, sellers]) => ({ sellers, cutoff: new Date(now - days * day) })),
  }
}

/** The same rule over one row, for tests and for rows already read: not imported (no affiliateUrl), or posted inside its source's window. */
export function isFreshStock(row: { status: string; verified: boolean; affiliateUrl: string | null; sellerId: string; postedAt: Date | null }, now: number): boolean {
  if (row.status !== 'active' || !row.verified) return false
  if (!row.affiliateUrl) return true
  if (!row.postedAt) return false
  const days = (WINDOW_DAYS_BY_SELLER as Readonly<Record<string, number | undefined>>)[row.sellerId] ?? FRESH_DAYS
  return row.postedAt.getTime() >= now - days * 86_400_000
}

// ─────────────────────── neighbours and adjacent sizes ───────────────────────

/**
 * Districts that share a border or a short ride, the way a renter reads "near": curated by hand from the city map,
 * names only (no distance is claimed). ⚠️ Not every pair is listed both ways: a district names its closest choices first. Offered as ALTERNATIVES, never silently merged into a result. Thủ Đức stands for the three
 * old districts' area.
 */
export const NEARBY_DISTRICTS: Readonly<Record<string, readonly string[]>> = {
  d1: ['d3', 'd4', 'phu-nhuan', 'binh-thanh'],
  d3: ['d1', 'phu-nhuan', 'd10', 'tan-binh'],
  d4: ['d1', 'd7', 'd8'],
  d5: ['d6', 'd10', 'd11', 'd8'],
  d6: ['d5', 'd8', 'binh-tan', 'd11'],
  d7: ['d4', 'nha-be', 'd8', 'binh-chanh'],
  d8: ['d4', 'd5', 'd6', 'd7'],
  d10: ['d3', 'd5', 'd11', 'tan-binh'],
  d11: ['d5', 'd6', 'd10', 'tan-phu'],
  d12: ['go-vap', 'hoc-mon', 'tan-binh', 'thu-duc'],
  'binh-thanh': ['d1', 'phu-nhuan', 'go-vap', 'thu-duc'],
  'binh-tan': ['d6', 'tan-phu', 'binh-chanh'],
  'go-vap': ['binh-thanh', 'phu-nhuan', 'tan-binh', 'd12'],
  'phu-nhuan': ['d1', 'd3', 'binh-thanh', 'tan-binh', 'go-vap'],
  'tan-binh': ['phu-nhuan', 'd3', 'd10', 'tan-phu', 'go-vap'],
  'tan-phu': ['tan-binh', 'd11', 'binh-tan'],
  'thu-duc': ['binh-thanh', 'd12'],
  d2: ['binh-thanh', 'd1', 'd4'],
  d9: ['thu-duc', 'd2'],
  'binh-chanh': ['binh-tan', 'd7', 'nha-be'],
  'nha-be': ['d7', 'binh-chanh'],
  'hoc-mon': ['d12', 'cu-chi'],
  'cu-chi': ['hoc-mon'],
  'can-gio': ['nha-be'],
}

/** The size next to a size: one step each way. A studio and a 1-bedroom are neighbours; "any size", houses and rooms have none. */
export function adjacentKinds(kind: RentCheckKind): RentCheckKind[] {
  const ladder: ApartmentBand[] = ['studio', 'br1', 'br2', 'br3plus']
  const i = ladder.indexOf(kind as ApartmentBand)
  if (i < 0) return []
  return [ladder[i - 1], ladder[i + 1]].filter((k): k is ApartmentBand => !!k)
}

// ─────────────────────── the verdict ───────────────────────

/** What the database says about a state right now (src/lib/rental-journey-stock.ts). `null` counts mean the read failed. */
export type StockProbe = {
  /** Fresh active homes matching every filter of the state, budget included. */
  exact: number | null
  /** Cheapest rent among those matching the state WITHOUT the budget, for a budget hint. Null when there is none. */
  cheapest: number | null
  /** Apartments in the district within budget that do not state a bedroom count (counted by nothing above, shown as a note). */
  unknownBedrooms: number
  /** Fresh active homes within budget per nearby district / adjacent kind: only those with at least one are listed. */
  nearby: { slug: string; n: number }[]
  adjacent: { kind: RentCheckKind; n: number }[]
}

export type JourneyVerdict = {
  /** The index cell for the pick: absent when the district or kind has fewer than MIN_CELL_N listings (or no pick). */
  cell: RentCheckData['districts'][number]['cells'][RentCheckKind] | null
  /** True when the pick is complete but no figure is printed for it: say "too few listings", never a number. */
  thin: boolean
  position: RentPosition | null
  stock: 'match' | 'none' | 'unknown'
  alternatives: {
    nearby: { slug: string; n: number }[]
    adjacent: { kind: RentCheckKind; n: number }[]
    /** A budget that would find homes: the cheapest one now, or the middle half's low end; null if neither is known. */
    budgetHint: { cheapestNow: number | null; middleHalfLow: number | null } | null
    unknownBedrooms: number
  }
}

export function decideJourney(data: RentCheckData, s: JourneyState, probe: StockProbe | null): JourneyVerdict {
  const district = s.district ? data.districts.find((d) => d.slug === s.district) ?? null : null
  const kind = s.kind ?? 'apartment'
  const cell = district?.cells[kind] ?? null
  const thin = !!s.district && !cell
  const position = cell && s.budget ? rentPosition(cell, s.budget) : null
  const stock: JourneyVerdict['stock'] = !probe || probe.exact === null ? 'unknown' : probe.exact > 0 ? 'match' : 'none'
  const none = stock === 'none' && probe
  return {
    cell, thin, position, stock,
    alternatives: none
      ? {
          nearby: probe.nearby, adjacent: probe.adjacent,
          budgetHint: s.budget ? { cheapestNow: probe.cheapest, middleHalfLow: cell?.low ?? null } : null,
          unknownBedrooms: probe.unknownBedrooms,
        }
      : { nearby: [], adjacent: [], budgetHint: null, unknownBedrooms: 0 },
  }
}

export { MIN_CELL_N, RENT_CHECK_KINDS }
