import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { folderHead, folderMetadata, pageTitleLang } from '@/lib/folder-metadata'
import { liveFolderOf } from '@/lib/lang-pinned'
import { isRetiredNavCategory } from '@/lib/retired-categories'
import { loadRentIndex, type RentIndexLookup } from '../../../hcmc-rent-index/load-rent-index'
import { roundForDisplay } from '@/lib/rent-index'
import { cityBandCells, cityRentRows, publishableCells, type RentCell } from '@/lib/district-rent-cells'
import { rentIndexRetrySoon } from '@/lib/rent-index-retry'
import { formatCalendarDay } from '@/lib/calendar-day'
import { CityRent, DistrictRent } from './district-rent'
import { RentalSizeBudgets, RentalSizeHeading, RentalSizeLede, RentalSizeName } from './rental-size'
import { DistrictFilterRow, DistrictStripChips } from './district-filter-row'
import { RentalPriceLinks } from '@/components/marketplace/rental-price-chips'
import { liveRentalBands } from '@/lib/rental-price-bands'
import { CategoryFiltersLink } from '../category-filters-link'
import { PILL_BOX, PILL_ON, PILL_REST } from '@/components/ui/chip-style'
import { cn } from '@/lib/utils'
import { scopedListingWhere } from '@/lib/edition-scope'
import { districtPageRows } from '@/lib/district-page-base'
import { paidJobsFirstHead } from '@/lib/job-pay-first'
import { JOBS_CATEGORY_SLUG } from '@/lib/job-pay-param'
import { PLACES_KIND_PARAM, RENTAL_PLACES } from '@/lib/rental-places'
import { HOME_RENTAL_SUBCATS, HOMES_ONLY_PARAM } from '@/lib/rental-homes'
// `{ teachers: true }` on every read here: each one is pinned to ONE categoryId, so the default
// teacher exclusion (scopedListingWhere) can only ever empty /c/teachers — it hides nothing elsewhere.
import { cache } from 'react'
import { db } from '@/lib/db'
import { serializeListingCard, LISTING_CARD_SELECT } from '@/lib/serialize'
import { diverseFeedWindow, feedPageAfterHead } from '@/lib/feed-window'
import { CATEGORY_PAGE_SIZE, categoryPageHref, categoryPageNumber, lastCategoryPage, pagedCategoryHead } from '@/lib/category-pages'
import { pastLastPage, tagPagedRender } from '@/lib/category-pages-server'
import { diversifyBySeller, sharedSeatsFor } from '@/lib/feed-diversity'
import { localizeListingTitles } from '@/lib/translate'
import { adminPrefixTarget, districtScopeForSlug } from '@/lib/district-slug'
import { canonicalDistrictSlug, districtLabel, isCuratedDistrict, mergeDistrictGroups } from '@/lib/district-canonical'
import { MIN_INDEXABLE_LISTINGS, isIndexableCount } from '@/lib/index-floor'
import { staleBelowFloor } from '@/lib/stale-noindex'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { localizedHref } from '@/lib/lang-pinned'
import { folderIndexing, langAlternatesFor } from '@/lib/lang-alternates'
import { HCMC_SHORT, RENTAL_SIZE_LABEL, crumbNames, districtMetadata, districtRentalsHeadline, homeFacts, linkedTier, listsHomesOnly, pageLang, rentalSizeMetadata, rentalsPlaceLabel } from '../category-copy'
import { AreaChipsRow } from '../(index)/area-chips-row'
import { loadRentalCityChips } from '../category-data'
import { CategoryGuides, DistrictHeading, DistrictLede, OtherRentalsLink, PlaceName, RentalsDistrictHeading, RentIndexLink } from '../category-text'
import { guidesForCategory } from '@/lib/category-guides'
import { RENTAL_GUIDE_LIMIT, rentalGuides } from '@/lib/rental-guide-links'
import { notFound, permanentRedirect } from 'next/navigation'
import type { Metadata } from 'next'
import { pageShare } from '@/lib/site-identity'
import Link from 'next/link'
import { Header } from '@/components/marketplace/header'
import { Footer } from '@/components/marketplace/footer'
import { SellerListings } from '@/components/marketplace/seller-listings'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Badge } from '@/components/ui/badge'
import { SlidersHorizontal } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { Breadcrumb, BreadcrumbItem, BreadcrumbLink, BreadcrumbList, BreadcrumbPage, BreadcrumbSeparator } from '@/components/ui/breadcrumb'
import { Tr } from '@/context/language-context'
import { ViTwinLink } from '@/components/marketplace/vi-twin-link'
import { GridDealsNote, GridLedeTail, GridWards, ReportNote } from '@/components/marketplace/grid-about'
import { topWards } from '@/lib/district-wards'
import { HCMC_RENTAL_CITY, RENTAL_CITIES, dominantRentalCity, isRentalCitySlug, rentalCityForSlug, type RentalCity } from '@/lib/rental-cities'
import { buildingRentCells, rentalBuildingForSlug } from '@/lib/rental-buildings'
import { RENTAL_SIZE_PAGES, RENTAL_SIZE_RENT_SELECT, rentalSizePageForSlug, rentalSizeRents, rentalSizeWhere, type RentalSizePage } from '@/lib/rental-size-pages'
import { matchesProvinceRow, provinceWhere } from '@/lib/province-match'
import type { Prisma } from '@/generated/prisma/client'

/**
 * 1 day. It was 7 days ("long-tail combo, client fetches live, weekly regen is plenty") until the page's
 * ROBOTS tag started to depend on its count (SEO wave B, I1): a district that crosses the indexing
 * floor (src/lib/index-floor.ts) in either direction must say so within the sitemap's own daily
 * revalidate, not a week after the sitemap has started or stopped submitting it.
 */
export const revalidate = 86400

/** `page`: only on the `~p/[page]` route (src/lib/category-pages.ts — the proxy's `?page=N`, N ≥ 2), absent on page 1. */
type Props = { params: Promise<{ lang: string; category: string; district: string; page?: string }> }

// Render district pages on-demand (ISR), NOT at build. Prerendering all
// district combos in parallel during the Vercel build bursts the pooled
// Supabase connection (PrismaClientKnownRequestError on prerender). On-demand
// rendering does one query per request, caches via `revalidate`, and the pages
// are still discoverable via the sitemap. dynamicParams defaults to true.
export async function generateStaticParams() {
  return []
}

/** Cards rendered into the HTML. Everything past it is reachable through the scoped query below. 24, not 48 (owner, 2026-11-26: "Trims + 24 cards" — Seobility flags a page over ~500 KB of HTML and a card costs 8–18 KB; the rest load as the reader scrolls). */
const DISTRICT_PAGE_SIZE = CATEGORY_PAGE_SIZE
const AREA_CHIP = 'relative shrink-0 whitespace-nowrap px-3.5 py-1.5 font-semibold text-body hover:bg-accent hover:text-accent-foreground'
/** Sibling "By area" chips. A category can carry hundreds of districts; a chip row cannot. */
const SIBLING_DISTRICTS = 24

/**
 * `cache()` dedupes this between generateMetadata and the page render (same request) so the
 * category is aggregated ONCE per request, not twice.
 *
 * ⛔ THE DISTRICT IS SELECTED IN THE DATABASE NOW, AND THE OLD SHAPE COULD 404 A REAL DISTRICT.
 * District is free text and `slugify` has no Postgres equivalent, so this used to fetch the
 * category's top 600 listings and filter them in JavaScript. Three things followed, all invisible:
 * a district whose listings all rank below 600 in its own category returned NO rows and the page
 * answered 404 for a place that exists; the heading counted the survivors of that 600-row window
 * and reported them as the district's inventory; and the "By area" chips were whichever districts
 * happened to appear in it. A category with more than 600 active listings — one import already
 * produced 9,726 — hit all three at once.
 *
 * ⚠️ ONE GROUP BY ANSWERS ALL OF IT. Every district in the category with its true count: the slug
 * match runs over that vocabulary (a few hundred strings) instead of over listings, the count is
 * the count, the chips are the real siblings ordered by size, and 404 now means the aggregate has
 * no such district — which is the only honest reason to say so.
 */
const load = cache(async (categorySlug: string, districtSlug: string) => {
  const cat = await db.category.findUnique({ where: { slug: categorySlug } })
  if (!cat) return null
  // scopedListingWhere composes through AND, so the existing NOT survives untouched. This scopes
  // the visible grid and the ItemList JSON-LD together — they read the same rows.
  /**
   * ⛔ EXACTLY THE FEED'S PREDICATE, WITH NO EXTRA CLAUSE. This carried `NOT: { district: null }`,
   * which `/api/listings` does not — and a curated slug's scope is an OR across `district` AND
   * `location`, so a row with a null district but a matching LOCATION is in the feed's set and was
   * out of this page's. The page then announced one total while the first sort showed a larger one
   * and Show-more paged over rows the page had never counted (external review).
   */
  /**
   * ⛔ FOR RENTALS, PLACES ONLY (src/lib/rental-places.ts) — the lede says "N places for rent … every
   * one links to its original listing on a partner property portal", which is untrue of a Mioto car.
   * The same clause rides every sort and Show-more as `kind=places` (feed-query.ts), so the feed's
   * predicate and this page's stay the same set.
   */
  const placesOnly = categorySlug === 'rentals'
  // The live category rows (places only for rentals) — one definition, shared with the teach guides' district links,
  // which must count exactly what this page counts (district-page-base.ts).
  const base = await scopedListingWhere(districtPageRows(cat), { teachers: true })
  /**
   * ⛔ THE SAME SCOPE THE FEED WILL USE, RESOLVED ONCE. This page used to select districts by exact
   * stored name while every sort and Show-more from it sent the slug to /api/listings, which
   * matched the CURATED spellings instead — a broader set. 12 of the 23 curated slugs are exactly
   * what a stored name slugifies to, so on most district pages the first interaction silently
   * changed both the total and the membership. `districtScopeForSlug` is now the only definition.
   */
  /**
   * ⛔ A RENTALS CITY PAGE (rental-cities.ts; owner 2026-11-30) IS THE AREA FILTER'S PROVINCE: `provinceWhere`, the predicate
   * `/api/listings?province=` applies, so Show-more (`serverScope.params.province`) pages over this same set.
   */
  const cityPage = placesOnly ? RENTAL_CITIES.find((c) => c.slug === districtSlug) ?? null : null
  // A BUILDING PAGE (rental-buildings.ts): the feed's own `?building=` scope, on this same template.
  const building = placesOnly && !cityPage ? rentalBuildingForSlug(districtSlug) : null
  // A SIZE PAGE (rental-size-pages.ts): a district's apartments of one bedroom count that a foreigner can rent.
  const size = placesOnly && !cityPage && !building ? rentalSizePageForSlug(districtSlug) : null
  const sizeScope = async (p: RentalSizePage) => rentalSizeWhere(p, await districtScopeForSlug(p.district))
  const scope = cityPage ? provinceWhere(cityPage.province) : building ? { buildingKey: building.key } : size ? await sizeScope(size) : await districtScopeForSlug(districtSlug)
  if (!scope) return null
  const where = { AND: [base, scope] }
  /**
   * ⛔ ONE GROUP BY ON SUBCATEGORY, NOT A COUNT (SEO wave B, D1). Every live row falls in exactly one
   * group, the null one included, so `total` — the sum — is the count this replaced: EVERY rental in
   * scope (places only). I1's robots floor and the stale-noindex window read it, and the sibling
   * chips stay a subset of it (order rule 3). The groups also give the homes (apartments, houses,
   * rooms — HOME_RENTAL_SUBCATS) and the office count the "Also here" link names.
   */
  // edition-lint-allow: `base` IS `await scopedListingWhere(..., { teachers: true })` above, and every read on
  // this page composes it — the desk exclusion cannot be lost by an AND. The rule counts guard
  // MENTIONS against reads, so one scoped predicate feeding three reads reads as two unguarded.
  const bySubGroups = await db.listing.groupBy({ by: ['subcategorySlug'], where, _count: { _all: true } })
  const total = bySubGroups.reduce((n, g) => n + g._count._all, 0)
  if (total === 0) return null
  const bySub = Object.fromEntries(bySubGroups.map((g) => [g.subcategorySlug ?? '', g._count._all]))
  /**
   * ⛔ WHILE A RENTALS PAGE HAS HOMES, IT LISTS ONLY HOMES (D1; decisions D-a, D-b). Offices and
   * shopfronts were among the first cards and the first ItemList entries of pages titled for people
   * looking for somewhere to live; they move behind the `nofollow` "Also here" link. With no home in
   * scope the page lists every rental, as before. The grid, the ItemList and Show-more (`homes=1`,
   * feed-query.ts) all read this one `listed` scope.
   */
  const homes = placesOnly ? homeFacts(bySub) : null
  // …unless the homes alone are under the floor on an indexable page (listsHomesOnly, category-copy.ts).
  const homesOnly = listsHomesOnly(homes, total, MIN_INDEXABLE_LISTINGS)
  const listed = homesOnly ? { AND: [where, { subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] } }] } : where
  /**
   * ⛔ PAGE 1 IS THE API'S OWN offset 0, NOT A PLAIN RANK ORDER. Show-more sends sort=newest, and
   * under that sort /api/listings serves `diverseFeedWindow` + `diversifyBySeller` (route.ts), not
   * `rankScore desc` — this said the two were equal, and they were not: the first Show-more continued
   * a different sequence, so rows repeated (deduped away) and rows never appeared. Same window, same
   * seat rule as the API reads it for `?category=&district=`, reorder THEN slice. Card projection:
   * the page renders <ListingCard> slots only. The window re-scopes `where` itself (feed-window.ts).
   */
  const sharedSeats = sharedSeatsFor(null, categorySlug)
  // `teachers: true` like every read on this page (see the import): the window RE-APPLIES the scope, and without the
  // flag it re-added the teacher exclusion — every /c/teachers/<district> page counted its teachers, then listed none
  // and 404ed (measured 2026-10-14: /c/teachers/d7 404 with three live teachers in District 7).
  // ⛔ `fresh` on a teacher district page (2026-10-15, feed-window.ts WindowOptions.fresh): the window memo is
  // process-local and no purge clears it, so a regeneration right after a teacher purge re-baked the old rows into
  // this page's 24h ISR HTML. Every other category keeps the memo.
  // Jobs: those that state their pay first, as the API deals them (hub question 80, job-pay-first.ts).
  const isJobs = categorySlug === JOBS_CATEGORY_SLUG
  const head = isJobs
    ? await paidJobsFirstHead(listed, [{ rankScore: 'desc' }, { id: 'desc' }], LISTING_CARD_SELECT, { sharedSeats, teachers: true })
    : await diverseFeedWindow(listed, [{ rankScore: 'desc' }, { id: 'desc' }], LISTING_CARD_SELECT, { sharedSeats, teachers: true, fresh: categorySlug === TEACHERS_CATEGORY_SLUG })
  // The dealt head is kept (`dealt`): page N ≥ 2 is cut from it at the API's own offset (feedPageAfterHead, below).
  const dealt = isJobs ? head : diversifyBySeller(head, { sharedSeats })
  const rows = dealt.slice(0, DISTRICT_PAGE_SIZE)
  if (rows.length === 0) return null
  /**
   * RENTALS: THE CITY THIS PAGE IS IN (rental-cities.ts) — the page's own on a city page; Ho Chi Minh City for a curated district;
   * else the city most of the scope's rows are stored under. It names the city after a district ("Tay Ho, Hanoi"), puts the
   * city page in the breadcrumb, and keeps the sibling chips inside the city: Tay Ho's siblings were District 7 and Go Vap.
   */
  const city: RentalCity | null = cityPage ?? (placesOnly ? (building || size || isCuratedDistrict(districtSlug) ? HCMC_RENTAL_CITY : await dominantCity(where)) : null)
  /**
   * The siblings of a CITY page and of a Hanoi or Da Nang district come from that city. A curated HCMC district's stay the whole
   * category's, exactly as before (Opus gate, three rounds: a province filter there could drop a row stored without a city from
   * an existing chip — measured 0 such rows, but those pages were right and stay untouched).
   */
  const siblingCity = city && (cityPage || !isCuratedDistrict(districtSlug)) ? city : null
  const [groups, linked, noindex, byLocation, byPrice, sizes] = await Promise.all([
    // Sibling chips come from one aggregate over the whole category — over its city, on a city page or a non-HCMC district.
    db.listing.groupBy({
      by: ['district'],
      // ⚠️ THIS one keeps the null exclusion: a chip needs a district name to be a chip.
      where: { AND: [base, { NOT: { district: null } }, ...(siblingCity ? [provinceWhere(siblingCity.province)] : [])] },
      _count: { _all: true },
      orderBy: { _count: { district: 'desc' } },
    }),
    /**
     * ⚠️ HOW MUCH OF THIS SCOPE IS LINKED FROM ANOTHER PORTAL — it decides whether the lede and the
     * description close on the report sentence or say where the listings open (category-copy.ts).
     * Every rental in the 2026-09-27 supply sample (1,510 listings across categories) was an import.
     */
    // edition-lint-allow: `where` is `{ AND: [base, scope] }`, base = scopedListingWhere(..., { teachers: true }) above.
    // By subcategory, so the homes' own tier comes from the same read (the homes lede speaks of them).
    db.listing.groupBy({ by: ['subcategorySlug'], where: { AND: [where, { affiliateUrl: { not: null } }] }, _count: { _all: true } }),
    /**
     * ⛔ `noindex` ONLY AFTER 14 DAYS UNDER THE FLOOR (SEO wave B, I1b; decision I-g;
     * src/lib/stale-noindex.ts). The scope is this page's without its liveness clause — the same
     * category, places-only on rentals, the same place — so a listing that left inside the window
     * is counted toward what the page may have held. At or over the floor it runs no query.
     */
    staleBelowFloor({
      where: { AND: [placesOnly ? { AND: [{ categoryId: cat.id }, RENTAL_PLACES] } : { categoryId: cat.id }, scope] },
      live: total,
      floor: MIN_INDEXABLE_LISTINGS,
      teachers: categorySlug === TEACHERS_CATEGORY_SLUG,
    }),
    // The wards the lede names (district-wards.ts: Seobility crawl 11 read D12 and D8 as one page), over what the grid lists.
    // edition-lint-allow: `listed` is `where` (or it AND the home aisles), where = { AND: [base, scope] } above.
    db.listing.groupBy({ by: ['location'], where: listed, _count: { _all: true }, orderBy: { _count: { location: 'desc' } }, take: 300 }),
    // Which price buttons this place gets (rental-price-bands.ts liveRentalBands), over the homes the grid lists.
    // edition-lint-allow: `listed` is `where` AND the home aisles, as above.
    homesOnly ? db.listing.groupBy({ by: ['price'], where: listed, _count: { _all: true } }) : [],
    // The size pages of this district at the indexing floor, each on its own page's count: the chips beside the district's.
    Promise.all((placesOnly ? RENTAL_SIZE_PAGES.filter((p) => p.district === (size?.district ?? districtSlug)) : []).map(async (p) =>
      // edition-lint-allow: `base` IS `await scopedListingWhere(..., { teachers: true })` above.
      isIndexableCount(p === size ? total : await db.listing.count({ where: { AND: [base, await sizeScope(p)] } })) ? p : null,
    )).then((all) => all.filter((p) => p !== null)),
  ])
  /**
   * ⚠️ MERGED BY CANONICAL SLUG (district-canonical.ts). Two stored spellings of one place ("Quận Củ
   * Chi" / "Huyện Củ Chi", "Thao Dien" / "Thảo Điền") are two rows in the aggregate but ONE
   * destination; this used to dedupe by `slugify(name)`, which still drew both Củ Chi chips and
   * linked every numbered district as `quan-N` beside its curated `dN`.
   */
  // ⛔ On rentals a stored district that names a CITY ("Hà Nội") is no sibling: its slug is a city page's (rental-cities.ts).
  const districts = mergeDistrictGroups(groups.map((g) => ({ district: g.district, count: g._count._all }))).filter((d) => !(placesOnly && isRentalCitySlug(d.slug)))
  // A curated place is named from DISTRICTS; anything else from a stored spelling in scope; a city page from its table.
  const place = cityPage ? cityPage.label : building ? building.label : size ? RENTAL_SIZE_LABEL[size.bedrooms] : districtLabel(districtSlug, rows.find((r) => r.district)?.district ?? null)
  const linkedAll = linked.reduce((n, g) => n + g._count._all, 0)
  const linkedHomes = linked.reduce((n, g) => n + ((HOME_RENTAL_SUBCATS as readonly (string | null)[]).includes(g.subcategorySlug) ? g._count._all : 0), 0)
  return {
    cat, matched: rows, dealt, listed, total, linked: linkedTier(linkedAll, total), place, inHcmc: isCuratedDistrict(districtSlug), districts, noindex,
    city, cityPage: !!cityPage, building, size, sizes,
    // edition-lint-allow: `listed` is `where` AND the home aisles, as the building's read below.
    sizeRents: size ? rentalSizeRents(await db.listing.findMany({ where: listed, select: RENTAL_SIZE_RENT_SELECT })) : null,
    // The building's own medians (its page's rent block and description).
    // edition-lint-allow: `listed` is `where` AND the home aisles, where = { AND: [base, scope] } above.
    buildingRents: building ? buildingRentCells(await db.listing.findMany({ where: listed, select: { price: true, attributes: true }, take: 1000 })) : [],
    // The city named after a non-HCMC-curated district's name (title, H1); none on a city page, whose place is the city.
    cityShort: !cityPage && !building && !size && !isCuratedDistrict(districtSlug) && city ? city.short : null,
    wards: topWards(byLocation.map((g) => ({ location: g.location, count: g._count._all }))),
    homes: homesOnly ? homes : null,
    priceBands: liveRentalBands(byPrice.map((g) => ({ price: g.price, count: g._count._all }))),
    homesLinked: homesOnly ? linkedTier(linkedHomes, homes!.total) : ('none' as const),
    /**
     * ⚠️ THE TITLE, H1 AND DESCRIPTION NAME A RENTALS PLACE IN SEARCHERS' WORDS (D-d:
     * RENTALS_PLACE_LABEL — "District 2 (Thao Dien)", "District 9"); the breadcrumb, chips and
     * JSON-LD keep `place`, the DISTRICTS label.
     */
    searchPlace: cityPage ? cityPage.search : building ? building.search : size ? rentalsPlaceLabel(size.district, districtLabel(size.district)) : placesOnly ? rentalsPlaceLabel(districtSlug, place) : place,
  }
})

/** The rental city most of a scope's rows are stored under (`Listing.city`, read by the area filter's own aliases), or null. */
async function dominantCity(where: Prisma.ListingWhereInput): Promise<RentalCity | null> {
  // edition-lint-allow: `where` is `{ AND: [base, scope] }`, base = scopedListingWhere(..., { teachers: true }) in load().
  const groups = await db.listing.groupBy({ by: ['city'], where, _count: { _all: true } })
  return dominantRentalCity(groups.map((g) => ({ city: g.city, count: g._count._all })), (stored, province) => matchesProvinceRow({ city: stored }, province))
}

/**
 * THE ONE URL THIS PLACE LIVES AT, OR NO PAGE AT ALL — resolved before anything renders.
 *
 * ⛔ ONE PLACE HAD TWO OR THREE LIVE URLS. `/c/rentals/quan-2` and `/c/rentals/d2` both answered 200,
 * self-canonical, with the same 3,741 listings; "Huyện Củ Chi" and "Quận Củ Chi" split one district
 * into two pages; `/c/rentals/thao-dien`, `/phu-my-hung`, `/district-2` and `/thanh-pho-thu-duc`
 * answered 200 + "Page not found" (measured 2026-09-27). Now the request is mapped to its canonical
 * slug (district-canonical.ts); that slug's scope is counted IN THIS CATEGORY; empty is a real 404,
 * and a twin that is not the canonical spelling is a 308 to it.
 *
 * ⚠️ THE COUNT HAPPENS BEFORE THE REDIRECT, on the canonical scope, so a 308 never lands on a 404:
 * `/c/electronics/thao-dien` would map to `d2`, which holds no electronics, so it 404s here
 * instead of redirecting to an empty page. The canonical scope contains every row the old spelling
 * showed (pinned per alias in district-canonical.test.ts), so a non-empty source always redirects.
 *
 * ⚠️ BOTH ANSWERS ARE REAL STATUSES ONLY BECAUSE NO `loading.tsx` SITS ABOVE THIS SEGMENT — the
 * category skeleton lives in `../(index)/`. Guarded by district-status-contract.test.ts.
 *
 * ⚠️ THE QUERY STRING IS DROPPED ON THE 308. Reading `searchParams` would opt this ISR page into
 * per-request rendering; a twin URL carrying one is not worth that.
 */
async function resolve(params: Props['params']) {
  const { lang, category, district, page: rawPage } = await params
  // `?page=N` (src/lib/category-pages.ts): 1 on this route, N on `~p/[page]`, which renders this same component.
  const page = categoryPageNumber(rawPage)
  if (page === null) notFound()
  let raw = district
  try {
    raw = decodeURIComponent(district)
  } catch {
    // A malformed escape is not a place; canonicalDistrictSlug slugifies what arrived.
  }
  // A rentals city page, or one of its aliases (`/c/rentals/saigon` → 308 `/c/rentals/ho-chi-minh-city`), before any district.
  const cityHit = category === 'rentals' ? rentalCityForSlug(raw) : null
  let canonical = cityHit ? cityHit.slug : canonicalDistrictSlug(raw)
  // An old prefixed spelling (`quan-tay-ho`, stored "Quận Tây Hồ") is its unprefixed place's URL (district-slug.ts adminPrefixTarget),
  // whose scope holds both spellings — so the 308 below loses nothing. Asked only of a slug that could be one.
  if (!cityHit && /^(?:quan|huyen)-/.test(canonical) && !isCuratedDistrict(canonical)) canonical = (await adminPrefixTarget(canonical)) ?? canonical
  const data = canonical ? await load(category, canonical) : null
  // Real 404 (not soft-404) for an unknown category/district — before streaming.
  if (!data) notFound()
  // ⛔ In the reader's language (localizedHref): `/vi/c/<cat>/<alias>` renders at this same vi entry, and a plain
  // target would hand the Vietnamese twin to the English URL (phase-1 /vi families, 2026-11-19).
  // …keeping the page asked for: `/c/rentals/quan-2?page=2` is page 2 of `/c/rentals/d2`.
  if (canonical !== district) permanentRedirect(categoryPageHref(localizedHref(`/c/${data.cat.slug}/${canonical}`, lang), page))
  // A page past the grid's last (`serverScope.total` below: the homes while the grid is homes) is a 404 like an unknown place —
  // kept a minute, not 24 h, so a next link made when stock grows never lands on it (category-pages-server.ts).
  const lastPage = lastCategoryPage(data.homes ? data.homes.total : data.total)
  if (page > lastPage) await pastLastPage()
  // `lang` is the copy's language (en | vi); `seg` the `[lang]` segment itself, which a live language folder's page (`ko`) keeps
  // for its canonical and its links (src/lib/lang-pinned.ts LIVE_FOLDERS) — with no folder live they are the same.
  return { lang: pageLang(lang), seg: lang, district: canonical, data, page, lastPage }
}

/** In a live language folder (`/ko/…`) the head is in that language (src/lib/folder-metadata.ts); en|vi exactly as before. */
export async function generateMetadata(props: Parameters<typeof baseMetadata>[0]): Promise<Metadata> {
  const { lang } = await props.params
  const md = await folderMetadata(lang, await baseMetadata(props))
  const { lang: copyLang, data, page, lastPage } = await resolve(props.params)
  const head = liveFolderOf(lang) ? await folderHead(lang, md, 'place', { name: data.cat.name, place: data.size ? `${RENTAL_SIZE_LABEL[data.size.bedrooms].en}, ${data.searchPlace.en}` : data.searchPlace.en }) : md
  // rel=prev/next on every page; from page 2 the canonical, hreflang and og:url are the page's own (src/lib/category-pages.ts).
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, pagedCategoryHead(head, page, lastPage, copyLang))
}

async function baseMetadata({ params }: Props): Promise<Metadata> {
  const { lang, seg, district, data } = await resolve(params)
  const hostUrl = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
  // The rent block's figures for the description (OpenSEO audit 2026-12-07): the page's own read, shared through
  // loadRentIndex's cache. A miss leaves the description as it was.
  const rent = data.cat.slug === 'rentals' && data.inHcmc && data.homes && !IS_SERVICES ? await districtRent(district) : null
  // The Ho Chi Minh City page's own: the whole-city line of its table.
  const cityCells = data.cat.slug === 'rentals' && data.cityPage && data.city?.slug === HCMC_RENTAL_CITY.slug && data.homes && !IS_SERVICES ? await cityRentCells() : []
  // ⚠️ "— Trusted" IS GONE from the title: over linked stock it was a claim the page cannot make.
  const { title, description } = data.size && data.sizeRents ? rentalSizeMetadata({ bedrooms: data.size.bedrooms, place: data.searchPlace, total: data.total, linked: data.linked, rents: {
    ...data.sizeRents,
    lowest: data.sizeRents.lowest && roundForDisplay(data.sizeRents.lowest),
    median: data.sizeRents.median && roundForDisplay(data.sizeRents.median),
  } }, lang, SITE_NAME) : districtMetadata(
    {
      category: { slug: data.cat.slug, name: data.cat.name, nameVi: data.cat.nameVi }, place: data.searchPlace, inHcmc: data.inHcmc, city: data.cityShort,
      total: data.total, linked: data.linked, homes: data.homes, homesLinked: data.homesLinked,
      longPlace: data.cityPage && data.city?.slug === HCMC_RENTAL_CITY.slug,
      rent: (data.building ? data.buildingRents : rent?.cells ?? cityCells).map((c) => ({ ...c, median: roundForDisplay(c.median) })),
    },
    lang,
    SITE_NAME,
  )
  const meta: Metadata = {
    title,
    description,
    /**
     * ⛔ BELOW THE FLOOR, `noindex, follow` (SEO wave B, I1; src/lib/index-floor.ts). A district page of
     * one to nine cards is thin — `/c/rentals/can-gio` held one rental — and it answered 200 with no
     * robots directive at all. `data.total` is the page's full count (imports included, places only on
     * rentals), the number its own lede prints. `follow` keeps its cards and chips crawlable. No
     * chip, sibling chip or rent-index row links a page under the floor, so it is reachable only by
     * its URL.
     * ⛔ AND ONLY ONCE IT HAS BEEN UNDER THE FLOOR FOR 14 DAYS (I1b, decision I-g): `data.noindex`,
     * computed in load(). A dip of days stays indexable, unlinked and unsubmitted.
     */
    // ⛔ A RETIRED SHELF's district page too, whatever its count (src/lib/retired-categories.ts; the sitemap skips it).
    ...(data.noindex || isRetiredNavCategory(data.cat.slug) ? { robots: { index: false, follow: true } } : {}),
  }
  /**
   * ⛔ THE `/vi` TWIN'S HEAD (phase-1 families, 2026-11-19 — src/lib/lang-alternates.ts): the canonical follows the
   * language rendered (`/vi/c/<cat>/<district>` for the Vietnamese variant, wherever it was served) with reciprocal
   * hreflang. ⛔ NULL UNDER THE FLOOR (`meta.robots`, the one this head emits), on a slug outside the family pattern
   * and on eno.forum: then the plain canonical, no hreflang, as before.
   */
  const twin = langAlternatesFor(`/c/${data.cat.slug}/${district}`, seg, meta.robots, hostUrl)
  const url = twin?.canonical ?? `${hostUrl}/c/${data.cat.slug}/${district}`
  return {
    ...meta,
    alternates: twin ?? { canonical: url },
    // Mirror the page's own title/description/canonical into OG — without this the
    // page inherits the generic homepage OG tags in link unfurls.
    ...pageShare({ title, description, url }),
  }
}

/** How long the page body waits for the rent index before rendering the plain link instead (D2). */
const RENT_INDEX_WAIT_MS = 10_000

/**
 * THE RENT BLOCK'S DATA, OR NULL FOR THE PLAIN LINK (SEO wave B, D2) — rentals, in HCMC, on the
 * marketplace only (the index is eno.vn's and HCMC's).
 * ⛔ NEVER THROWS, AND A MISS RETRIES IN MINUTES. The snapshot is raced against 10 s; the loader keeps
 * running and fills the shared cache (its single-flight is per bundle). When the snapshot is not
 * known or the race is lost, `rentIndexRetrySoon()` lowers this ISR render's revalidate to 300 s, so
 * the fallback lasts minutes, not the page's day. A district row with no publishable cell simply has
 * no block — that is not a failure, so it keeps the day.
 * The date is the snapshot's, formatted here in Ho Chi Minh City time, so the client block has no clock.
 */
async function rentSnapshot() {
  let timer: ReturnType<typeof setTimeout> | undefined
  const timeout = new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), RENT_INDEX_WAIT_MS) })
  // loadRentIndex() already turns a failed read into `known: false`; the catch is the second belt
  // (review): nothing on this path may turn a rentals page into an error page.
  const lookup: RentIndexLookup | null = await Promise.race([loadRentIndex(), timeout]).catch(() => null)
  clearTimeout(timer)
  if (!lookup || !lookup.known) {
    await rentIndexRetrySoon().catch(() => {})
    return null
  }
  const at = lookup.index.computedAt
  return { index: lookup.index, asOf: { en: formatCalendarDay(at, 'en'), vi: formatCalendarDay(at, 'vi'), iso: at } }
}

async function districtRent(slug: string): Promise<{ cells: RentCell[]; asOf: { en: string; vi: string; iso: string } } | null> {
  const snapshot = await rentSnapshot()
  const row = snapshot?.index.districts.find((d) => d.slug === slug)
  const cells = row ? publishableCells(row) : []
  return snapshot && cells.length > 0 ? { cells, asOf: snapshot.asOf } : null
}

/** The whole city's medians by apartment size, for the city page's description; [] when the snapshot is missing. */
async function cityRentCells(): Promise<RentCell[]> {
  const snapshot = await rentSnapshot()
  return snapshot ? cityBandCells(snapshot.index) : []
}

/** The Ho Chi Minh City page's table (district-rent.tsx CityRent): the whole city, then its districts. */
async function cityRent() {
  const snapshot = await rentSnapshot()
  return snapshot ? { rows: cityRentRows(snapshot.index), asOf: snapshot.asOf } : null
}

export default async function CategoryDistrictPage({ params }: Props) {
  const { lang, seg, district, data, page, lastPage } = await resolve(params)
  const { cat, matched, dealt, listed, total, linked, place, districts, homes, homesLinked, searchPlace, wards, city, cityPage, cityShort, priceBands, building, buildingRents, size, sizes, sizeRents } = data
  const rentals = cat.slug === 'rentals'
  const headline = rentals ? districtRentalsHeadline(homes) : null
  // What the grid lists: homes while there are any (D1), else every rental in scope.
  const listedTotal = homes ? homes.total : total
  // ⚠️ ONLY SIBLINGS AT THE FLOOR (src/lib/index-floor.ts): a chip to a `noindex` page is a followed
  // link to a page we asked Google to drop. The count is the stored-name tally (district-canonical.ts),
  // and the linked page's scope matches every spelling it merges — except one that differs from a
  // curated spelling only in case or diacritics ("Quan 1"), which district-match.ts's exact LIKE
  // misses. So a chip that passes lands on a page that passes unless such rows make the difference.
  const linkable = districts.filter((d) => isIndexableCount(d.count))
  // A size page's district: the crumb over it and the first chip of its row, by the same floor.
  const sizeDistrict = size ? linkable.find((d) => d.slug === size.district) ?? null : null
  // …and the district's pages by bedrooms after it, this one always among them.
  const sizeChips = size && !sizes.includes(size) ? [size, ...sizes] : sizes
  const areaChip = (d: (typeof districts)[number]) => (
    <Badge key={d.slug} size="md" interactive render={<Link href={localizedHref(`/c/${cat.slug}/${d.slug}`, seg)} prefetch={false} />} className={AREA_CHIP}>
      <PlaceName en={d.label.en} vi={d.label.vi} />
      <span className="sr-only"> — <Bilingual en={cat.name} vi={cat.nameVi || cat.name} /></span>
    </Badge>
  )
  const otherDistricts = districts.filter((d) => d.slug !== district && isIndexableCount(d.count)).filter((d) => d !== sizeDistrict).slice(0, SIBLING_DISTRICTS)
  // The explorer scoped to this page — the API resolves a slugified district name the same way this page
  // does (src/lib/district-slug.ts), so leaving here keeps the district — in the page's language (`/vi`
  // twin, A1-LANG). It also carries `homes=1` while the grid lists homes only (D1), which the explorer
  // reads too (explorer-url.ts `homesOnly`), so its filters and map open the same homes.
  const homesQuery: Record<string, string> = homes && !size ? { [HOMES_ONLY_PARAM.key]: HOMES_ONLY_PARAM.value } : {}
  // ⚠️ A CITY PAGE'S EXPLORER LINKS CARRY THE PROVINCE, NEVER `district=<city slug>` (which matches nothing): the vn-units code,
  // the explorer's own URL value (explorer-url.ts), which it sends to the feed as the name this page's scope reads.
  const area: Record<string, string> = cityPage && city ? { province: city.code } : building ? { district: building.district, q: building.label.en }
    : size ? { district: size.district, subcategory: 'apartment-rental', attr_bedrooms: String(size.bedrooms) } : { district }
  // ⛔ A HOMES PAGE'S PHONE HAS ONE CONTROL ROW (owner, 2026-12-23, hub question 60: "yes"), as /c/rentals has: Filters, the prices with
  // homes here, the sort pill, Map, the bedrooms. The "By area" row stays; the count is announced (Show more and the lede print it).
  // A size page has no strip at all: it is not sorted or paged over the feed (rental-size-pages.ts).
  const phoneStrip = !!homes && !size && listedTotal > 1
  const scopedExplorer = localizedHref(`/?${new URLSearchParams({ category: cat.slug, ...area, ...homesQuery }).toString()}`, seg)
  // The rent block (D2): rentals, in HCMC, on the marketplace. Otherwise, or on a miss, the plain link.
  // Started before the title localisation so a cold snapshot read overlaps it (review).
  const rentP = rentals && data.inHcmc && !IS_SERVICES ? districtRent(district) : Promise.resolve(null)
  const hcmcPage = rentals && !!cityPage && city?.slug === HCMC_RENTAL_CITY.slug && !IS_SERVICES
  const cityRentP = hcmcPage && page === 1 ? cityRent() : Promise.resolve(null)
  // The renting guides (src/lib/rental-guide-links.ts, owner 2026-12-21): an HCMC district's own guides first, then the library's.
  // HCMC only — the general guides are HCMC's — on eno.vn and in en|vi (a folder page has no Vietnamese pair to pick).
  const hcmcRentals = rentals && total > 0 && !IS_SERVICES && !liveFolderOf(seg) && (data.inHcmc || !!building || !!size || (!!cityPage && city?.slug === HCMC_RENTAL_CITY.slug))
  const guides = hcmcRentals
    ? rentalGuides(lang, { district: data.inHcmc ? district : building?.district ?? size?.district, handWritten: guidesForCategory(cat.slug, lang, RENTAL_GUIDE_LIMIT) })
    : []
  // The city pages at the floor (cached per request; [] off rentals) — the breadcrumb's city link reads it.
  const cityPagesP = city && !cityPage ? loadRentalCityChips(cat.id, cat.slug) : Promise.resolve([])
  // ⚡ PAYLOAD (speed plan item 8): /vi embeds no titleI18n (vi renders from titleVi); /en only `en` (PAGE_EMBED_LANGS).
  // Page N ≥ 2 (src/lib/category-pages.ts) is the API's own offset (N−1)×DISTRICT_PAGE_SIZE over the same dealt head.
  // Page N ≥ 2 carries its category's tag, so a purge of /c/<category>/<district> reaches it (revalidate-lang.ts).
  if (page > 1) await tagPagedRender(cat.slug)
  const pageRows = page === 1
    ? matched
    : await feedPageAfterHead(dealt, listed, [{ rankScore: 'desc' }, { id: 'desc' }], LISTING_CARD_SELECT, { offset: (page - 1) * DISTRICT_PAGE_SIZE, limit: DISTRICT_PAGE_SIZE }, { teachers: true })
  const listings = await localizeListingTitles(pageRows.map(serializeListingCard), pageTitleLang(seg))
  const [rent, cityPages, cityRents] = await Promise.all([rentP, cityPagesP, cityRentP])
  // A building's or a size's figures are read by this render, so its day is this render's.
  const asOfNow = new Date().toISOString()
  const asOf = { en: formatCalendarDay(asOfNow, 'en'), vi: formatCalendarDay(asOfNow, 'vi'), iso: asOfNow }
  const hostUrl = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
  // All three crumb names follow the page's language, equal to the visible crumbs below (V2; the
  // Vietnamese rendering read Home / Rentals / Quận 1).
  const crumbs = crumbNames(cat, lang)
  // The city between the category and a district — never on the city page itself, and only a city page at the indexing floor (the
  // hub's own city chips, loadRentalCityChips): a crumb to a `noindex` page is a followed link to a page we asked Google to drop.
  const cityCrumb = !cityPage && city && cityPages.some((c) => c.slug === city.slug) ? city : null

  // Rentals › City › District › Place: the levels between the category and this page, each a page at the floor.
  const placeCrumbs = [...(cityCrumb ? [cityCrumb] : []), ...(sizeDistrict ? [sizeDistrict] : [])]

  const jsonLd = {
    '@context': 'https://schema.org',
    '@graph': [
      {
        '@type': 'BreadcrumbList',
        itemListElement: [
          { '@type': 'ListItem', position: 1, name: crumbs.home, item: hostUrl },
          { '@type': 'ListItem', position: 2, name: crumbs.category, item: `${hostUrl}/c/${cat.slug}` },
          // Rentals › City › District (rental-cities.ts): every district page links its city page.
          ...placeCrumbs.map((c, i) => ({ '@type': 'ListItem', position: 3 + i, name: c.label[lang], item: `${hostUrl}/c/${cat.slug}/${c.slug}` })),
          { '@type': 'ListItem', position: 3 + placeCrumbs.length, name: place[lang], item: `${hostUrl}/c/${cat.slug}/${district}` },
        ],
      },
      {
        '@type': 'ItemList',
        itemListElement: listings.slice(0, 20).map((l, i) => ({
          // Positions run on across pages: page 2's first listing is the 25th.
          '@type': 'ListItem', position: (page - 1) * DISTRICT_PAGE_SIZE + i + 1, url: `${hostUrl}/listings/${l.id}`, name: l.title,
        })),
      },
    ],
  }

  return (
    <div className="flex min-h-page flex-col blob-bg">
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd).replace(/</g, '\\u003c') }} />
      <Header />
      {/* `pt-4`, the top of /c, home and the PDP (owner, 2026-10-18: one top padding). This page still had pt-6 (2026-11-06 audit). */}
      <main id="main" tabIndex={-1} className="flex-1 max-w-7xl mx-auto w-full px-3 sm:px-6 lg:px-8 pt-4 pb-12">
        {/* Same Breadcrumb primitive as the sibling category page (was a hand-rolled <nav>) —
            the family's statement header opens identically on every browse surface. */}
        <Breadcrumb className="mb-4">
          <BreadcrumbList>
            <BreadcrumbItem>
              {/* Base UI render prop (never asChild) — keeps the Next.js client-side nav. */}
              {/* The root is SITE_NAME, as on the category page and in this page's JSON-LD (crumbNames) — NAV-10. */}
              <BreadcrumbLink render={<Link href={localizedHref('/', seg)} />} className="hover:text-accent-foreground">{SITE_NAME}</BreadcrumbLink>
            </BreadcrumbItem>
            <BreadcrumbSeparator className="text-line-strong">/</BreadcrumbSeparator>
            <BreadcrumbItem>
              <BreadcrumbLink render={<Link href={localizedHref(`/c/${cat.slug}`, seg)} />} className="hover:text-accent-foreground"><Bilingual en={cat.name} vi={cat.nameVi || cat.name} /></BreadcrumbLink>
            </BreadcrumbItem>
            <BreadcrumbSeparator className="text-line-strong">/</BreadcrumbSeparator>
            {cityCrumb && (
              <>
                {/* A building's or a size's trail with its city is two lines on a phone, so the city shows from sm. */}
                <BreadcrumbItem className={building || size ? 'max-sm:hidden' : undefined}>
                  <BreadcrumbLink render={<Link href={localizedHref(`/c/${cat.slug}/${cityCrumb.slug}`, seg)} />} className="hover:text-accent-foreground"><PlaceName en={cityCrumb.label.en} vi={cityCrumb.label.vi} /></BreadcrumbLink>
                </BreadcrumbItem>
                <BreadcrumbSeparator className={cn('text-line-strong', (building || size) && 'max-sm:hidden')}>/</BreadcrumbSeparator>
              </>
            )}
            {sizeDistrict && (
              <>
                <BreadcrumbItem>
                  <BreadcrumbLink render={<Link href={localizedHref(`/c/${cat.slug}/${sizeDistrict.slug}`, seg)} />} className="hover:text-accent-foreground"><PlaceName en={sizeDistrict.label.en} vi={sizeDistrict.label.vi} /></BreadcrumbLink>
                </BreadcrumbItem>
                <BreadcrumbSeparator className="text-line-strong">/</BreadcrumbSeparator>
              </>
            )}
            <BreadcrumbItem>
              <BreadcrumbPage className="font-medium">{size ? <RentalSizeName bedrooms={size.bedrooms} /> : <PlaceName en={place.en} vi={place.vi} />}</BreadcrumbPage>
            </BreadcrumbItem>
          </BreadcrumbList>
        </Breadcrumb>

        {/* English place names on English pages: "Rentals in District 2", never "Rentals in Quận 2". */}
        {/* 2026-11-06 audit: the /c/* phone step (docs/design-language.md §1) — the title size below sm, as the category's H1.
            It wraps instead of truncating: the place is the point of this page, and "… in Go Vap Dis…" would cut it off. */}
        <h1 className="h-display text-foreground max-sm:[--text-display:var(--text-title)]">
          {/* The rentals H1 names the city the <title> names (", HCMC" / ", TP.HCM", districtMetadata): Seobility crawl 3 found the
              title's "HCMC" nowhere in the text of 43 district pages ("title words not in the body"). */}
          {size ? <RentalSizeHeading bedrooms={size.bedrooms} place={{ en: `${searchPlace.en}, ${HCMC_SHORT.en}`, vi: `${searchPlace.vi}, ${HCMC_SHORT.vi}` }} />
            : headline ? <RentalsDistrictHeading headline={headline} place={data.inHcmc ? { en: `${searchPlace.en}, ${HCMC_SHORT.en}`, vi: `${searchPlace.vi}, ${HCMC_SHORT.vi}` } : cityShort ? { en: `${searchPlace.en}, ${cityShort.en}`, vi: `${searchPlace.vi}, ${cityShort.vi}` } : (cityPage && city?.heading) || searchPlace} /> : <DistrictHeading name={cat.name} nameVi={cat.nameVi} place={cityShort ? { en: `${searchPlace.en}, ${cityShort.en}`, vi: `${searchPlace.vi}, ${cityShort.vi}` } : searchPlace} />}
        </h1>
        {/* Map and bedrooms at the top (rentals-03), scoped to this page. Filters rides the sort strip's end below, as on /c
            (2026-11-06 audit: on a phone Filters, Map and the bedroom chips took two rows over the grid); the row keeps it only
            where there is no strip to carry it (`sortable` is off at one listing). */}
        <DistrictFilterRow categorySlug={cat.slug} area={area} homesOnly={!!homes && !size} lang={lang} filters={!!size || listedTotal <= 1} phoneStrip={phoneStrip} />
        {(otherDistricts.length > 0 || sizeChips.length > 0) && (
          <AreaChipsRow>
            <span className="shrink-0 whitespace-nowrap text-xs font-semibold text-ink-4"><Tr text="By area:" /></span>
            {/* "All" first, as on /c (best-practice gap 2026-11-10): nothing on this row widened back to the whole city, only the
                breadcrumb two lines up. A link — this page is a subset — in the resting look: the place beside it keeps the only
                applied one (two blue chips side by side blurred which is applied, the Map-chip judges). No `homes`: /c is the
                whole city. */}
            <Badge size="md" interactive render={<Link href={localizedHref(`/c/${cat.slug}`, seg)} prefetch={false} />} className={AREA_CHIP}>
              <Tr text="All" />
              {/* "All" names its category for screen readers and crawlers: the same "Tất cả" linked /vi/c/rentals and /vi/c/services
                  (Seobility crawl 7, identical anchor text). Likewise each place below. */}
              <span className="sr-only"> — <Bilingual en={cat.name} vi={cat.nameVi || cat.name} /></span>
            </Badge>
            {/* 2026-11-06 audit: this page's own place leads the row in the applied look. The row named only the other areas,
                so nothing on it said where the reader is. Not a link: it is this page (`aria-current`), as /c's "All" is there. It follows
                "All" since 2026-11-10, still the only applied chip. */}
            {size ? sizeDistrict && areaChip(sizeDistrict) : (
              <Badge size="md" aria-current="page" className={cn('shrink-0 whitespace-nowrap px-3.5 py-1.5 font-semibold', PILL_ON)}>
                <PlaceName en={place.en} vi={place.vi} />
              </Badge>
            )}
            {/* The district's pages by bedrooms (rental-size-pages.ts) follow its chip in this row: no row of their own. */}
            {sizeChips.map((p) => p === size ? (
              <Badge key={p.slug} size="md" aria-current="page" className={cn('shrink-0 whitespace-nowrap px-3.5 py-1.5 font-semibold', PILL_ON)}>
                <RentalSizeName bedrooms={p.bedrooms} />
              </Badge>
            ) : (
              <Badge key={p.slug} size="md" interactive render={<Link href={localizedHref(`/c/${cat.slug}/${p.slug}`, seg)} prefetch={false} />} className={AREA_CHIP}>
                <RentalSizeName bedrooms={p.bedrooms} />
                <span className="sr-only"> — <PlaceName {...rentalsPlaceLabel(p.district, districtLabel(p.district))} /></span>
              </Badge>
            ))}
            {otherDistricts.map(areaChip)}
          </AreaChipsRow>
        )}

        {/* Masthead boundary — on the content box, like the sort strip's own border (C1-HAIRLINE). */}
        <div aria-hidden className="mt-4 border-t border-border sm:mt-5" />

        {/* Tight under the hairline, as on /c ((index)/page.tsx, `mt-2 sm:mt-3`): mt-6 put 24px of nothing over the sort row. */}
        <div className="mt-2 sm:mt-3">
          {/* sr-only h2 — card titles are h3s; without this the outline jumps h1 → h3. */}
          <h2 className="sr-only"><Tr text="Listings" /></h2>
          {/* ⛔ SORT AND LOAD-MORE ARE SCOPED QUERIES. Sorting this page's 48 cards in the browser
              would answer "cheapest in this district" with the cheapest of 48 — and the district is
              carried in `params`, so no interaction can drop it. */}
          <SellerListings
            listings={listings}
            sortable={!size && listedTotal > 1}
            // The strip's Filters as the browse chip, as on /c ((index)/page.tsx; owner, 2026-10-18: the home's sort pill + Filters
            // chip), scoped like the row above it: the district, and homes while the grid is homes only. Drawn only with the strip.
            stripEnd={<CategoryFiltersLink slug={cat.slug} query={{ ...area, ...homesQuery }} className={cn(PILL_BOX, PILL_REST, 'py-0 hover:no-underline')} />}
            phoneOneRow={phoneStrip ? {
              lead: (
                <>
                  <CategoryFiltersLink slug={cat.slug} query={{ ...area, ...homesQuery }} className={cn(PILL_BOX, PILL_REST, 'py-0 hover:no-underline')} glyphClassName="size-4.5" />
                  <RentalPriceLinks query={{ ...area, ...homesQuery }} bands={priceBands} />
                </>
              ),
              chips: <DistrictStripChips area={area} lang={lang} />,
            } : undefined}
            // Pinned under the header, as on /c (UI climb 2026-11-09).
            pinStrip
            // ⛔ None on a size page: no feed request says its scope (rental-size-pages.ts), so its next homes are a link, below.
            serverScope={size ? undefined : {
              params: {
                category: cat.slug,
                // A city page pages over the province its scope reads (`provinceWhere(city.province)`, the feed's `?province=`).
                ...(cityPage && city ? { province: city.province } : building ? { building: building.key } : { district }),
                ...(rentals ? { [PLACES_KIND_PARAM.key]: PLACES_KIND_PARAM.value } : {}),
                // The same homes-only scope as `listed` in load() (D1): page 2 is homes too.
                ...(homes ? { [HOMES_ONLY_PARAM.key]: HOMES_ONLY_PARAM.value } : {}),
              },
              total: listedTotal, pageSize: DISTRICT_PAGE_SIZE,
              // Page N's rows start at the API's offset, and Show more links the next page (src/lib/category-pages.ts) at this
              // place's own address in the page's language.
              paging: { page, base: localizedHref(`/c/${cat.slug}/${district}`, seg) },
            }}
          />
          {size && lastPage > 1 && (
            <div className="flex justify-center gap-3 pt-6">
              {([[page - 1, 'Previous page'], [page + 1, 'Next page']] as const).filter(([n]) => n >= 1 && n <= lastPage).map(([n, text]) => (
                <Button key={text} asChild variant="outline" size="none" className="rounded-xl border-line-strong min-h-10 px-5 text-sm font-bold hover:bg-muted hover:text-foreground">
                  <Link href={categoryPageHref(localizedHref(`/c/${cat.slug}/${district}`, seg), n)} prefetch={false}><Tr text={text} /></Link>
                </Button>
              ))}
            </div>
          )}
        </div>
        {homes && <OtherRentalsLink n={homes.offices} href={localizedHref(`/?${new URLSearchParams({ category: 'rentals', ...area, subcategory: 'office-rental' }).toString()}`, seg)} />}

        {/* The goods come first, as on /c (owner, 2026-10-18): the lede and the rent figures render after the grid, in the DOM too, so the first photo
            is no longer 1,000px down a phone and the tab order follows what is painted. Both stay in the first HTML for crawlers. */}
        <div className="mt-8 sm:mt-10">
        {/* Measured lede — 65ch, same as the category page. */}
        <p className="max-w-prose text-base leading-relaxed text-body">
          {/* ⚠️ THE SCOPE'S TRUE COUNT, NOT THE PAGE'S. This read `listings.length` — the survivors of
              a 600-row window — and announced them as the district's inventory. */}
          {size ? <RentalSizeLede bedrooms={size.bedrooms} place={searchPlace} total={total} linked={linked} /> : <DistrictLede
            total={total} name={cat.name} nameVi={cat.nameVi} categorySlug={cat.slug} place={searchPlace} linked={linked}
            homes={homes} homesLinked={homesLinked} slug={district}
            linkable={linkable.map((d) => d.slug)}
          />}
          {/* Long enough to count as a paragraph (owner, 2026-11-26 — grid-about.tsx); teacher profiles are not listings. The
              page's own wards when it has three, so its words are its own (district-wards.ts), else the general sentence. */}
          {cat.slug !== TEACHERS_CATEGORY_SLUG && total > 0 && <>{' '}{wards.length >= 3 ? <GridWards wards={wards} /> : <GridLedeTail />}</>}
        </p>
        {/* Only for an HCMC district: the index covers Ho Chi Minh City and nothing else. The block when
            the snapshot has a figure for this district; the plain link otherwise (and on eno.forum,
            where RentIndexLink renders nothing). */}
        {rentals && data.inHcmc && (rent ? <DistrictRent place={place} slug={district} cells={rent.cells} asOf={rent.asOf} /> : <RentIndexLink />)}
        {building && buildingRents.length > 0 && <DistrictRent place={place} slug={district} cells={buildingRents} asOf={asOf} />}
        {size && sizeRents && <RentalSizeBudgets bedrooms={size.bedrooms} place={searchPlace} rents={sizeRents} asOf={asOf} />}
        {/* The HCMC city page: the index by district (the index is HCMC's), its link when the snapshot is missing. */}
        {hcmcPage && (cityRents && cityRents.rows.length > 1 ? <CityRent place={place} rows={cityRents.rows} asOf={cityRents.asOf} seg={seg} /> : <RentIndexLink />)}
        {cat.slug !== TEACHERS_CATEGORY_SLUG && total > 0 && <>
          <GridDealsNote className="mt-3 max-w-prose text-sm leading-relaxed text-body" />
          <ReportNote className="mt-2 max-w-prose text-sm leading-relaxed text-body" />
        </>}
        </div>
        <CategoryGuides guides={guides} />
        <div className="mt-8 flex flex-wrap gap-3">
          <Button asChild variant="outline" size="none" className="border-line-strong font-bold hover:bg-muted hover:text-foreground">
            <Link href={localizedHref(`/c/${cat.slug}`, seg)} className="min-h-10 px-5 text-sm">
              ← <Tr text="All" /> <Bilingual en={cat.name} vi={cat.nameVi || cat.name} />
            </Link>
          </Button>
          {/* A secondary pair with "← All …" (2026-11-06 audit, /c's twin): the sort strip carries the same Filters. */}
          <Button asChild variant="outline" size="none" className="gap-1.5 border-line-strong font-bold hover:bg-muted hover:text-foreground">
            {/* ⛔ THE DISTRICT USED TO BE DROPPED HERE. This linked to `/?category=<slug>` and the
                reader landed in the whole category, one click after choosing a district. */}
            <Link href={scopedExplorer} rel="nofollow" prefetch={false} className="min-h-10 px-5">
              {/* The strip's Filters, in words and glyph: the same door, scoped the same way (2026-11-06 audit; /c's twin). */}
              <SlidersHorizontal className="h-4 w-4" aria-hidden /> <Bilingual en="Filters" vi="Bộ lọc" />
            </Link>
          </Button>
        </div>
        <ViTwinLink path={`/c/${cat.slug}/${district}`} lang={lang} name={`${cat.nameVi || cat.name}, ${searchPlace.vi}`} />
      </main>
      <Footer />
    </div>
  )
}
