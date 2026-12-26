// GET /api/listings query machinery: the ids fast-path, filter/where building from
// search params, the orderBy branches, and the subcategory facet-count cache.
// Extracted verbatim from route.ts — the route keeps the exported handlers only.
import { ENO_RUN_SELLER_IDS } from '@/lib/eno-run-sellers'
import { HIDDEN_SELLERS_PARAM, parseHiddenSellersParam } from '@/lib/hidden-sellers'
import { appReviewGate } from '@/lib/app-review-gates'
import { marketplaceListingScope, teacherExclusion, scopedListingWhere } from '@/lib/edition-scope'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { NextResponse } from 'next/server'
import { db } from '@/lib/db'
import { categoryWhere } from '@/lib/category-id'
import { serializeListingCard, LISTING_CARD_SELECT } from '@/lib/serialize'
import { Prisma } from '@/generated/prisma/client'
import { attrFiltersFrom, attrWhere, rangeWhereFrom } from '@/lib/attr-match'
import { POSTED_FACET_KEY, postedOffered } from '@/lib/posted-filter'
import { VIDEO_FACET_KEY, videoOffered } from '@/lib/video-filter'
import { fold } from '@/lib/fold'
import { commissionUrlPrefixes } from '@/lib/affiliate-commission'
import { exclusionPredicate, splitExclusions, textPredicate } from '@/lib/search-match'
import { aliasesFor } from '@/generated/model-lineage'
import { localizeListingTitles } from '@/lib/translate'
import { DISTRICTS } from '@/components/marketplace/listings-explorer.constants'
// The cap lives in a client-safe module because the browser has to chunk to the same number.
import { IDS_FAST_PATH_MAX, SAVED_KEEPABLE_STATUSES } from '@/lib/listing-ids'
import { searchDistrictScopeForSlug } from '@/lib/district-slug'
import { hasPlainTextFallback, inferDistrictFromQuery, strippedUnderExplicitDistrict, type DistrictInference } from '@/lib/district-query'
import { parseRadiusParams, radiusWhere } from '@/lib/geo-radius'
import { mapAreaWhere, mapAreaWidth } from '@/lib/map-area'
import { conditionWhere } from '@/lib/listing-condition'
import { splitConditionWords, splitIntentWords, type IntentType } from '@/lib/search-synonyms'
import { provinceWhere, wardWhere } from '@/lib/province-match'
import { PLACES_KIND_PARAM, RENTAL_PLACES } from '@/lib/rental-places'
import { paidJobIds } from '@/lib/job-pay-first'
import { JOB_PAY_PARAM, JOBS_CATEGORY_SLUG } from '@/lib/job-pay-param'
import { HOME_RENTAL_SUBCATS, HOMES_ONLY_PARAM, homesOnlyView } from '@/lib/rental-homes'

// Subcategory facet counts are expensive (one multi-LIKE COUNT per subcategory)
// and change slowly. Memoize per filter-signature with a short TTL so the fan-out
// runs at most once per minute per (category, district, verified) on a warm
// instance, instead of on every cache miss.
const SUBCOUNT_TTL = 60_000
const SUBCOUNT_CACHE_MAX = 500
const subCountCache = new Map<string, { at: number; data: { slug: string; count: number }[] }>()

/**
 * ⛔ THE FEED'S TOTAL WAS THE MOST EXPENSIVE STATEMENT IN THE DATABASE (audit M2 + #362). Measured
 * on production, 2026-09-20 → 09-23: `SELECT COUNT(*) … WHERE verified AND status AND sellerId NOT
 * IN (desk)` was 13% of ALL database time — 7,332 calls at 139 ms, each a sequential scan of the
 * 366 MB heap (the desk exclusion is not in any index, so no count could stay index-only). The
 * facet and subcategory counts beside it were already memoized; the two totals were not, and they
 * ran on every infinite-scroll page for a number the client already had.
 *
 * Same shape as the two caches above: keyed by the full `where`, 60 s fresh — the same minute the
 * response itself promises (`s-maxage=60`), so a total can already be that stale at the edge — and
 * one addition: CONCURRENT IDENTICAL COUNTS SHARE ONE QUERY, as the facet cache does, because the
 * unfiltered home feed is one key for every visitor. Load-more pages hit it too: `total` on page 7
 * is page 1's number, asked for again within the minute. The field is still ALWAYS a number — the
 * explorer, the storefront and the native apps all read it, so dropping it past page 1 would be a
 * contract change, not an optimisation.
 * A failed count is not cached — the next request asks again.
 */
const COUNT_TTL = 60_000
const COUNT_CACHE_MAX = 500
const countCache = new Map<string, { at: number; n: number }>()
const countInFlight = new Map<string, Promise<number>>()

/**
 * "Does ANY live row match?" — resolveFeedFilters' probe, memoized like the counts above (60 s, same
 * bound) so the load-more pages of one search, each of which re-resolves its filters, ask once.
 * Measured on production through the tunnel, 2026-09-24 (median of 7): 49–82 ms when a row exists,
 * ~330 ms to prove none does (a full scan, the rare path). A failed probe is not cached.
 */
const EXISTS_TTL = 60_000
const existsCache = new Map<string, { at: number; yes: boolean }>()
// Concurrent identical probes share one query, as the counts do (codex, opus): the feed, the map's
// buildings and a load-more page can all resolve the same cold search at once, and the zero path is
// a full scan.
const existsInFlight = new Map<string, Promise<boolean>>()
export function anyListingCached(where: Prisma.ListingWhereInput): Promise<boolean> {
  const key = JSON.stringify(where)
  const hit = existsCache.get(key)
  if (hit && Date.now() - hit.at < EXISTS_TTL) return Promise.resolve(hit.yes)
  const running = existsInFlight.get(key)
  if (running) return running
  const work = db.listing
    .findFirst({ where, select: { id: true } })
    .then((row) => {
      const yes = !!row
      existsCache.delete(key)
      if (existsCache.size >= COUNT_CACHE_MAX) existsCache.delete(existsCache.keys().next().value!) // evict oldest
      existsCache.set(key, { at: Date.now(), yes })
      return yes
    })
    .finally(() => existsInFlight.delete(key))
  existsInFlight.set(key, work)
  return work
}

/** Test seam: forget every memoized probe. */
export function resetExistsCache(): void {
  existsCache.clear()
  existsInFlight.clear()
}

/** `db.listing.count({ where })` through the cache above. */
export function countListingsCached(where: Prisma.ListingWhereInput): Promise<number> {
  const key = JSON.stringify(where)
  const hit = countCache.get(key)
  if (hit && Date.now() - hit.at < COUNT_TTL) {
    // LRU on READ, not just on write: the unfiltered home-feed total is the hottest key by far, and
    // a burst of distinct filtered searches must not push it out while it is being served.
    countCache.delete(key)
    countCache.set(key, hit)
    return Promise.resolve(hit.n)
  }
  const running = countInFlight.get(key)
  if (running) return running
  const work = db.listing
    .count({ where })
    .then((n) => {
      countCache.delete(key) // re-inserted below, so a refreshed key moves to the young end
      if (countCache.size >= COUNT_CACHE_MAX) countCache.delete(countCache.keys().next().value!) // evict oldest
      countCache.set(key, { at: Date.now(), n })
      return n
    })
    .finally(() => countInFlight.delete(key))
  countInFlight.set(key, work)
  return work
}

/**
 * Fast path: fetch a specific set of PUBLIC listings by id (used by /saved).
 *
 * Must match the public invariant everywhere else (verified + active) — without status:'active' a
 * saved listing the seller hid or sold would still leak its full payload (title/price/images/
 * coords) to anyone holding the id.
 *
 * ⛔ THE RESPONSE SAYS WHICH IDS IT ACTUALLY LOOKED AT, AND IT MUST KEEP DOING SO. This endpoint
 * used to `.slice(0, 200)` the caller's ids and answer as though that were the whole question. The
 * caller — FavoritesContext — reads a requested id missing from `listings` as "this listing is
 * gone" and DELETES it from the device's saved set. So a device with 201 saved listings lost the
 * 201st permanently on the next load of /saved, silently, with a 200 OK: the id was never
 * evaluated, only truncated away. `evaluated` is the fix and the contract — the exact ids this
 * response is an answer about. Anything outside it is unanswered, never absent, and pruning
 * outside it is data loss. `complete` says whether the caller's list fit; a caller with more must
 * chunk (`IDS_FAST_PATH_MAX`) rather than assume one round trip covered it.
 */
/** Statuses a saved id survives in: live, or ended by its own lifecycle (sold; the apartment rules'
 *  expired / stale). Anything else — hidden, removed — is `gone`. */
const KEEPABLE_STATUSES = SAVED_KEEPABLE_STATUSES

export async function idsFastPath(searchParams: URLSearchParams): Promise<NextResponse | null> {
  const idsParam = searchParams.get('ids')
  // ⚠️ ABSENT AND EMPTY ARE DIFFERENT QUESTIONS. No `ids` at all is a browse request and belongs to
  // the feed below; `?ids=` is a caller asking about an empty set, and answering that with the
  // whole catalog would hand a hydration call every listing on the site.
  if (idsParam === null) return null
  // Dedupe before the cap: a repeated id used to eat one of the 200 slots and push a real
  // one past the edge, which is the same silent loss this whole contract exists to stop.
  const requested = [...new Set(idsParam.split(',').map((s) => s.trim()).filter(Boolean))]
  const ids = requested.slice(0, IDS_FAST_PATH_MAX)
  if (ids.length === 0) return NextResponse.json({ listings: [], total: 0, evaluated: [], complete: true })
  // ONE query over every status a saved id may be KEPT in, split below — two queries could each see a
  // row mid-transition and drop it between them.
  const rows = await db.listing.findMany({
    // Explicit ids (saved, recently viewed) — a recruiter's saved teacher profiles must come back.
    where: await scopedListingWhere({ id: { in: ids }, verified: true, status: { in: [...KEEPABLE_STATUSES] } }, { teachers: true }),
    select: { ...LISTING_CARD_SELECT, status: true },
  })
  // Cards are for LIVE listings only — the shape every caller (saved, recently viewed, the rental
  // basket, the map focus) has always read.
  const byId = new Map(rows.filter((r) => r.status === 'active').map((r) => [r.id, serializeListingCard(r)]))
  const listings = ids.map((id) => byId.get(id)).filter((l): l is NonNullable<typeof l> => !!l)
  const kept = new Set(rows.map((r) => r.id))
  const sold = new Set(rows.filter((r) => r.status === 'sold').map((r) => r.id))
  return NextResponse.json({
    listings: await localizeListingTitles(listings, searchParams.get('lang') || undefined),
    total: listings.length,
    // ⛔ `evaluated` IS THE WHOLE POINT OF THIS RESPONSE SHAPE — see the block comment above.
    evaluated: ids,
    complete: requested.length === ids.length,
    /**
     * ⛔ THE ONLY IDS A CALLER MAY DELETE FROM A DEVICE (Emil-skills audit, 2026-10-06). The saved list
     * used to delete every evaluated id missing from `listings` — so a listing that SOLD or EXPIRED
     * vanished from the buyer's saved items without a word, and renters' shortlists shrank every week
     * under the apartment availability rules. `gone` names the ids with no in-scope row in a keepable
     * status: removed, hidden (compliance takedowns included) or never existed. Sold, expired and stale
     * ids are kept and are in NEITHER list. Naming deletions explicitly makes an older response —
     * without this field — prune nothing at all (fail closed by shape).
     * ⚠️ A DELIBERATE ONE-BIT ORACLE, and for ANY id — this endpoint is public and cannot know the caller
     * saved it (it serves a guest's device list too; an account's own list is /api/saved-listings, which
     * stores and answers only what this path keeps). What it adds is only "existed publicly and ended through its
     * own lifecycle" (expired / stale: in neither list). A takedown (hidden, removed) reads exactly like
     * an id that never existed, so nothing about one is confirmed. Never a status beyond `sold`, never a
     * field of the row.
     */
    gone: ids.filter((id) => !kept.has(id)),
    /** Sold has its own public page (200, noindex), so naming it here says nothing that page does not. */
    sold: ids.filter((id) => sold.has(id)),
  })
}


export type FeedFilterOptions = {
  /**
   * `false` reads `q` as plain text only — no district is inferred from it and no phrase is
   * stripped. Used by resolveFeedFilters' fallback; every other caller leaves it alone.
   */
  inferDistrict?: boolean
  /**
   * Keep teacher profiles in the result even though no `category=teachers` is set. ONLY for the
   * category-dimension facet count, which releases the category filter to ask "how many per
   * category" — without this the Teachers tile always counts 0 and the rail hides it.
   */
  includeTeachers?: boolean
  /**
   * The request's reference instant for time-window filters (the Posted filter, src/lib/posted-filter.ts).
   * The route passes ONE `now` to the feed and to every facet-count base, so the grid and its chips can
   * never sit on opposite sides of a 5-minute step. Omitted = the current time.
   */
  now?: Date
  /**
   * Leave out every listing whose outbound link earns eno a commission (src/lib/affiliate-commission.ts). ONLY the MCP
   * server's search asks (owner 2026-12-01, Manufact policy review: the ChatGPT and Claude directories refuse sponsored
   * content in a plugin's results); the site, A2A, UCP and ODP keep those listings and their `sponsored` label.
   */
  noCommission?: boolean
  /**
   * `false` keeps the intent words out of the text but applies NO listing-type scope for them (`intentScopeFromWords` null).
   * Used by resolveFeedFilters' fallback when the scoped search finds nothing; every other caller leaves it alone.
   */
  intentScope?: boolean
}

/**
 * NOT a commission listing, as a Prisma predicate: isCommissionLink's hosts as URL prefixes, either scheme, any case.
 * ⛔ `affiliateUrl: null` IS SPELLED OUT: SQL's NOT over a NULL column is NULL, so a bare NOT would drop every ordinary
 * listing (they all have no outbound link).
 */
export const NOT_COMMISSION_WHERE: Prisma.ListingWhereInput = {
  // The shops whose tracked link is not in the column (owner, 2026-12-24 — src/lib/eno-run-sellers.ts isShopLinkSeller).
  sellerId: { notIn: [...ENO_RUN_SELLER_IDS] },
  OR: [
    { affiliateUrl: null },
    { NOT: { OR: commissionUrlPrefixes.flatMap((p) => [p, p.replace(/^https:/, 'http:')]).map((startsWith) => ({ affiliateUrl: { startsWith, mode: 'insensitive' as const } })) } },
  ],
}

/** Parse the feed's search params and build the Prisma where clause + the tracked sub-filters. */
/**
 * The viewer's blocked shops from the URL (`xs`), while `ugc-safety` is on — the feed's rule (buildFeedFilters, below), shared
 * with the sparse-search "More in" rail (src/lib/core/related-rail.ts) so a blocked shop is out of both.
 */
export function hiddenShopsParam(searchParams: URLSearchParams): string[] {
  return appReviewGate('ugc-safety') ? parseHiddenSellersParam(searchParams.get(HIDDEN_SELLERS_PARAM)) : []
}

export async function buildFeedFilters(searchParams: URLSearchParams, opts: FeedFilterOptions = {}) {
  const category = searchParams.get('category') || undefined // slug
  const subcategory = searchParams.get('subcategory') || undefined // slug
  const district = searchParams.get('district') || undefined
  const condition = searchParams.get('condition')?.trim().toLowerCase() || undefined
  /**
   * ⛔ A LEADING `-word` EXCLUDES, IT IS NOT TEXT (src/lib/search-match.ts splitExclusions, agent search 2026-12-10).
   * Taken out of `q` BEFORE anything reads it — the district inference, the condition words, the text filter and both
   * rankers see only the words to find — and pushed below as its own AND element, so the keyword path, the semantic
   * path and the total all leave those rows out.
   */
  const { rest: qWithoutExclusions, excluded } = splitExclusions(searchParams.get('q') ?? '')
  const q = qWithoutExclusions.trim() || undefined
  const sort = searchParams.get('sort') || 'newest'
  const verifiedParam = searchParams.get('verified') // 'true' | 'false' | 'all'
  const featuredOnly = searchParams.get('featured') === 'true'
  const limit = Math.min(parseInt(searchParams.get('limit') || '24', 10) || 24, 100)
  const offset = Math.max(parseInt(searchParams.get('offset') || '0', 10) || 0, 0)
  const priceMin = parseInt(searchParams.get('priceMin') || '', 10)
  const priceMax = parseInt(searchParams.get('priceMax') || '', 10)
  // Price-histogram mode: return the price distribution for the CURRENT filters
  // (excluding the price range itself) so the slider can show where the user's
  // range sits in the available inventory.
  const histogram = searchParams.get('histogram') === '1'

  // SECURITY: public callers ALWAYS get verified-only. The `verified` param is
  // ignored here (no auth yet) so the pending moderation queue + the raw
  // guest-submitted phone numbers can never be scraped via ?verified=false/all.
  void verifiedParam
  const verifiedFilter = true

  const andFilters: Prisma.ListingWhereInput[] = []

  andFilters.push({ verified: verifiedFilter })
  // Public feed shows only AVAILABLE listings — sold/hidden stay in the seller's
  // dashboard, out of the browse feed.
  andFilters.push({ status: 'active' })
  if (opts.noCommission) andFilters.push(NOT_COMMISSION_WHERE)
  /**
   * ⚠️ THE SINGLE HIGHEST-LEVERAGE EXCLUSION IN THE APP. eno.vn is a licensed sàn TMĐT and may not
   * offer e-visa or itinerary services — but those are ORDINARY `Listing` rows owned by one desk
   * seller, so nothing here greps for "visa" and nothing looks wrong. `andFilters` is what the main
   * feed, the total count, the price histogram, the facet base, the subcategory groupBy and both
   * semantic-search paths are all built from, so one push closes browse AND search at once.
   *
   * ⚠️ PUSHED AS ITS OWN ARRAY ELEMENT, never spread into a sibling object. This is the documented
   * "caller composes its own AND array" case: a separate element cannot collide with another
   * filter's keys, whereas `{ ...scope, sellerId: x }` would silently drop the exclusion.
   *
   * No try/catch: `marketplaceListingScope()` throws when the desk cannot be resolved, and a 500 on
   * the feed is the correct outcome. An unfiltered feed is a licensing breach nobody notices.
   */
  const editionScope = await marketplaceListingScope()
  if (editionScope.sellerId) andFilters.push({ sellerId: editionScope.sellerId })
  // ⛔ TEACHER PROFILES ONLY ON THE TEACHERS CATEGORY (2026-09-30). This feed composes its own AND
  // array, so it does not inherit scopedListingWhere's default exclusion — without this, teacher
  // cards would fill the home "all" feed, search and every facet count. Own element, as above.
  /**
   * ⛔ THE SHOPS THIS VIEWER BLOCKED (App Store 1.2) — `xs=<ids>`, sent by the explorer for a signed-in blocker only
   * (src/lib/hidden-sellers.ts). Out of the rows, the total, the histogram and the facets alike, so a shop that fills whole
   * pages leaves no empty grid behind. Its own AND element, as above; plain ids only, capped. It can only NARROW a public
   * feed, so it needs no auth — and while `ugc-safety` is off it is ignored.
   */
  const hiddenShops = hiddenShopsParam(searchParams)
  if (hiddenShops.length) andFilters.push({ sellerId: { notIn: hiddenShops } })
  const teachersIn = category === TEACHERS_CATEGORY_SLUG || opts.includeTeachers === true
  const teacherScope = await teacherExclusion({ teachers: teachersIn })
  if (teacherScope) andFilters.push(teacherScope)
  /**
   * STOREFRONT SCOPE — `?seller=<id>`, sent by every query a shop's subdomain makes.
   *
   * ⚠️ ITS OWN AND ELEMENT, BESIDE THE EDITION'S, FOR THE REASON THE NOTE ABOVE GIVES. Two
   * independent `sellerId` conditions in one AND array is exactly right: on the services edition
   * both are present and Postgres intersects them, so a storefront can never widen past the desk
   * scope. Merged into one object, the second would overwrite the first and do precisely that.
   *
   * ⛔ IT IS A FILTER, NOT AN AUTHORISATION. Anyone may pass any seller id here and get that
   * shop's PUBLIC listings — which is no more than `eno.vn/<handle>` has always shown, and the
   * clause below still restricts the result to active, publicly visible rows. What decides whether
   * a shop gets a subdomain at all is `storefront.ts`, on the render path; nothing here is load-
   * bearing for that and this must not be mistaken for it.
   */
  const sellerParam = searchParams.get('seller')?.trim()
  if (sellerParam) andFilters.push({ sellerId: sellerParam })
  /**
   * THE INVERSE, for the "more on eno" grid a storefront renders UNDER its own listings: everything
   * except this shop. Owner, 2026-09-15: a seller page should "show all shops products first then
   * other products" — and eno.vn/vinwonders dead-ended at its 17th card with nothing below it.
   *
   * ⚠️ ITS OWN AND ELEMENT TOO, and for the reason spelled out above rather than by imitation. On
   * the services edition `editionScope.sellerId` pins the feed to the desk; merging this exclusion
   * into that object would overwrite the pin and widen the result past the edition scope, which is
   * a licensing boundary, not a preference. As a separate condition Postgres intersects them, so
   * the worst this can do is return nothing.
   *
   * ⚠️ IT DOES NOT PAIR WITH `seller`. Passing both asks for "this shop and not this shop"; that is
   * an empty set by construction and is left to behave that way rather than being special-cased —
   * a caller doing it has a bug, and silently picking one of the two would hide it.
   */
  const excludeSellerParam = searchParams.get('excludeSeller')?.trim()
  if (excludeSellerParam) andFilters.push({ sellerId: { not: excludeSellerParam } })
  if (featuredOnly) {
    andFilters.push({ featured: true })
  }
  // Tracked like pgTextFilter so resolveFeedFilters can decide on the set WITHOUT the band — the
  // histogram request never carries it, and the two must reach the same decision.
  let priceFilter: Prisma.ListingWhereInput | null = null
  if (!histogram && (!Number.isNaN(priceMin) || !Number.isNaN(priceMax))) {
    const price: Prisma.FloatFilter = {}
    if (!Number.isNaN(priceMin)) price.gte = priceMin
    if (!Number.isNaN(priceMax)) price.lte = priceMax
    priceFilter = { price }
    andFilters.push(priceFilter)
  }
  if (category && category !== 'all') {
    andFilters.push(await categoryWhere(category)) // by id, so the feed reads in index order (category-id.ts)
  }
  // Case-INSENSITIVE and bilingual: stored condition values are inconsistently cased
  // (new/New/Like new/used/Used/Good/mới). "new" matches anything new-ish; "used" is
  // everything else that HAS a condition set — the null guard stops a service or a job
  // counting as used merely by being not-new.
  //
  // ⚠️ THE PREDICATE MOVED TO @/lib/listing-condition AND DID NOT CHANGE. It now has a second
  // caller: the SEO landing rail (seo-landing.tsx). seo-landing-href.ts requires that a landing
  // page's CTA link to exactly the set its rail displayed, and that page links here — so the two
  // must share one definition of "used" or the invariant breaks while both pages still look full.
  {
    const w = conditionWhere(condition as 'new' | 'used' | 'all' | undefined)
    if (w) andFilters.push(w)
  }
  /**
   * Generic district filter driven by DISTRICTS[].match (EN + VI variants), matched against both
   * the `district` and `location` fields.
   *
   * ⛔ AND, FAILING THAT, THE SEO LANDING PAGES' OWN SLUG SPACE. `/c/<category>/<district>` slugifies
   * the free-text district a seller typed, which is a DIFFERENT vocabulary from these curated keys
   * — `district-1`, not `d1`. Handing one of those to the explorer used to fall through to
   * `undefined`, and an undefined filter is NO filter: "Refine in full search" from a district page
   * returned the whole category with the district silently dropped. See src/lib/district-slug.ts.
   *
   * ⚠️ AN UNRESOLVABLE DISTRICT NOW MATCHES NOTHING, WHICH IS A DELIBERATE CHANGE. `?district=junk`
   * used to return the entire catalogue. A scope the caller asked for and the server cannot honour
   * is an empty result, not an unscoped one.
   */
  /**
   * ⛔ A DISTRICT TYPED INTO THE SEARCH BOX IS THE SAME SCOPE AS ONE PICKED — see
   * src/lib/district-query.ts. "Quận 7" used to reach the text filter below as the lone token
   * `quan` (the digit was dropped as too short), which matches every HCMC rental: 20,047 results,
   * identical for every numbered district. Now the phrase selects the district scope and leaves
   * the text filter, which gets only what is left ("căn hộ quận 7" → d7 AND "căn hộ").
   * ⚠️ AN EXPLICIT `?district=` ALWAYS WINS — a person who picked a district asked for the pick.
   * `all` is not a pick — it is the explorer's "no district", so it does not suppress the inference.
   * ⛔ AND A NUMBERED DISTRICT PHRASE NEVER REACHES THE TEXT FILTER (verifier, 2026-09-24). It used to
   * be left as typed under an explicit pick, where "Quận 7" is the lone token `quan` — which matches
   * every HCMC row, so `district=d1&q=Quận 7` answered 1,457 rows, all Quận 1, as though the words had
   * been read. Under a pick it is stripped (strippedUnderExplicitDistrict); a district NAME stays
   * text there, because it folds to specific tokens and may be part of a product's name ("Hồi ức Phú
   * Nhuận", a book) — cutting it lost that query (codex, opus).
   * ⚠️ IT IS PUSHED AS THE DISTRICT FILTER, NOT AS PART OF `pgTextFilter`, and that placement is the
   * point: the semantic path, the facet base and the subcategory counts all drop `pgTextFilter`
   * but keep every structural filter, so the district reaches all of them.
   */
  const explicitDistrict = district && district !== 'all' ? district : undefined
  const phrase: DistrictInference | null = q && opts.inferDistrict !== false ? inferDistrictFromQuery(q) : null
  const inferred = explicitDistrict ? null : phrase
  // Search's scope: d2/d9 also take in Thủ Đức (SEARCH_WIDENED_DISTRICTS, owner 2026-11-16).
  const districtFilter = await searchDistrictScopeForSlug(explicitDistrict ?? inferred?.slug ?? 'all')
  if (districtFilter) {
    andFilters.push(districtFilter)
  }
  /** What is left of `q` for the text filter and for semantic ranking; undefined when nothing is. */
  const stripped = phrase && (!explicitDistrict || strippedUnderExplicitDistrict(phrase)) ? phrase : null
  const afterDistrict = stripped ? stripped.rest || undefined : q
  /**
   * ⛔ CONDITION WORDS LEAVE THE TEXT — AND FILTER NOTHING (field-03; search-synonyms.ts
   * splitConditionWords). "second hand furniture" found 2 unrelated rows because `second` and `hand`
   * had to appear in the text; now it is "furniture".
   * ⛔ NO CONDITION NARROWING (decision at the commit gate, 2026-10-04): members' like-new second-hand items
   * are stored like_new (or new before 2026-11-17), both new-ish to listing-condition.ts. A "not new" filter
   * dropped exactly those from "iphone cũ" and "second hand
   * furniture" — backwards on a second-hand catalogue. The words are simply not text.
   * A query that was ONLY condition words ("second hand", "đồ cũ") is the goods browse: the items for
   * sale (`listingType: 'sell'`), whatever their condition — not rentals, jobs or services.
   * ⚠️ AN EXPLICIT `?condition=` APPLIES AS USUAL (above), and an explicit `?type=` replaces the words'
   * sale scope (below): the reader's pick is the pick.
   * ⚠️ THE SALE SCOPE IS STRUCTURAL, LIKE A DISTRICT READ OUT OF THE WORDS. It stays in the route's facet
   * base, and `saleScopeFromWords` tells releasedParams (facet-counts.ts) to write it back as `type=sell`
   * into the bases that never see `q`, so every chip counts what the grid shows.
   */
  const conditionWords = afterDistrict ? splitConditionWords(afterDistrict) : { rest: '', used: false }
  const afterCondition = conditionWords.used ? conditionWords.rest || undefined : afterDistrict
  /**
   * ⛔ INTENT WORDS LEAVE THE TEXT AND CHOOSE THE LISTING TYPE (search-synonyms.ts splitIntentWords, 2026-12-11): "house for
   * rent" found 1 listing because almost no rental SAYS "for rent"; now it is "house" among the rentals. They leave the text
   * ALWAYS, an explicit `?type=` or not (opus: leaving them in under a type pick brought the 1-result AND back) — but only a
   * query with no type picked gets their scope: the reader's pick is the pick.
   * ⚠️ A HINT, NEVER A WALL: `opts.intentScope === false` builds the same words without the scope, and resolveFeedFilters
   * serves that when the scoped search finds nothing ("house for sale" — every house here is for rent).
   * ⚠️ STRUCTURAL LIKE THE SALE SCOPE BELOW: it stays in the facet base, and `intentScopeFromWords` tells releasedParams
   * (facet-counts.ts) to write it back as `type=` into the bases that drop `q`, so every chip counts what the grid shows.
   */
  const intentWords = afterCondition ? splitIntentWords(afterCondition) : { rest: '', type: null, used: false }
  const textQ = intentWords.used ? intentWords.rest || undefined : afterCondition
  const pickedType = searchParams.get('type')?.trim()
  const typePicked = !!pickedType && pickedType !== 'all'
  const intentScopeFromWords: IntentType | null = !typePicked && opts.intentScope !== false ? intentWords.type : null
  if (intentScopeFromWords) andFilters.push({ listingType: intentScopeFromWords })
  const saleScopeFromWords = conditionWords.used && !textQ && !intentWords.used && !typePicked
  if (saleScopeFromWords) andFilters.push({ listingType: 'sell' })

  /**
   * RADIUS — "within N km of this point", resolved in the DATABASE.
   *
   * ⛔ THIS REPLACES A BROWSER-SIDE FILTER THAT LOST ALMOST EVERYTHING. There was no coordinate
   * parameter at all, so the explorer raised its page size to 100, DISABLED pagination, and
   * haversine-filtered those hundred rows. On 19,359 live listings that is a radius search of page
   * one, and nothing told the reader the other 19,259 were never looked at.
   *
   * ⛔ IT LANDS IN `andFilters`, WHICH IS THE WHOLE REASON IT IS SHAPED AS A PLAIN RANGE PAIR. This
   * one `where` is shared by the feed, the total, the price histogram and the sub-category facet
   * counts, so all five inherit the narrowing unchanged. An earlier draft resolved an exact circle
   * and passed an `id IN (…)` set instead — correct, but 28,224 ids at a 10 km radius on production,
   * which is not a query to hand Postgres. See geo-radius.ts for the measurements.
   *
   * ⚠️ AND NOTHING PRUNES AFTERWARDS: what the box selects is what the reader sees, and the map
   * draws that same box rather than a circle it does not actually apply.
   */
  const radius = parseRadiusParams(searchParams)
  // The area searched from the browse map counts what that map draws there (src/lib/map-area.ts).
  const wideKm = mapAreaWidth(searchParams)
  if (radius) andFilters.push(wideKm ? await mapAreaWhere(radius, wideKm) : radiusWhere(radius))

  /**
   * BUILDING (project) narrowing — the map's "show me this tower's units" filter.
   *
   * ⛔ IT MUST LIVE HERE, IN THE SHARED BUILDER, so the left-hand list and the pin count come from
   * one `where`. /api/listings/buildings calls this same function; the day the two derive their
   * filters separately, a pin says 40 and opens a list of 12. Both plan reviewers raised it.
   * ⚠️ An unknown key yields an EMPTY result, never an unscoped one — same rule the district scope
   * above follows. Silence is recoverable; quietly showing every listing in the city is not.
   */
  const building = searchParams.get('building')?.trim() || undefined
  if (building) andFilters.push({ buildingKey: building })

  // New area model (province → ward). Province matches the listing city (the only
  // level the current listings carry); ward is best-effort against district/location
  // (won't hit pre-2025 listings until they're re-tagged with wards).
  // ⛔ THE AREA FILTER SENDS 'Ho Chi Minh' AND THE WIZARD STORES 'Hồ Chí Minh' — see
  // src/lib/province-match.ts: the sent string alone hid every wizard-posted HCMC listing.
  const province = searchParams.get('province')?.trim()
  if (province) {
    andFilters.push(provinceWhere(province))
  }
  const ward = searchParams.get('ward')?.trim()
  if (ward) {
    // Same split as the province: the filter sends the ward's English name (province-match.ts).
    // ⛔ NEVER A LONGER KNOWN PLACE (2026-10-09 — province-match.ts wardWhere): the bare substring put every "Phú Mỹ Hưng"
    // row — each District 7 teacher, every Phú Mỹ Hưng rental — in HCMC's Phú Mỹ ward.
    andFilters.push(wardWhere(ward, province))
  }
  // Default AND narrows ("honda red" needs both). Visual search (and any "loose"
  // caller) passes match=any → match ANY token, so a descriptive phrase like
  // "blue pen" still surfaces the closest items ("pen") instead of returning nothing.
  const looseMatch = searchParams.get('match') === 'any'
  // The keyword filter is tracked separately (pgTextFilter) so the semantic path can
  // drop it — but it's still pushed into andFilters, so the keyword/fallback path and
  // facet counts behave exactly as before when semantic ranking isn't used.
  let pgTextFilter: Prisma.ListingWhereInput | null = null
  if (textQ) {
    // Accent-insensitive + cross-language: match the folded query against the
    // pre-folded searchText blob (covers EN title + VI titleVi + desc + location).
    // AND each unit so multi-word queries NARROW: "honda red" must match a row
    // containing both (any order/field), not the literal substring.
    // ⛔ THE PREDICATE IS src/lib/search-match.ts, SHARED WITH THE TYPEAHEAD AND THE TRENDING
    // CHIPS: 2-3 character tokens match at a WORD START ("xe" no longer matches "flexes"), and a
    // synonym phrase is one unit ("xe máy" = motorbike, scooter, …). Everything built on
    // `andFilters` — total, histogram, facet counts, buildings — moves with it.
    pgTextFilter = textPredicate(fold(textQ), { loose: looseMatch, typed: textQ })
    if (pgTextFilter) andFilters.push(pgTextFilter)
  }
  // The excluded words (above): a structural element, NOT part of `pgTextFilter`, so the semantic path, which drops the
  // text filter, still leaves those rows out. A query that was only exclusions browses everything but them.
  const exclusionFilter = exclusionPredicate(excluded)
  if (exclusionFilter) andFilters.push(exclusionFilter)

  // Subcategory + intent (listingType) filter on dedicated columns now —
  // taxonomy-aligned, replacing the old per-category keyword heuristics. Tracked
  // separately so the subcategory FACET counts can drop just this clause (a facet's
  // own selection must not constrain its own option counts).
  let subcategoryFilter: Prisma.ListingWhereInput | null = null
  if (subcategory && subcategory !== 'all') {
    subcategoryFilter = { subcategorySlug: subcategory }
    andFilters.push(subcategoryFilter)
  }
  /**
   * `kind=places` — the rentals HUB pages' scope (src/lib/rental-places.ts): homes, not vehicle hire.
   * /c/rentals/<district> counts places and sends this with its sort and Show-more, so page 2 comes
   * from the set page 1 counted. Only on `category=rentals`; ignored anywhere else. It is a fixed
   * clause (not a facet), so the facet counts keep it like any other scope filter.
   */
  if (category === 'rentals' && searchParams.get(PLACES_KIND_PARAM.key) === PLACES_KIND_PARAM.value) {
    andFilters.push(RENTAL_PLACES)
  }
  /**
   * `homes=1` — a rentals district page that lists only homes (SEO wave B, D1; src/lib/rental-homes.ts):
   * apartments, houses and rooms, never offices. Only on `category=rentals` and only with no
   * subcategory chosen: a chosen one is already narrower, and "Office" chosen from the strip must
   * still answer offices rather than nothing.
   * ⛔ IT IS THE SUBCATEGORY CHOICE, SO THE SUBCATEGORY COUNTS RELEASE IT (`subcategoryFilter`, 2026-12-14): the explorer
   * reads this scope now, and picking a kind or "All" there leaves it. Kept as a fixed clause, the strip lost Office,
   * Car and Motorbike (no count → no chip), each of which the tap does return.
   */
  if (homesOnlyView(category, subcategory, searchParams.get(HOMES_ONLY_PARAM.key))) {
    subcategoryFilter = { subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] } }
    andFilters.push(subcategoryFilter)
  }
  // `pay=stated` on Jobs: only those whose card prints a pay (hub question 80). A fixed clause, like `kind=places`.
  if (category === JOBS_CATEGORY_SLUG && searchParams.get(JOB_PAY_PARAM.key) === JOB_PAY_PARAM.value) {
    andFilters.push({ id: { in: await paidJobIds() } })
  }
  const listingType = searchParams.get('type')?.trim()
  if (listingType && listingType !== 'all') {
    andFilters.push({ listingType })
  }
  // Brand filter — canonical slug on the dedicated column (catalogue-aligned).
  const brand = searchParams.get('brand')?.trim()
  if (brand && brand !== 'all') {
    andFilters.push({ brandSlug: brand })
  }
  // Model filter — exact display string (chips carry the catalogue's own value).
  const model = searchParams.get('model')?.trim()
  if (model && model !== 'all') {
    /**
     * ⛔ ONE PRODUCT MEANS ALL ITS SPELLINGS. Measured: the cascade's "Apple Watch Series 8" cell
     * counts 26 — because the count folds aliases — while `?model=Apple Watch Series 8` returned
     * 24. The two "Apple Watch S8" rows are the same watch and were silently missing from a click
     * on the number that promised them.
     *
     * ⚠️ THIS IS NOT THE PREFIX WIDENING THE REVIEWERS REFUSED. `?model=` still names exactly ONE
     * product; it just no longer depends on which of its spellings the importer happened to use.
     * A prefix would have swept in "iPhone 17 Pro Max" under "iPhone 17 Pro", which is a different
     * phone — that is the distinction, and it is why the leaf does not use `?line=`.
     */
    const spellings = [model]
    if (brand && brand !== 'all') {
      for (const [raw, canon] of Object.entries(aliasesFor(brand))) {
        if (canon === model) spellings.push(raw)
      }
    }
    andFilters.push(spellings.length > 1 ? { model: { in: spellings } } : { model })
  }
  /**
   * `line` — a model PREFIX, for the brand cascade's line and generation cells: `?line=iPhone`
   * covers every iPhone, `?line=iPhone+17` every 17 including Pro and Pro Max.
   *
   * ⛔ A PREFIX, NOT A LIST, AND THAT WAS A CORRECTION. The first version passed every matching
   * model string in a `models=a,b,c` param — but Apple's "iPhone" line covers ~200 catalogue
   * strings, which is a URL nobody can share and a query nobody can read. Reviewers flagged both
   * the length and a 60-entry cap that silently truncated the selection. A prefix says the same
   * thing in twelve characters.
   *
   * ⛔ AND `?model=` IS UNTOUCHED. It still means ONE exact string, as every shared link, indexed
   * URL and model facet count already assumes. The cascade's leaf writes `model`; only its line
   * and generation levels write `line`.
   */
  // ⚠️ Capped: the param is user-editable and lands in a LIKE pattern. Prisma parameterises and
  // escapes it, but an unbounded string is still free work for the database from a query string.
  const line = searchParams.get('line')?.trim().slice(0, 120)
  if (line && line !== 'all') {
    /**
     * ⚠️ THE BOUNDARY MATTERS: a bare `startsWith` makes `iPhone 17` swallow `iPhone 17e`, which
     * is a different phone the catalogue really stocks (15 of them). So it is the exact string OR
     * the string followed by a space — never an open-ended prefix.
     */
    const or: Prisma.ListingWhereInput[] = [
      { model: line },
      { model: { startsWith: `${line} ` } },
    ]
    /**
     * ⚠️ ALIASES HAVE TO BE ADDED BACK BY HAND. "Apple Watch S8" is the same watch as "Apple Watch
     * Series 8", but it does not START with "Apple Watch Series", so a prefix match alone would
     * drop it — and the count beside the cell, which folds aliases, would then overstate what the
     * click returns. `brand` is in scope here, which is what makes the lookup possible.
     */
    if (brand && brand !== 'all') {
      for (const [raw, canon] of Object.entries(aliasesFor(brand))) {
        if (canon === line || canon.startsWith(`${line} `)) or.push({ model: raw })
      }
    }
    andFilters.push({ OR: or })
  }

  /**
   * "Good price" — only listings priced below their market band (Listing.marketPosition = 'low', set by
   * the nightly price-stats cron against brand + model + shelf + condition). Owner, 2026-09-15: "tap good
   * price will show prices that are good in that subcategory model or generally all good prices across
   * the app when category brand not chosen" — which is exactly an AND with whatever else is chosen.
   *
   * ⚠️ A FILTER, NOT A SORT VALUE, AND THE DIFFERENCE IS WHERE IT IS HONOURED. It changes WHICH rows
   * exist, and `sort` is a presentation param: facet-counts.ts strips it before counting, the price
   * histogram ignores it, and the explorer's landing gate and empty state treat a sort tap as "not a
   * search". As its own param in `andFilters` it reaches findMany, the total, the sub-category counts,
   * the facet counts and the semantic path's structural filters without any of them knowing about it.
   * Only the literal 'good' is accepted — anything else is no filter, never an error.
   * Measured 2026-09-15 on production: 4.7ms for the first page unfiltered, 25ms for Apple › phones,
   * 216ms for the bare count — no index needed at 76k rows.
   */
  if (searchParams.get('deal') === 'good') andFilters.push({ marketPosition: 'low' })

  // Soft hierarchy: a brand search spans ALL categories, but the category the user
  // was browsing is surfaced FIRST (then the rest of the brand). Not a hard filter.
  const priorityCategory = searchParams.get('priorityCategory')?.trim()

  // Category-specific attribute facets. Both the seed and the post wizard store
  // attributes as JSON using the taxonomy facet `.value` strings, so a generic
  // `"key":"value"` contains-match is exact — no per-category special-casing.
  /**
   * ⚠️ TWO PLACES A FACET VALUE CAN LIVE, AND A FILTER MUST ACCEPT EITHER. Everything a human
   * posts answers each facet ONCE and lives in `attributes` ({"size":"m"}). An imported product
   * sold in eight sizes cannot say that, so multi-valued facets live in `facetTokens`
   * (`|size:m|size:l|`, src/lib/facet-tokens.ts) — a column no seller-typed text reaches (its one
   * public writer, a seller's apartment amenities since 2026-10-20, builds every token from the
   * taxonomy's own values — multi-facet.ts sellerFacetTokens), which is what makes matching it with a
   * `contains` safe.
   * ⚠️ ONLY A TAXONOMY-SHAPED VALUE BUILDS A TOKEN NEEDLE. Facet values are slugs (`eu-44-plus`,
   * `xs-s`); without that check `?attr_size=m|sport:running` assembles `|size:m|sport:running|`,
   * a cross-facet needle no chip can express (a reviewer's catch).
   * ⛔ THE PREDICATE LIVES IN src/lib/attr-match.ts NOW, and the move is the point: the chip counts
   * (src/lib/facet-counts.ts) classify grouped rows with the SAME needles, so a Filter-panel chip's
   * number is what its tap returns. That module also holds the two shapes the plain `"key":"value"`
   * match could not express — an open-ended "6+" room count, and "Fits" chips whose rows store a
   * device name instead of the chip's slug.
   */
  for (const { key, value } of attrFiltersFrom(searchParams)) {
    // `posted` (src/lib/posted-filter.ts) filters a column, so a stray value would narrow ANY feed;
    // it applies only on a view whose Filter panel offers it — never invisibly on vehicle hire.
    if (key === POSTED_FACET_KEY && !postedOffered(category, subcategory)) continue
    // `hasVideo` (src/lib/video-filter.ts) filters a column the same way — only where the Filter panel offers "Has video".
    if (key === VIDEO_FACET_KEY && !videoOffered(category, subcategory)) continue
    andFilters.push(attrWhere(key, value, opts.now))
  }

  // Numeric range facets (year/mileage/engine) live on dedicated columns and filter
  // as a min–max range: `range_<column>=min-max` (either side may be empty/open).
  // The column is allow-listed so a caller can't probe an arbitrary field.
  // ⚠️ THE LOOP LIVES IN attr-match.ts (rangeWhereFrom) since 2026-10-09: the saved-search alert runs the same one over
  // its own link (saved-search-where.ts), so a range alert counts exactly the rows this feed shows for it.
  andFilters.push(...rangeWhereFrom(searchParams))

  // Video feed (4th view): only listings that carry a clip. Pushed into andFilters so it
  // threads through both the keyword and semantic ranking paths (both build from andFilters).
  if (searchParams.get('hasVideo') === '1') andFilters.push({ video: { not: null } })

  const where: Prisma.ListingWhereInput = andFilters.length > 0 ? { AND: andFilters } : {}

  return {
    category,
    // ⚠️ THE TEXT THAT IS LEFT, NOT THE RAW QUERY: the route hands this to semantic ranking, and a
    // query that was only a district ("Quận 7") has no words left to rank on — the district scope
    // in `andFilters` does the work, and no paid Vertex call is made for it.
    q: textQ,
    /** The `DISTRICTS` slug `q` was read as and APPLIED, or null. The explorer shows it as a chip. */
    inferredDistrict: inferred?.slug ?? null,
    /** The full reading behind `inferredDistrict` — resolveFeedFilters needs its words. */
    districtInference: inferred,
    priceFilter,
    sort,
    featuredOnly,
    limit,
    offset,
    priceMin,
    priceMax,
    histogram,
    looseMatch,
    priorityCategory,
    andFilters,
    pgTextFilter,
    /** The query was only condition words: the sale scope (`listingType: 'sell'`) is applied — see above. */
    saleScopeFromWords,
    /** The listing type the query's intent words chose and APPLIED ("for rent" → 'rent'), or null — see above. */
    intentScopeFromWords,
    subcategoryFilter,
    where,
    /**
     * The teacher decision `andFilters` carries (teacherExclusion above). Every later re-scope of these filters
     * (scopedListingWhere) passes THIS, never a literal: true lets a teachers search keep its rows, false re-adds the
     * default exclusion as a backstop on any other search.
     */
    teachersIn,
  }
}

/**
 * THE FEED'S FILTERS, WITH THE DISTRICT READING NEVER ALLOWED TO MAKE A SEARCH WORSE.
 *
 * ⛔ A PRODUCT SEARCH THAT NAMES A PLACE BY ACCIDENT WAS SCOPED TO THAT PLACE AND FOUND NOTHING.
 * Products carry no district (78,425 of the live HCMC rows have none), so a district scope over a
 * product search returns 0 — measured by the verifier on production, 2026-09-24: "Hồi ức Phú Nhuận"
 * (a book) 46 → 0, "pin sạc dự phòng Q3" 1 → 0, "lau nhà Q2" 2 → 0. The parser's context rules catch
 * the common shapes; this is the net under all of them: when the district scope plus the remaining
 * words matches NOTHING and the plain words (no inference) match SOMETHING, the plain reading is
 * served and `inferredDistrict` is null, so the explorer's chip — which follows the response, never
 * its own parse — says no district was applied. When both are empty the district reading stays:
 * its chip and its facet counts still describe what was asked (codex).
 *
 * ⚠️ DECIDED ON THE FILTERS WITHOUT THE PRICE BAND. The histogram request (`histogram=1`) never
 * carries one, and the feed and its price slider must read the query the same way; a band that
 * empties the district's results is the reader's own filter, answered honestly as 0.
 * ⚠️ NOT FOR A BARE NUMBERED DISTRICT (hasPlainTextFallback): its plain reading is the `quan` token
 * the district reading exists to replace.
 * ⚠️ COST: one `findFirst` (LIMIT 1, memoized 60 s and shared in flight — anyListingCached) when a
 * district was inferred and a fallback is possible — measured 49–82 ms through the tunnel when a row
 * exists, ~330 ms to prove none does — and a second one only when the first finds nothing. No query
 * at all for a search without a district, for a bare numbered district, or for a housing search
 * (hasPlainTextFallback).
 * ⚠️ EVERY SURFACE THAT SHOWS A FEED READS THROUGH THIS: the route (rows, total, histogram), its
 * facet counts (handed the decision, see releasedParams) and the map's buildings. The typeahead and
 * saved-search alerts apply the same rule over their own queries.
 */
export async function resolveFeedFilters(searchParams: URLSearchParams, opts: { now?: Date; noCommission?: boolean } = {}) {
  const base = { now: opts.now, noCommission: opts.noCommission }
  const anyRow = async (x: { andFilters: Prisma.ListingWhereInput[]; priceFilter: Prisma.ListingWhereInput | null; teachersIn: boolean }) =>
    anyListingCached(await scopedListingWhere({ AND: x.andFilters.filter((c) => c !== x.priceFilter) }, { teachers: x.teachersIn }))
  const f = await buildFeedFilters(searchParams, base)
  const district = !!f.districtInference && hasPlainTextFallback(f.districtInference)
  const intent = !!f.intentScopeFromWords
  if (!district && !intent) return f
  // ⚠️ A FAILED PROBE KEEPS THE READING IT PROBED (opus): the net must not turn a search that would
  // have answered into a 500. Failures are not cached, so the next request asks again.
  if (await anyRow(f).catch(() => true)) return f
  /**
   * ⛔ THE SAME NET FOR THE INTENT WORDS' TYPE SCOPE (buildFeedFilters `intentScopeFromWords`, 2026-12-11): "house for sale"
   * is `sell` + "house", and every house on eno is for rent — the scope would turn a search that finds houses into 0 (opus,
   * plan review). The readings are tried in this order, the first that finds a row served:
   *   1. the same place without the type — "house for sale thao dien" keeps Thảo Điền (opus, commit gate: dropping the
   *      place first served a stray text match elsewhere);
   *   2. the plain words, no place, with the type — the district net above, as before;
   *   3. the plain words without the type.
   * None finds a row: the first reading stays, so its chips describe what was asked. The served reading's
   * `intentScopeFromWords` / `inferredDistrict` say what was applied, and the facet counts follow them.
   * ⚠️ COST: at most three more anyListingCached probes, and only when the first reading found nothing.
   */
  const tries: FeedFilterOptions[] = []
  if (intent) tries.push({ intentScope: false })
  if (district) tries.push({ inferDistrict: false })
  if (district && intent) tries.push({ inferDistrict: false, intentScope: false })
  for (const t of tries) {
    const g = await buildFeedFilters(searchParams, { ...base, ...t })
    if (await anyRow(g).catch(() => false)) return g
  }
  return f
}

/**
 * How many listings the feed would find for `q` under every other filter of `searchParams` — read the way the feed reads it
 * (resolveFeedFilters), WITHOUT the price band (the nets' own rule above). The zero-result word drop (api/listings/route.ts,
 * src/lib/word-drop.ts) asks it once per droppable word. Memoized 60 s by countListingsCached.
 */
export async function countForQuery(searchParams: URLSearchParams, q: string, opts: { now?: Date } = {}): Promise<number> {
  const p = new URLSearchParams(searchParams)
  p.set('q', q)
  const f = await resolveFeedFilters(p, { now: opts.now })
  return countListingsCached(await scopedListingWhere({ AND: f.andFilters.filter((c) => c !== f.priceFilter) }, { teachers: f.teachersIn }))
}

// Every branch ends with { id: 'desc' } — a UNIQUE, monotonic tiebreaker. Without it,
// rows tied on the sort key get no stable order across independent LIMIT/OFFSET queries,
// so listings appear on two pages AND others are silently skipped as you paginate.
// RANK = the BOUNDED trust⊕recency blend (rankScore, src/lib/ranking.ts) — trust is a
// weighted edge, not a lexicographic override. It's the SOLE key on the default feed and
// the tiebreaker on the explicit price/popular sorts (so a chosen price order is honored,
// but ties favour trusted-and-fresh listings). Restricted sinks, Exceptional floats —
// without burying a fresh, relevant listing under a higher-trust seller's whole catalog.
export function buildFeedOrderBy(sort: string): Prisma.ListingOrderByWithRelationInput[] {
  const RANK: Prisma.ListingOrderByWithRelationInput = { rankScore: 'desc' }
  let orderBy: Prisma.ListingOrderByWithRelationInput[]
  switch (sort) {
    case 'recent':
      // TRUE recency (the results strip's "Mới nhất" tab): pure postedAt, no rank
      // blend. Deliberately a NEW value — the legacy 'newest' keeps its long-standing
      // meaning as the DEFAULT balanced blend (old URLs/params + the semantic-search
      // gate below both key on 'newest'), so nothing pre-existing changes behavior.
      orderBy = [{ postedAt: 'desc' }, { id: 'desc' }]
      break
    case 'price-low':
      orderBy = [{ price: 'asc' }, RANK, { id: 'desc' }]
      break
    case 'price-high':
      orderBy = [{ price: 'desc' }, RANK, { id: 'desc' }]
      break
    case 'popular':
      // "Được quan tâm" / "Most contacted": lead with contactCount (the same demand
      // signal now shown on the card as "Đã liên hệ N"), then views, so the tab's
      // label and its ordering agree. Was views-only, which read as "Most viewed".
      orderBy = [{ contactCount: 'desc' }, { views: 'desc' }, RANK, { id: 'desc' }]
      break
    case 'verified-first':
      orderBy = [{ verified: 'desc' }, RANK, { id: 'desc' }]
      break
    case 'newest':
    default:
      // Default ("Recommended"): the balanced blend, a single scalar sort. featured +
      // recency now live INSIDE rankScore, so this is paging-stable and re-decays daily.
      // Filters are a separate WHERE clause — a location/category narrows, then this ranks.
      orderBy = [RANK, { id: 'desc' }]
  }
  return orderBy
}

/** Subcategory facet counts for the facet base, memoized in the module-level cache above. */
export function getSubcategoryCounts(facetBaseFilters: Prisma.ListingWhereInput[]): Promise<{ slug: string; count: number }[]> {
  // Key on the FULL facet base so a change to ANY active filter (not just
  // category/district) invalidates the cached counts.
  const cacheKey = JSON.stringify(facetBaseFilters)
  const cached = subCountCache.get(cacheKey)
  if (cached && Date.now() - cached.at < SUBCOUNT_TTL) {
    return Promise.resolve(cached.data)
  }
  // One grouped query over the subcategorySlug column (taxonomy-aligned),
  // respecting every active filter except the subcategory selection itself.
  return db.listing
    .groupBy({ by: ['subcategorySlug'], where: { AND: facetBaseFilters }, _count: { _all: true } })
    .then((grouped) => {
      const data = grouped
        .filter((g) => g.subcategorySlug)
        .map((g) => ({ slug: g.subcategorySlug as string, count: g._count._all }))
      if (subCountCache.size >= SUBCOUNT_CACHE_MAX) subCountCache.delete(subCountCache.keys().next().value!) // evict oldest (insertion order)
      subCountCache.set(cacheKey, { at: Date.now(), data })
      return data
    })
}
