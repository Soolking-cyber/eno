import { migrateLegacyCategoryParams, rangeFacetsFor, facetsFor, facetParamName } from '@/lib/taxonomy'
import { canonicalFacetValue } from '@/lib/multi-facet'
import { queryForExplicitDistrict } from '@/components/marketplace/explorer-place'
import { RECENT_SEARCHES_KEY } from '@/lib/reco-signals'
import { HOMES_ONLY_PARAM, homesOnlyView } from '@/lib/rental-homes'
import { MASK_KEYS } from '@/lib/explorer-url-keys'

/**
 * WHAT THE EXPLORER'S URL SAYS, READ IN ONE PURE PASS — the single reader behind both of the
 * explorer's ways of taking state from a URL:
 *   · `applyParams` (listings-explorer.tsx) — the mount / popstate / `eno:apply-url` path, which
 *     sets each axis through its setter; and
 *   · the explorer's `useState` initialisers on a CLIENT-SIDE mount (Back from a listing, an in-app
 *     link), where there is no server HTML to agree with, so the state can START as the URL says.
 *
 * ⛔ WHY THE SECOND PATH EXISTS (E-BACK, 2026-09-29). Back to the explorer used to paint the TOP of
 * the unfiltered feed for 500–750ms before the snapshot restore put the reader back: the URL was
 * applied in a passive effect (after paint), and the restore waits for the feed's signature to
 * match the snapshot's — which, for a search, also waited out the 150ms debounce. Seeding every
 * axis from here makes the signature match in the FIRST render, so the restore runs in the first
 * layout effect, before anything paints.
 * ⚠️ EVERY AXIS `applyParams` SETS MUST BE HERE, or the seeded signature differs from the snapshot's
 * and the restore silently falls back to the top (today's behaviour — so a miss is a lost restore,
 * not a wrong one). Add an axis to the explorer's URL reader and it goes here, once.
 *
 * ⚠️ PURE AND SERVER-SAFE: no `window`, no React. The caller passes `location.search`. Cold loads
 * (hydration) never read it here — the server rendered the unfiltered home, and seeding from the URL
 * there would be a hydration mismatch — so they keep the effect path.
 */

/** 'newest' is the legacy param name for the DEFAULT relevance blend; true recency is 'recent'. */
export type ExplorerSort = 'newest' | 'recent' | 'price-low' | 'price-high' | 'popular'
export type ExplorerView = 'compact' | 'grid' | 'map' | 'video'

export type ExplorerUrlState = {
  query: string
  looseMatch: boolean
  category: string
  district: string
  subcategory: string
  brand: string
  model: string
  line: string
  listingType: string
  condition: string
  goodPrice: boolean
  /** `?homes=1` on rentals with no kind picked: apartments, houses and rooms only (src/lib/rental-homes.ts). */
  homesOnly: boolean
  sort: ExplorerSort
  priceRange: string
  customFilters: Record<string, string>
  /** `?view=` when it names a view, else null (the explorer keeps its default). */
  view: ExplorerView | null
  /**
   * `?province=` / `?ward=` — the Area panel's place as unit CODES ('' = none), UX3 NAV-2. The explorer turns
   * them back into areas through src/lib/vn-areas.ts. A ward without a province is not a place (wards are
   * looked up inside their province), so it reads as no ward. ⛔ The "near you" circle is never in the URL.
   */
  province: string
  ward: string
  /**
   * The URL directs the feed: any axis the explorer's `showExplorer` latch reads, or a view. The
   * same answer the latch and the `?view=` reader reach after mount — computed here so a client
   * mount does not paint one frame of the undirected home chrome first.
   */
  directed: boolean
}

/**
 * The custom filters INTO a request / URL — `parseFilterParams`'s other half. Custom filters are keyed by facet KEY in
 * state, but range facets (year/mileage/engine/size/salary) travel in the URL + API keyed by their numeric COLUMN as
 * `range_<col>` (so the API can do a numeric range query); everything else is `attr_<key>` — taxonomy.ts facetParamName,
 * the one mapping, which a saved search's link writes through too (saved-search.ts toUrlParams).
 * ⚠️ A facet this view does not offer is DROPPED (a stale value never reaches the feed) — the explorer's own rule; a
 * saved search keeps such a stored key as `attr_<key>`, exactly as it always applied it.
 * (Moved here from listings-explorer.tsx, 2026-10-09, so the saved-search tests can build the explorer's own request.)
 */
/**
 * One step of the browse ladder a tile or chip links to (the explorer's `tileHref` builds the URL): a category, a
 * subcategory in it, a brand, a model or product line of that brand, an intent. Only the steps given are set, so a link to a filtered
 * view carries that path and nothing else the reader had applied.
 */
export type FilterHrefParam = { category?: string; subcategory?: string; brand?: string; model?: string; line?: string; type?: string }

export function applyFilterParams(p: URLSearchParams, customFilters: Record<string, string>, categorySlug: string, subcategorySlug: string) {
  const sub = subcategorySlug === 'all' ? null : subcategorySlug
  const facets = facetsFor(categorySlug, sub)
  Object.entries(customFilters).forEach(([key, val]) => {
    if (!val || val === 'all') return
    if (!facets.some((x) => x.key === key)) return // facet not valid for this (category, subcategory) — drop stale value
    // A multi facet's list goes out canonical (taxonomy order, unknown parts dropped — src/lib/multi-facet.ts), so one
    // search is one URL and one cache key; a list with nothing valid left is no filter.
    const out = canonicalFacetValue(key, val)
    if (out) p.set(facetParamName(key, categorySlug, sub), out)
  })
}

/**
 * Custom filters (`attr_*` + `range_*`) keyed back by FACET key.
 * ⛔ ONLY A FACET THIS VIEW OFFERS. `?category=rentals&attr_bedrooms=2` (no subcategory — bedrooms
 * is an apartment/house/room facet) used to land in state, draw a "bedrooms: 2" chip, and then be
 * dropped from the request by applyFilterParams: a chip that filtered nothing (audit 2026-09-25).
 * (Moved here verbatim from listings-explorer.tsx so the URL reader is one pure function.)
 */
export function parseFilterParams(p: URLSearchParams, categorySlug: string, subcategorySlug: string): Record<string, string> {
  const sub = subcategorySlug === 'all' ? null : subcategorySlug
  const rf = rangeFacetsFor(categorySlug, sub)
  const chipKeys = new Set(facetsFor(categorySlug, sub).filter((f) => f.kind !== 'range').map((f) => f.key))
  const out: Record<string, string> = {}
  p.forEach((value, key) => {
    if (key.startsWith('attr_')) {
      const k = key.replace('attr_', '')
      // ⚠️ A multi facet's list is read canonical too: a stale part would otherwise sit in state as a chip that filters
      // nothing — the exact thing this function's offered-only rule exists to prevent.
      const v = chipKeys.has(k) ? canonicalFacetValue(k, value) : null
      if (v) out[k] = v
    }
    else if (key.startsWith('range_')) {
      const col = key.replace('range_', '')
      const f = rf.find((x) => x.range.column === col)
      if (f) out[f.key] = value
    }
  })
  return out
}

const SORTS: readonly ExplorerSort[] = ['recent', 'price-low', 'price-high', 'popular']
const VIEWS: readonly ExplorerView[] = ['compact', 'grid', 'map', 'video']
/** An administrative unit code from the URL — digits only (vn-units codes), else '' (junk is no place). */
const unitCode = (v: string | null): string => (v && /^\d{1,6}$/.test(v) ? v : '')

/** Every axis `applyParams` sets, from one query string (with or without the leading `?`). */
export function readExplorerUrl(search: string | URLSearchParams): ExplorerUrlState {
  const params = migrateLegacyCategoryParams(new URLSearchParams(search))
  const category = params.get('category') || 'all'
  const subcategory = params.get('subcategory') || 'all'
  const district = params.get('district') || 'all'
  // ⚠️ With an explicit `?district=` the server strips a district phrase from `q`, so the box shows
  // the words it actually searches (explorer-place.ts) rather than a phrase it ignores.
  const query = queryForExplicitDistrict(params.get('q') || '', params.get('district'))
  const pmin = params.get('priceMin'), pmax = params.get('priceMax')
  const sortParam = params.get('sort')
  const viewParam = params.get('view')
  const state: Omit<ExplorerUrlState, 'directed'> = {
    query,
    looseMatch: params.get('match') === 'any', // visual search lands with ?match=any
    category,
    district,
    subcategory,
    brand: params.get('brand') || 'all',
    model: params.get('model') || 'all',
    line: params.get('line') || '',
    listingType: params.get('type') || 'all',
    condition: params.get('condition') || 'all',
    // Only the literal 'good' — the same allowlist the server applies.
    goodPrice: params.get('deal') === 'good',
    homesOnly: homesOnlyView(category, subcategory, params.get(HOMES_ONLY_PARAM.key)),
    // Unknown/absent → the default relevance blend ('newest' — legacy param name).
    sort: SORTS.includes(sortParam as ExplorerSort) ? (sortParam as ExplorerSort) : 'newest',
    priceRange: pmin || pmax ? `${pmin || ''}-${pmax || ''}` : 'all',
    customFilters: parseFilterParams(params, category, subcategory),
    view: VIEWS.includes(viewParam as ExplorerView) ? (viewParam as ExplorerView) : null,
    province: unitCode(params.get('province')),
    ward: unitCode(params.get('province')) ? unitCode(params.get('ward')) : '',
  }
  return { ...state, directed: isDirected(state) }
}

/**
 * ⚠️ THE SAME AXIS LIST AS THE EXPLORER'S `showExplorer` LATCH (its useLayoutEffect), plus a view —
 * the explorer's `?view=` reader opens the results view for any recognised view. `sort` and
 * `match` are deliberately absent: they reorder or loosen the same set, they do not direct it.
 * The area (province / ward, NAV-2) directs it too: the explorer's `isLandingMode` already leaves
 * undirected browse on an applied province or ward.
 */
function isDirected(s: Omit<ExplorerUrlState, 'directed'>): boolean {
  return (
    s.category !== 'all' || s.query.trim() !== '' || s.district !== 'all' || s.subcategory !== 'all' ||
    s.brand !== 'all' || s.model !== 'all' || s.line !== '' || s.listingType !== 'all' ||
    s.condition !== 'all' || s.goodPrice || s.priceRange !== 'all' || Object.keys(s.customFilters).length > 0 ||
    s.view !== null || s.province !== '' || s.ward !== ''
  )
}

/**
 * Is this the feed the server seeded — page one of the unfiltered, default-order home? The same gate
 * as the explorer's react-query `initialData` (every filter at its default, sort 'newest', no words;
 * `line` is absent there too — it is only ever sent under a brand, and the brand is in the gate).
 * A URL that is anything else starts a client mount with NO rows rather than the ISR seed, which
 * answers a different question (E-BACK).
 */
export function isSeededFeed(s: ExplorerUrlState): boolean {
  return (
    s.category === 'all' && s.subcategory === 'all' && s.brand === 'all' && s.model === 'all' &&
    s.district === 'all' && s.condition === 'all' && !s.goodPrice && s.priceRange === 'all' &&
    s.listingType === 'all' && s.sort === 'newest' && !s.query.trim() && Object.keys(s.customFilters).length === 0 &&
    !s.province && !s.ward
  )
}

/**
 * ⛔ THE QUERY KEYS THAT DIRECT THE FEED AWAY FROM THE ISR SEED — the pre-paint mask's list (E-SSR
 * phase 1, 2026-09-29). The home route serves ONE 6h-ISR document for every query string, so a cold
 * /?q=honda paints the unfiltered seed (twelve unrelated cards, the whole catalogue's count, a
 * "Recommended" heading) until hydration, the request and the answer — ≈4s on a phone. A URL naming any
 * of these keys (with a value) is answered by something else, so its seed is masked from the first paint.
 * ⚠️ `sort` IS HERE AND NOT IN `isDirected`: a reordered feed is the same set, but the seed is in the
 * default order, so its cards would still sit in the wrong places. `view` counts unless it is the
 * default grid; every `attr_*` / `range_*` counts. Over-inclusion is cheap — a key the reader ignores
 * (`deal=junk`) is answered by the seed itself and unmasks on the first effect.
 * ⚠️ ONE LIST FOR THE SCRIPT AND THE TESTS: `PREPAINT_SCRIPT` is built from it by JSON.stringify, so the
 * browser's copy cannot drift from `explorerUrlMasks`.
 */
// (In its own file so the proxy can read the list without this module's taxonomy.)
export { MASK_KEYS }

/** Does this query string direct the feed away from the ISR seed? The rule `PREPAINT_SCRIPT` applies. */
export function explorerUrlMasks(search: string | URLSearchParams): boolean {
  const p = new URLSearchParams(search)
  let mask = false
  p.forEach((v, k) => {
    if (mask || !v) return
    if (k === 'view') { if (v !== 'grid') mask = true; return }
    if ((MASK_KEYS as readonly string[]).includes(k) || k.startsWith('attr_') || k.startsWith('range_')) mask = true
  })
  return mask
}

/**
 * The home layout's pre-paint script (E-SSR). It runs in the FIRST chunk — (home)/layout.tsx is above
 * the route's loading boundary — so `html[data-explorer-directed]` is set before the seed can paint,
 * and globals.css masks the seed while it is. The explorer lifts it once the grid draws the URL's own
 * answer (listings-explorer.tsx, `awaitingUrlAnswer`).
 * ⚠️ ES5 SYNTAX, WRAPPED IN try: it is inline, un-transpiled, and runs before anything else can report
 * an error — a throw here must cost nothing but the mask.
 * ⚠️ 15s SAFETY NET: if the explorer never hydrates (a failed chunk), the mark becomes `late` and the
 * masked grid gives way to the server's own "Try again" and "All listings" links — never a page of grey
 * boxes, and never the seed, whose twelve unrelated listings it used to unmask (A02, 2026-12-15). An
 * explorer that did take over has set the mark to `wait`, and has its own 12 s state.
 */
/**
 * ⛔ AND IT RESERVES THE RETURNING VISITOR'S RECENTS ROW (E-RETURNING option 1, owner O-16, 2026-09-30).
 * On the UNDIRECTED home, a visitor with at least one recent search (the header's own history,
 * `eno:recent_searches` — src/lib/reco-signals.ts) gets one 44px row of those searches between the
 * category grid and the toolbar. The list lives in localStorage, which the server cannot read, so
 * without this the row could only appear after hydration and push the toolbar and the feed down by
 * 60px — a layout shift on every returning cold load. Setting `html[data-has-recents]` here, before the
 * first paint, lets globals.css hold the row open from the first frame; the explorer fills it once it
 * hydrates and keeps the attribute in step afterwards (listings-explorer.tsx, `recentTerms`).
 * ⚠️ THE SAME TEST AS THE ROW: an array holding at least one non-blank string (`recentSearchTerms`).
 * A reservation the row then does not fill would be the shift this exists to prevent.
 * ⚠️ A directed URL returns before it: the row is an undirected-home affordance only.
 */
export const RECENTS_ATTR = 'data-has-recents'

/** The recent searches the returning-visitor row shows: the non-blank strings, trimmed, newest first. */
export function recentSearchTerms(raw: unknown): string[] {
  if (!Array.isArray(raw)) return []
  // De-duplicated case-insensitively, first occurrence wins: the chips are keyed by term (gate 2026-09-30).
  const seen = new Set<string>()
  const out: string[] = []
  for (const x of raw) {
    if (typeof x !== 'string' || !x.trim()) continue
    const t = x.trim()
    const k = t.toLowerCase()
    if (seen.has(k)) continue
    seen.add(k); out.push(t)
  }
  return out
}

/**
 * ⛔ A PHONE PAINTS A DIRECTED LINK ALREADY FOLDED (all21 phone hunt #1; owner, 2026-11-09: "resolve with recommended").
 * The owner's 2026-09-24 "collapse to one compact row" reached only a feed the reader moved: a cold /?q=iphone (an alert
 * email, a shared link) kept the full tile grid, so the first photo sat at y≈440 of 844 while typing the same words put it
 * at y≈275 — one search, two layouts. The fold could not happen after hydration (CLS 0.54, listings-explorer.tsx
 * `foldArmed`), so the first frame is painted folded instead: this attribute marks a URL the explorer WILL fold, and
 * globals.css (phones only) hides the tile and brand rows and holds the compact row's height open; the explorer then
 * mounts the folded row into that space, so nothing moves.
 * ⚠️ `explorerUrlFolds` IS `readExplorerUrl(…).directed` RESTATED FOR RAW PARAMS (explorer-url.prepaint.test.ts holds
 * the two together), and it is never true where `explorerUrlMasks` is false: no mask, no fold.
 * ⚠️ THE 15 s NET LIFTS THE FOLD WITH THE MASK (PREPAINT_SCRIPT): a page whose JavaScript never arrives gets its full
 * category ladder back — its links still work without the explorer. The cost, accepted: a phone whose scripts take longer
 * than 15 s sees the rails return then (one shift), and the explorer, mounting after, keeps the cold rule (no second).
 * One narrower window, accepted: an explorer that reads the mark just before the 15 s mark and commits its fold just after
 * shows the rails for that moment between.
 */
export const FOLD_ATTR = 'data-explorer-fold'
/** Keys whose value directs the feed (with the exceptions in `explorerUrlFolds`). */
export const FOLD_KEYS = ['q', 'category', 'subcategory', 'brand', 'model', 'line', 'type', 'condition', 'priceMin', 'priceMax', 'district'] as const
/** Keys whose value `all` is their default — undirected. */
export const FOLD_ALL_DEFAULT = ['category', 'subcategory', 'brand', 'model', 'type', 'condition', 'district'] as const

/**
 * Will the explorer fold this URL's ladder? `readExplorerUrl(search).directed`, minus what only it can know.
 * ⚠️ THE FIRST VALUE OF EACH KEY, as the explorer reads it (`params.get`): `?category=all&category=electronics` is
 * undirected there, so it must not fold here (review).
 */
export function explorerUrlFolds(search: string | URLSearchParams): boolean {
  let fold = false
  const p = new URLSearchParams(search)
  new Set(p.keys()).forEach((k) => {
    if (fold) return
    const v = (p.get(k) ?? '').trim()
    if (!v) return
    // `grid` is the default view, and an unmasked one (explorerUrlMasks): never folded from the first frame.
    if (k === 'view') { if (v === 'compact' || v === 'map' || v === 'video') fold = true; return }
    if (k === 'deal') { if (v === 'good') fold = true; return }
    if (k === 'province') { if (/^\d{1,6}$/.test(v)) fold = true; return }
    if (v === 'all' && (FOLD_ALL_DEFAULT as readonly string[]).includes(k)) return
    // ⚠️ NOT `attr_*` / `range_*`: the explorer keeps only those its category defines (parseFilterParams), and the
    // category itself already folds — alone they would fold a page the explorer then leaves unfolded.
    if ((FOLD_KEYS as readonly string[]).includes(k)) fold = true
  })
  return fold
}

/**
 * ⛔ A FEED WITH A RUNG PICKED OPENS LIKE THE GOODS SEARCH (owner, 2026-11-16, hub Q17; every phone feed since 2026-11-17: "make
 * sure mobile top navigation is consistent"). On a phone the explorer draws a folded feed that names a category, a subcategory,
 * a brand or a model — with words or without, Teachers and Jobs too — as ONE title line and ONE control row whose chip names the
 * deepest rung (listings-explorer.tsx `oneRow`); this mark tells the first frame so (globals.css, the cold-link rules): the
 * seed's results row leaves the box tree as the answer's will, and the strip waits, unseen, for the chip whose width only the
 * explorer knows. A fold with no rung keeps the reserves of "All categories" (the same globals.css block). Set only with
 * FOLD_ATTR (no fold, no row), lifted with it.
 * ⚠️ `explorerUrlCatRow` IS THE SCRIPT'S RULE FOR RAW PARAMS (explorer-url.prepaint.test.ts holds the two together); the first
 * value of each key decides, as everywhere here.
 */
export const CAT_ROW_ATTR = 'data-explorer-cat-row'
/** The keys that name a rung of the ladder — the chip's words come from the deepest one. */
const CAT_ROW_RUNGS = ['category', 'subcategory', 'brand', 'model'] as const
export function explorerUrlCatRow(search: string | URLSearchParams): boolean {
  const p = new URLSearchParams(search)
  const v = (k: string) => (p.get(k) ?? '').trim()
  if (!CAT_ROW_RUNGS.some((k) => { const x = v(k); return !!x && x !== 'all' })) return false
  return explorerUrlFolds(p)
}

/**
 * ⛔ THE HOME PAGE'S PHONE LANES NEVER PAINT ON A LINK THAT WILL HIDE THEM (owner-approved 2026-11-14, cook r04 home-b "lanes as
 * rails"). On a phone the ISR home now opens on its lanes — Trending, the category lanes, Outstanding businesses, Partners —
 * ABOVE the toolbar and the feed (listings-explorer.tsx `data-home-lanes`), and every query string is served that one
 * document. The explorer draws the lanes only while it shows undirected browse (`showDiscovery`), so a cold /?q=laptop would
 * paint about three screens of lanes and drop them at hydration, moving the whole feed up. This attribute marks such a URL
 * before the first paint and globals.css keeps the lanes out of that frame (display).
 * ⚠️ NOT LIFTED BY THE 15 s NET (unlike the mask and the fold): a page whose JavaScript never arrives keeps the feed where it
 * painted it rather than have three screens of lanes land above a reader at fifteen seconds. The explorer drops it once the
 * lanes have left its tree, or — on a link it leaves undirected after all — once the URL's own answer is drawn.
 */
export const LANES_OFF_ATTR = 'data-home-lanes-off'
/**
 * ⛔ A WORD SEARCH ON A COMPUTER SHOWS NO ASSISTANT STRIP AND NO PARTNER BAND (owner-approved 2026-12-23, hub question 64; globals.css, from
 * sm). `?q=` alone: a picked category keeps both, so a pressed tile never moves under the pointer. Set before the first paint, then
 * kept by the explorer (listings-explorer.tsx) while it is mounted.
 */
export const SEARCH_ATTR = 'data-home-search'

/**
 * Will the explorer hide this URL's undirected-browse chrome (`showDiscovery` false)? `explorerUrlFolds` with one view
 * difference, because the two questions differ there: `?view=compact` folds the ladder from the first frame, but the
 * explorer then un-latches it to the undirected home — lanes and all (globals.css records that path) — while
 * `?view=map` / `?view=video` are takeovers that never show them. Everything else that folds is a filter the explorer
 * applies, and a filtered feed shows no lanes. `?sort=` and `?match=` direct nothing (the mask still covers the seed).
 */
export function explorerUrlHidesLanes(search: string | URLSearchParams): boolean {
  let off = false
  const p = new URLSearchParams(search)
  new Set(p.keys()).forEach((k) => {
    if (off) return
    const v = (p.get(k) ?? '').trim()
    if (!v) return
    if (k === 'view') { if (v === 'map' || v === 'video') off = true; return }
    if (k === 'deal') { if (v === 'good') off = true; return }
    if (k === 'province') { if (/^\d{1,6}$/.test(v)) off = true; return }
    if (v === 'all' && (FOLD_ALL_DEFAULT as readonly string[]).includes(k)) return
    if ((FOLD_KEYS as readonly string[]).includes(k)) off = true
  })
  return off
}

export const PREPAINT_SCRIPT = `(function(){try{var K=${JSON.stringify(MASK_KEYS)};var m=false;new URLSearchParams(location.search).forEach(function(v,k){if(m||!v)return;if(k==='view'){if(v!=='grid')m=true;return}if(K.indexOf(k)>-1||k.indexOf('attr_')===0||k.indexOf('range_')===0)m=true});if(!m){try{var r=JSON.parse(localStorage.getItem(${JSON.stringify(RECENT_SEARCHES_KEY)})||'[]');if(Array.isArray(r))for(var i=0;i<r.length;i++){if(typeof r[i]==='string'&&r[i].trim()){document.documentElement.setAttribute(${JSON.stringify(RECENTS_ATTR)},'');break}}}catch(e){}return}var d=document.documentElement;d.setAttribute('data-explorer-directed','');var c=new URLSearchParams(location.search).get('category');if(c)d.setAttribute('data-explorer-cat',c);var FK=${JSON.stringify(FOLD_KEYS)},FA=${JSON.stringify(FOLD_ALL_DEFAULT)},f=false,P=new URLSearchParams(location.search),S={},h=false;P.forEach(function(_,k){if(S[k])return;S[k]=1;var v=(P.get(k)||'').trim();if(!v)return;if(k==='view'){if(v==='compact')f=true;else if(v==='map'||v==='video')h=true;return}if(k==='deal'){if(v==='good')h=true;return}if(k==='province'){if(/^\\d{1,6}$/.test(v))h=true;return}if(v==='all'&&FA.indexOf(k)>-1)return;if(FK.indexOf(k)>-1)h=true});if(h)f=true;if(f)d.setAttribute(${JSON.stringify(FOLD_ATTR)},'');var R=${JSON.stringify(CAT_ROW_RUNGS)},rr=false;for(var j=0;j<R.length;j++){var x=(P.get(R[j])||'').trim();if(x&&x!=='all')rr=true}if(f&&rr)d.setAttribute(${JSON.stringify(CAT_ROW_ATTR)},'');if(h)d.setAttribute(${JSON.stringify(LANES_OFF_ATTR)},'');if((P.get('q')||'').trim())d.setAttribute(${JSON.stringify(SEARCH_ATTR)},'');setTimeout(function(){if(d.getAttribute('data-explorer-directed')==='')d.setAttribute('data-explorer-directed','late');d.removeAttribute(${JSON.stringify(FOLD_ATTR)});d.removeAttribute(${JSON.stringify(CAT_ROW_ATTR)})},15000)}catch(e){}})();`

/**
 * For a page rendered for its own filters (src/lib/browse-route.ts): the layout's script has just marked the document as one whose seed
 * must be hidden, and this one's grid is the answer. Runs before the grid is parsed, so no masked frame is ever painted; the script's
 * 15 s net finds no mark and does nothing.
 */
export const ANSWERED_SCRIPT = `(function(){var d=document.documentElement;${JSON.stringify(['data-explorer-directed', 'data-explorer-cat', FOLD_ATTR, CAT_ROW_ATTR, LANES_OFF_ATTR])}.forEach(function(a){d.removeAttribute(a)})})();`
