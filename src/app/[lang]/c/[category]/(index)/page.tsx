import { IS_SERVICES, SITE_NAME } from '@/lib/edition'
import { folderHead, folderMetadata, pageTitleLang } from '@/lib/folder-metadata'
import { folderPath, hasFolderTwin, liveFolderOf } from '@/lib/lang-pinned'
import { folderText } from '@/lib/i18n/folder-copy'
import { primeFolderCopy } from '@/lib/i18n/folder-copy.server'
import { scopedListingWhere } from '@/lib/edition-scope'
import { paidJobIds, paidJobsFirstHead } from '@/lib/job-pay-first'
import { JOBS_CATEGORY_SLUG } from '@/lib/job-pay-param'
import { TeacherCoverLink } from '@/components/marketplace/category-lede'
import { PLACES_KIND_PARAM, RENTAL_PLACES } from '@/lib/rental-places'
import { HOME_RENTAL_SUBCATS, HOMES_ONLY_PARAM } from '@/lib/rental-homes'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
// `{ teachers: true }` on every read here: each one is pinned to ONE categoryId, so the default
// teacher exclusion (scopedListingWhere) can only ever empty /c/teachers — it hides nothing elsewhere.
import { loadCategory } from '../load-category'
import { loadDistrictChips, loadRentalCityChips, loadJobCities, loadJobLogos, loadLinkedCount, loadRentalsFacts, loadRentalsHeadline, loadTeacherLinks, loadTeachingJobsCount, TEACHING_JOBS } from '../category-data'
import { AreaChipsRow } from './area-chips-row'
import { CategoryMapChip } from './category-map-chip'
import { StripLead, TeacherChoiceLinks, StripRule } from '@/components/marketplace/strip-lead'
import { byAreaChips, categoryMetadata, withCategoryFacts, categoryLead, crumbNames, linkedTier, pageLang, rentalsMetadata } from '../category-copy'
import { CategoryGuides, OtherRentalsLink, PlaceName, RentalsDistricts, RentalsPhoneHeading } from '../category-text'
import { CategoryFiltersLink } from '../category-filters-link'
import { RentalPriceLinks } from '@/components/marketplace/rental-price-chips'
import { JobCityChips } from '../job-city-chips'
import { PostJobLink, TeacherProfileLink, TeachGuideLink, TeachingJobsLink } from '../teaching-links'
import { MoreTeachers, TEACHER_LINKS_MAX, teachersPastGrid } from '../teacher-links'
import { OfferServiceLink } from '../services-links'
import { categoryEntryLabel } from '@/lib/category-entry-label'
import { leadFirst } from '@/lib/category-lead'
import { CategoryLedeBlock } from './category-lede-block'
import { LEDE_PLACEMENT, ledePlacementFor } from './lede-placement'
import { isGoodsCategory } from '@/lib/goods-surface'
import { subcatTabs } from '@/lib/subcat-tabs'
import { modelPagesWhere } from '@/lib/model-pages'
import { logError } from '@/lib/log'
import { ModelPriceLinks } from '@/app/[lang]/brands/model-price-links'
import { categoryGuidesHub, guidesForCategory } from '@/lib/category-guides'
import { RENTAL_GUIDE_LIMIT, rentalGuides } from '@/lib/rental-guide-links'
import { MIN_CATEGORY_LISTINGS } from '@/lib/index-floor'
import { UNLINKED_CATEGORIES, isRetiredNavCategory } from '@/lib/retired-categories'
import { staleBelowFloor } from '@/lib/stale-noindex'
import { db } from '@/lib/db'
import { diverseFeedWindow, feedPageAfterHead } from '@/lib/feed-window'
import { CATEGORY_PAGE_SIZE, categoryPageHref, categoryPageNumber, lastCategoryPage, pagedCategoryHead } from '@/lib/category-pages'
import { pastLastPage, tagPagedRender } from '@/lib/category-pages-server'
import { diversifyBySeller, sharedSeatsFor } from '@/lib/feed-diversity'
import { serializeListingCard, LISTING_CARD_SELECT } from '@/lib/serialize'
import { localizeListingTitles } from '@/lib/translate'
import { notFound } from 'next/navigation'
import type { Metadata } from 'next'
import { pageShare } from '@/lib/site-identity'
import { localizedHref } from '@/lib/lang-pinned'
import { RentalsFaq } from '@/components/marketplace/rentals-faq'
import { folderIndexing, langAlternatesFor } from '@/lib/lang-alternates'
import { teacherSurfaceHref } from '@/lib/teachers/host'
import Link from 'next/link'
import { Fragment } from 'react'
import { SlidersHorizontal } from '@/components/ui/icons'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { EmptyState } from '@/components/ui/empty-state'
import { Mascot } from '@/components/marketplace/mascot'
import { PILL_BOX, PILL_ON, PILL_REST } from '@/components/ui/chip-style'
import { cn } from '@/lib/utils'
import { SellerListings } from '@/components/marketplace/seller-listings'
import { MAP_FLOAT } from '@/components/marketplace/map-float'
import { SellerListingsPhoneRows } from '@/components/marketplace/seller-listings-phone-rows'
import { HeadingCount, HeadingCountProvider } from '@/components/marketplace/heading-count'
import { Bilingual } from '@/components/marketplace/bilingual'
import { Tr } from '@/context/language-context'

export const revalidate = 21600 // 6h — client fetches live listings; ISR HTML is first-paint+SEO only

/** `page`: only on the `~p/[page]` route (src/lib/category-pages.ts — the proxy's `?page=N`, N ≥ 2), absent on page 1. */
/** Price pages linked under a goods category: two rows of the list's widest grid. The heading links the hub, which has them all. */
const CATEGORY_PRICE_LINKS = 8

type Props = { params: Promise<{ lang: string; category: string; page?: string }> }

/** "By area" chips on the category page — every canonical place at the indexing floor, busiest first. */
const DISTRICT_CHIPS = 80

/**
 * The "Other categories" chips — the browse chip (ui/chip-style PILL_*; owner, 2026-10-18: one chip style): 36px,
 * tinted, a 44px hit area (rows are `gap-2` apart, so two rows' hit areas meet and never overlap). Badge's own
 * `interactive` hover (the brand tint) and press stay.
 */
const OTHER_CATEGORY_CHIP = cn(PILL_BOX, PILL_REST, 'py-1.5 hover:bg-accent hover:text-accent-foreground')

/**
 * /c/rentals' Map and district chips in the phone's one control row (batch 93, decision 5): the browse chip above with the
 * strip's own Filters look — `py-0` on the 36px `min-h-9` box, the glyph's `gap-1.5` — so the row reads as one kind of
 * control. Its hover only exists where these are hidden (from sm the "By area" row shows instead).
 */
const STRIP_CHIP = cn(PILL_BOX, PILL_REST, 'gap-1.5 py-0 hover:bg-accent hover:text-accent-foreground')
/** A place chip in the strip: `relative` holds its sr-only category inside the scroller (a 1px box left to an outer ancestor
 *  would widen the page on a phone). Not on the Map chip, whose float positions it. */
const STRIP_PLACE_CHIP = cn(STRIP_CHIP, 'relative')
/**
 * ⛔ …AND THE MAP CHIP FLOATS ONCE THE HEAD IS GONE (owner-approved 2026-11-15 (build 8), cook r08 rentals — map-float.ts): the
 * strip chip in the head, and past the list header the ink pill bottom centre over the tab bar, riding it. The same link.
 */
const STRIP_MAP_CHIP = cn(STRIP_CHIP, MAP_FLOAT)

/**
 * ⛔ THIS PAGE LIVES IN THE `(index)` ROUTE GROUP SO THAT A LOADING BOUNDARY NEVER WRAPS `[district]` (its
 * `loading.tsx` lived here until UX3 FAST-8 removed it — below). A `loading.tsx` wraps its own segment's
 * page AND every child segment in a Suspense boundary; at `c/[category]/loading.tsx` it sat above
 * `/c/<cat>/<district>`, so every `notFound()` there went out as 200 + noindex (live 2026-09-27:
 * /c/rentals/thao-dien, /tay-ho, /phu-my-hung, /district-2, /thanh-pho-thu-duc) and a 308 could never
 * have been a 308. The group changes no URL; `[district]` renders with no boundary above it, so its 404
 * and 308 set the real status (guarded by district-status-contract.test.ts).
 *
 * ⛔ NO LOADING BOUNDARY SINCE UX3 FAST-8 (2026-10-05): what this page returns — the JSON-LD, the chips, the grid,
 * the "More teachers" list and the links under them (and the lede, only if `LEDE_PLACEMENT` says 'page') — renders
 * inline in the first HTML, where a crawler reads it, instead of in a `<div hidden id="S:0">` boundary.
 * crawler-visible-html-contract.test.ts holds the rule, the measurements and the history. The Header, `<main>`,
 * breadcrumb, H1 and Footer stay in `(index)/layout.tsx` (SEO wave B, H1b), and this page returns a fragment inside
 * that `<main>`. No `<Suspense>` here either (contract test).
 * ⚠️ THE GROUP IS IN THIS PAGE'S CACHE TAG (`_N_T_/[lang]/c/[category]/(index)/page`). Nothing purges
 * it by pattern today; if something ever does, purge `'/c/[category]', 'layout'` — see the (pdp) note
 * in listings/[id]/(pdp)/layout.tsx for the same trap.
 */

// Render on-demand (ISR), not at build — see the district page for why. Pages
// cache via `revalidate` after first request and are listed in the sitemap.
export async function generateStaticParams() {
  return []
}

/**
 * The category and how many live listings it actually has.
 *
 * `cache()` dedupes this between generateMetadata and the page render within one request — the
 * same idiom the sibling district page uses and for the same reason. Without it, adding the count
 * to the metadata would mean a second COUNT per render purely to decide a robots tag.
 */
// The loader moved to ../load-category so `../layout.tsx` shares the same cache() memo — see there.

/** In a live language folder (`/ko/…`) the head is in that language (src/lib/folder-metadata.ts); en|vi exactly as before. */
export async function generateMetadata(props: Parameters<typeof baseMetadata>[0]): Promise<Metadata> {
  const { lang, category, page: rawPage } = await props.params
  // Before anything renders, as in the page body: a page the proxy never produces, or past the last, is a 404.
  const page = categoryPageNumber(rawPage)
  if (page === null) notFound()
  const md = await folderMetadata(lang, await baseMetadata(props))
  // The English head counts its stock in the sentence, which no stored translation can match: a folder says it without the counts.
  const loaded = await loadCategory(category)
  if (!loaded) notFound()
  const head = liveFolderOf(lang) ? await folderHead(lang, md, loaded.cat.slug === 'rentals' || loaded.cat.slug === 'vehicles' ? loaded.cat.slug : 'category', { name: loaded.cat.name }) : md
  const lastPage = lastCategoryPage(await gridTotal(loaded.cat, loaded.live))
  // Past the last page: a 404 kept a minute, not this page's 6 h (category-pages-server.ts).
  if (page > lastPage) await pastLastPage()
  // rel=prev/next on every page; from page 2 the canonical, hreflang and og:url are the page's own (src/lib/category-pages.ts).
  // Last: a folder Google may not index is `noindex, follow` with no hreflang (src/lib/lang-alternates.ts folderIndexing).
  return folderIndexing(lang, pagedCategoryHead(head, page, lastPage, pageLang(lang)))
}

/**
 * THE GRID'S SCOPE TOTAL — what `serverScope.total` hands the grid below, so the last page here is the last page Show more reaches:
 * the homes while any is live on /c/rentals (D1b), else its places, else the whole category. The same cached reads as the page body.
 */
async function gridTotal(cat: { id: string; slug: string }, live: number): Promise<number> {
  const facts = cat.slug === 'rentals' && live > 0 ? await loadRentalsFacts(cat.id, live) : null
  return facts?.homes && facts.homes.total > 0 ? facts.homes.total : facts?.total ?? live
}

/** A folder page's guide cards: the name and line in its language, at the guide's folder address where it has one. */
function folderGuides(guides: ReturnType<typeof guidesForCategory>, lang: string): ReturnType<typeof guidesForCategory> {
  const folder = liveFolderOf(lang)
  if (!folder) return guides
  return guides.filter((g) => g.lang === 'en').map((g) => {
    const label = folderText(g.label, folder)
    // The card's language is the one its words are in: a title with no translation stays an English card.
    return { ...g, href: hasFolderTwin(g.href, folder) ? folderPath(folder, g.href) : g.href, label, blurb: folderText(g.blurb, folder), lang: label === g.label ? g.lang : folder }
  })
}

async function baseMetadata({ params }: Props): Promise<Metadata> {
  const { lang, category } = await params
  const loaded = await loadCategory(category)
  // ⚠️ THIS notFound() DOES NOT MAKE THE 404 BY ITSELF — trust the code and the test, not the prose;
  // this comment has been wrong in both directions before. The trigger for the old soft-404 was this
  // segment's `loading.tsx`, not Next 15.2+ metadata streaming (moving the file out and rebuilding
  // gave a 404; putting it back gave 200): a loading boundary makes Next flush the shell, status
  // included, before this is reached. The 404 is made above the boundary, by `../layout.tsx`'s guard
  // and, second, by `(index)/layout.tsx` (App Router nests layout → loading → page). This copy stays
  // as defence in depth.
  if (!loaded) notFound()
  const { cat, live } = loaded
  const hostUrl = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
  /**
   * ⛔ RENTALS SAYS WHAT ITS STOCK IS, FROM THE STOCK. It was "Rentals in Vietnam — Trusted listings"
   * over 25,502 rentals that were all in Ho Chi Minh City and all linked from other portals — no
   * page answered "apartments for rent in Ho Chi Minh City" (~720 searches/month) while this one
   * held the inventory for it. category-copy.ts words it from live counts; every other category
   * keeps the generic copy (categoryMetadata) — its trust sentence only while nothing is linked.
   * Both follow the page's language (SEO wave B, V2; CS-3): a Vietnamese reader got the English title.
   */
  // ⚠️ THE TITLE NAMES THE CACHED VARIANT THE H1 PRINTS (`(index)/layout.tsx`), so the two cannot
  // disagree; the description is built from this render's live counts. No variant = no live rental
  // when the cache was filled: then the H1 and the title both keep the generic wording.
  const headline = cat.slug === 'rentals' ? await loadRentalsHeadline(cat.id) : null
  const facts = headline ? await loadRentalsFacts(cat.id, live) : null
  const rentals = headline && facts ? rentalsMetadata(facts, pageLang(lang), SITE_NAME, headline) : null
  // Every other category keeps its old wording only while none of its stock is linked (category-copy.ts). `live` goes in
  // for /c/teachers, whose description says what profiles show only while one is live, as its lede does.
  const { title, description: plainDescription } = rentals ?? categoryMetadata(cat, live > 0 ? linkedTier(await loadLinkedCount(cat.id), live) : 'none', SITE_NAME, pageLang(lang), live)
  // The count and the kinds the page shows, inside 160 characters (Bing, 2026-11-20 — category-copy.ts withCategoryFacts).
  const description = rentals ? plainDescription : withCategoryFacts(plainDescription, categoryLead(cat, pageLang(lang)), cat, live, pageLang(lang))
  // Empty, and empty for the whole window (src/lib/stale-noindex.ts). Queries only when `live` is 0.
  const emptyForTheWindow = await staleBelowFloor({ where: { categoryId: cat.id }, live, floor: MIN_CATEGORY_LISTINGS, teachers: cat.slug === TEACHERS_CATEGORY_SLUG })
  const meta: Metadata = {
    title,
    description,
    // ⚠️ AN EMPTY CATEGORY DE-INDEXES ITSELF. Eight of the fifteen categories currently hold zero
    // live listings, and such a page is ~40 unique words wrapped around "No listings here yet" —
    // thin content, repeated eight times, on a domain with nothing else to show. `follow: true` is
    // deliberate: the page still carries real internal links to sibling categories, and we want
    // those crawled. It lifts ITSELF the moment somebody posts, with no list to maintain, which is
    // why this is computed rather than hard-coded — a hard-coded list would go stale silently and
    // keep suppressing a category that had filled up.
    // ⛔ BUT ONLY ONCE IT HAS BEEN EMPTY FOR 14 DAYS (SEO wave B, I1b; decision I-g). It used to be
    // `live === 0`: Google crawled these while they were empty and kept the tag for weeks after
    // they filled — /c/vehicles, /c/baby-kids, /c/hobbies-sports, /c/pets and /c/food-drink (URL
    // Inspection, 2026-09-28), as /c/rentals before them. Inside the window an empty category stays indexable
    // and is simply out of the sitemap (pages.xml submits only categories with a live listing).
    // ⛔ AND A RETIRED SHELF, WHATEVER ITS COUNT (second-hand focus, owner 2026-10-03 — src/lib/retired-categories.ts):
    // pets, books-stationery and hobbies-sports stay reachable by URL but leave navigation, the sitemap
    // (pages.xml reads the same isRetiredNavCategory) and the index. Vehicles never renders here: it 308s.
    ...(emptyForTheWindow || isRetiredNavCategory(cat.slug) ? { robots: { index: false, follow: true } } : {}),
  }
  /**
   * ⛔ THE `/vi` TWIN'S HEAD (src/lib/lang-alternates.ts): the pilot `/c/furniture-appliances` (SEO wave B, V3b — its
   * plain URL English for everyone) and, since phase 1 (2026-11-19), every category, whose plain URL negotiates. The
   * canonical follows the language rendered (`/vi/c/<slug>` for the Vietnamese variant, wherever it was served), with
   * reciprocal hreflang (V-g) and a share card whose og:url is that canonical. ⛔ NULL ON A NOINDEX CATEGORY (empty for
   * the window, retired shelf — `meta.robots`, the one this head emits) and on eno.forum: then the head is exactly V2's,
   * the plain canonical and no hreflang.
   */
  const twin = langAlternatesFor(`/c/${cat.slug}`, lang, meta.robots, hostUrl)
  const url = twin?.canonical ?? `${hostUrl}/c/${cat.slug}`
  return {
    ...meta,
    alternates: twin ?? { canonical: url },
    // Mirror the page's own title/description/canonical into OG — without this the
    // page inherits the generic homepage OG tags in link unfurls.
    ...pageShare({ title, description, url }),
  }
}

export default async function CategoryPage({ params }: Props) {
  const { lang, category, page: rawPage } = await params
  // `?page=N` (src/lib/category-pages.ts): 1 on this route, N on `~p/[page]`, which renders this same component.
  const page = categoryPageNumber(rawPage)
  if (page === null) notFound()
  // Before any folderText() below (folder-copy.ts): generateMetadata primes it too, but nothing orders that before this body.
  await primeFolderCopy(lang)
  // Same cached loader generateMetadata used, so within this request the category lookup and the
  // live count are each done once — `total` below IS the number the robots decision was made on,
  // which is what stops the page claiming a count its own indexing directive disagrees with.
  const loaded = await loadCategory(category)
  if (!loaded) notFound()
  const { cat, live: total } = loaded

  // Cap the landing to a page of listings (was unbounded — fetched the entire
  // category each ISR render). Independent queries run in parallel; the
  // districts come from a light separate aggregate so the "by area" chips
  // still reflect the whole category.
  // 24 server-rendered cards, not 48 (owner, 2026-11-26: "Trims + 24 cards" — Seobility flags a page over ~500 KB of HTML and a card costs 8–18 KB; the rest load as the reader scrolls).
  const PAGE_SIZE = CATEGORY_PAGE_SIZE
  /**
   * ⛔ THE FIRST PAGE IS /api/listings AT offset 0, NOT A PLAIN RANK ORDER. Sort and Show-more are
   * scoped API queries now (`serverScope` below), and under DEFAULT_FEED_SORT the API serves
   * `diverseFeedWindow` + `diversifyBySeller` (route.ts) — so a plain `rankScore` page 1 made the first
   * Show-more continue a DIFFERENT sequence: rows repeated (deduped away) and rows never appeared. The
   * same window, the same seat rule (`sharedSeatsFor`, as the API reads it for `?category=` alone) and
   * the same reorder-then-slice as seller-storefront.tsx and the home page.
   */
  const sharedSeats = sharedSeatsFor(null, cat.slug)
  /**
   * ⚠️ THE SAME PREDICATE AS load-category.ts AND category-data.ts (verified, active, this category),
   * each scoped on its own rather than one mutated `where` spread with extra keys — spreading an
   * exclusion fragment beside other keys is the collision trap edition-scope.ts exists to prevent.
   */
  const base = { categoryId: cat.id, verified: true, status: 'active' as const }
  /**
   * ⛔ /c/rentals SHOWS PLACES, NOT VEHICLE HIRE (src/lib/rental-places.ts). Its H1 answers "apartments
   * for rent in …" and its lede counts places; ~6,400 imported cars and motorbikes share the category
   * (scripts/import-vehicle-rentals.ts) and would otherwise fill its first 48 cards. The lede links
   * them into the explorer's car / motorbike views instead. The strip's Filters link and "Refine in
   * full search" carry `homes=1` while the preview is homes only (A1-LANG, below), and the explorer
   * reads it (explorer-url.ts `homesOnly`, 2026-12-14), so they open the same homes there. Sort and Show-more stay on this page since
   * C1-DEADEND, so they page over PLACES too (`kind=places` in `serverScope` below — one scope).
   * ONLY WHILE A PLACE IS LIVE — with none, the facts are null, the page keeps the generic copy and
   * shows whatever rentals exist, never an empty grid.
   * Wrapped in AND, never spread beside the scoped keys (edition-scope.ts's collision trap).
   */
  const rentalsFacts = cat.slug === 'rentals' && total > 0 ? await loadRentalsFacts(cat.id, total) : null
  /**
   * ⛔ AND WHILE ANY HOME IS LIVE, THE PREVIEW IS HOMES (SEO wave B, D1b; decision D-e). Its first
   * "relevance" cards were offices (peer finding 2b), under an H1 for people looking for somewhere to
   * live. The ItemList reads the same rows; Show-more sends `homes=1`; the strip's total is the homes
   * count, the same number the description and the lede lead with. Offices move to the nofollow
   * "Also here" link below the grid. Composed through AND, like RENTAL_PLACES.
   */
  const homes = rentalsFacts?.homes && rentalsFacts.homes.total > 0 ? rentalsFacts.homes : null
  // A page past the grid's last (`serverScope.total` below; gridTotal() for the head) is a 404, before any listing read — kept a
  // minute, not 6 h, so a next link made when stock grows never lands on it (category-pages-server.ts).
  const lastPage = lastCategoryPage(homes?.total ?? rentalsFacts?.total ?? total)
  if (page > lastPage) await pastLastPage()
  // Page N ≥ 2 carries this category's tag, so a purge of /c/<category> reaches it (revalidate-lang.ts) and no other category's.
  if (page > 1) await tagPagedRender(cat.slug)
  const scopedWhere = await scopedListingWhere(
    homes ? { AND: [base, RENTAL_PLACES, { subcategorySlug: { in: [...HOME_RENTAL_SUBCATS] } }] }
    : rentalsFacts ? { AND: [base, RENTAL_PLACES] } : base, { teachers: true })
  // Goods only: live listings per subcategory in the grid's own scope, for the strip's subcategory tabs (owner, 2026-12-21,
  // hub question 47; src/lib/subcat-tabs.ts picks them). A failed read costs the tabs, never the category.
  const subcatCounts: Promise<Record<string, number>> = isGoodsCategory(cat.slug)
    ? db.listing.groupBy({ by: ['subcategorySlug'], where: scopedWhere, _count: { _all: true } })
        .then((rows) => Object.fromEntries(rows.flatMap((r) => (r.subcategorySlug ? [[r.subcategorySlug, r._count._all]] : []))))
        .catch((e) => { logError(e, { op: 'category.subcatTabs' }); return {} })
    : Promise.resolve({})
  const [raw, otherCatRows, chips, rentals, jobCities, teachingJobs, teacherRows, headline, cityChips, pricePages, subcatCountRows] = await Promise.all([
    // Card projection: this page only renders <ListingCard> slots — the full row (description,
    // attributes, searchText, whole Seller) tripled the ISR payload. The order is buildFeedOrderBy('newest').
    // `teachers: true` again inside the window, which re-applies the scope: without it /c/teachers was empty.
    // ⛔ `fresh` on /c/teachers (2026-10-15, feed-window.ts WindowOptions.fresh): the window memo is process-local and
    // no purge clears it, so a regeneration right after a teacher purge (an identity decision, a hide) re-baked the old
    // rows into this page's 6h ISR HTML. Every other category keeps the memo.
    // /c/jobs: the jobs that state their pay first, the API's own head (hub question 80, job-pay-first.ts).
    cat.slug === JOBS_CATEGORY_SLUG ? paidJobsFirstHead(scopedWhere, [{ rankScore: 'desc' }, { id: 'desc' }], LISTING_CARD_SELECT, { sharedSeats, teachers: true })
    : diverseFeedWindow(scopedWhere, [{ rankScore: 'desc' }, { id: 'desc' }], LISTING_CARD_SELECT, { sharedSeats, teachers: true, fresh: cat.slug === TEACHERS_CATEGORY_SLUG }),
    // ⛔ Not the shelves no browse surface links (src/lib/retired-categories.ts — the footer reads the same
    // set): the retired and the empty ones are noindex dead ends.
    db.category.findMany({ where: { NOT: { id: cat.id }, slug: { notIn: [...UNLINKED_CATEGORIES] } }, orderBy: { name: 'asc' } }),
    // ⚠️ CANONICAL CHIPS (category-data.ts): one per place, linking the one URL that place has — the
    // stored spellings (`quan-2`, `huyen-cu-chi`) now 308 there instead of standing beside it — and
    // only places at the indexing floor (SEO wave B, I1), so no chip links a `noindex` page.
    // ⚠️ PLACES-ONLY ON RENTALS ALWAYS, not only while the grid is: /c/rentals/<district> counts places
    // whatever this page shows, so a chip tallied over vehicle hire (the no-place fallback) would link
    // a 404. Same arguments as loadRentalsFacts' call, so the two share one cache() entry.
    loadDistrictChips(cat.id, cat.slug === 'rentals'),
    // The same cached call generateMetadata and the lede make — one set of counts per render. The
    // page reads only `top` from it (RentalsDistricts); the linked count is the lede's alone.
    rentalsFacts,
    // /c/jobs only: its "By city" row (rentals-11) — jobs carry a province, never a district.
    cat.slug === 'jobs' && total > 0 ? loadJobCities(cat.id) : Promise.resolve([]),
    // /c/teachers only: the live count on its "Jobs › Teaching (N)" link (nav audit N8, teaching-links.tsx).
    cat.slug === TEACHERS_CATEGORY_SLUG ? loadTeachingJobsCount() : Promise.resolve(0),
    // /c/teachers only: every live profile as a link target, for the "More teachers" list under the grid (SEO plan
    // §3(a) item 12, teacher-links.tsx) — the grid's PAGE_SIZE more than the list may show, so taking the grid's own
    // cards out still leaves TEACHER_LINKS_MAX. Beside the window, so the ISR render waits for no extra round trip.
    // ⛔ THE WINDOW'S OWN `scopedWhere`, one source of truth: whatever narrows the grid's set narrows the list with it.
    cat.slug === TEACHERS_CATEGORY_SLUG ? loadTeacherLinks(scopedWhere, PAGE_SIZE + TEACHER_LINKS_MAX) : Promise.resolve([]),
    // /c/rentals only: the headline variant its phone heading line paints (batch 93, below) — the same cached value the layout's
    // H1 and generateMetadata's <title> read (category-data.ts loadRentalsHeadline), so the three cannot disagree.
    cat.slug === 'rentals' ? loadRentalsHeadline(cat.id) : null,
    // /c/rentals only: the city pages (rental-cities.ts), leading the "By area" row and the phone strip.
    loadRentalCityChips(cat.id, cat.slug),
    // Goods only: the price pages of this category's models (A08, 2026-12-15 — /gia had no link from any category). English and
    // Vietnamese only, as the pages are; a failed read costs the links, never the category.
    page === 1 && isGoodsCategory(cat.slug) && !liveFolderOf(lang)
      ? modelPagesWhere((p) => p.categorySlug === cat.slug, CATEGORY_PRICE_LINKS).catch((e) => { logError(e, { op: 'category.modelPages' }); return [] })
      : Promise.resolve([]),
    subcatCounts,
  ])
  // Each "Other categories" chip is a way IN, so it wears the entry label — "Find a teacher", not
  // "Teachers" (nav audit N8, category-entry-label.ts). Only the label: slug and href are the category's.
  // ⛔ The owner's lead order first (2026-10-10, category-lead.ts), the rest A→Z as the query returns them.
  // The page's own category is not a chip, so on /c/rentals Find a teacher is the third chip, not the fourth.
  const otherCats = leadFirst(otherCatRows).map((c) => ({ ...c, ...categoryEntryLabel(c) }))
  // Reorder THEN slice (the window's fallback paths hand back a plain top-N nobody interleaved).
  // ⚡ PAYLOAD (speed plan item 8): /vi embeds no titleI18n (vi renders from titleVi); /en embeds only `en`
  // (translate.ts PAGE_EMBED_LANGS, owner 2026-11-25); MT readers translate client-side. Same as the home + district feeds.
  // Page N ≥ 2 (src/lib/category-pages.ts) is the API's own offset (N−1)×PAGE_SIZE over the same dealt head (feedPageAfterHead).
  const head = cat.slug === JOBS_CATEGORY_SLUG ? raw : diversifyBySeller(raw, { sharedSeats })
  const pageRows = page === 1
    ? head.slice(0, PAGE_SIZE)
    : await feedPageAfterHead(head, scopedWhere, [{ rankScore: 'desc' }, { id: 'desc' }], LISTING_CARD_SELECT, { offset: (page - 1) * PAGE_SIZE, limit: PAGE_SIZE }, { teachers: true })
  const listings = await localizeListingTitles(pageRows.map(serializeListingCard), pageTitleLang(lang))
  /**
   * ⛔ /c/teachers: EVERY LIVE PROFILE THE GRID DOES NOT SHOW, AS A PLAIN LINK UNDER IT (SEO plan §3(a) item 12;
   * teacher-links.tsx has the three designs and why this one). Show-more is a button, and crawlers do not click
   * buttons: about 45 of 93 profiles had no crawlable link. Taken out by the grid's RENDERED ids, so no profile is
   * linked twice and none falls between the two. `[]` on every other category — nothing was read for it.
   */
  const moreTeachers = teachersPastGrid(teacherRows, listings)
  // ⚠️ LOUD AT THE CAP: past TEACHER_LINKS_MAX the list stops reaching every profile, and that is the day for real
  // pagination (teacher-links.tsx), not a bigger number. Only when the read itself was cut short — a profile hidden
  // between the count and the read is not a reason to warn.
  if (teacherRows.length >= PAGE_SIZE + TEACHER_LINKS_MAX && total > listings.length + moreTeachers.length) {
    console.warn(`[c/teachers] ${total - listings.length - moreTeachers.length} live teacher profile(s) have no link on /c/teachers — the "More teachers" list is at TEACHER_LINKS_MAX (${TEACHER_LINKS_MAX}); see teacher-links.tsx`)
  }
  // ⚠️ "BY AREA" ONLY WHERE THERE ARE AREAS TO BROWSE (byAreaChips: three places with five or more).
  /**
   * /c/rentals: the city pages first (owner 2026-11-30, "rank for rent apartment in saigon … da nang and hanoi"), then the districts.
   * ⚠️ THE CITY CHIPS ARE OUTSIDE byAreaChips' GATE ON PURPOSE (Opus gate rounds 3 and 5 pulled both ways): the gate keeps a row of
   * signposts to one-card pages off the page, and a city chip exists only at the indexing floor (loadRentalCityChips). Gated, they
   * could drop the hub's only links to the pages built to rank; and they do not count toward the districts' "three places".
   */
  const districts = [...cityChips, ...byAreaChips(chips, DISTRICT_CHIPS)]
  /**
   * ⛔ ONE CONTROL ROW ON A PHONE, /c/rentals ONLY (UI climb batch 93, owner decision 5, 2026-11-14; mocked and judged on
   * /c/rentals below sm). The area chips join the Relevance + Filters row, "By area:" and "All" go, and the count moves to the
   * end of the heading line. Two gates:
   * · `rentalsStrip` — exactly when the sort strip renders (the grid's own `sortable` below, over a non-empty grid): the count
   *   moves (HeadingCount + SellerListings `phoneOneRow`), the strip scrolls, and the masthead hairline leaves the phone (the
   *   strip's own hairline stays). With 0–1 results there is no strip to join, and the page is as it was.
   * · `rentalsAreas` — and there are areas: the "By area" row leaves the phone, and Map + every district ride the strip.
   * From sm, on /c/rentals/<district>, in the explorer and on every other category: unchanged.
   */
  const rentalsStrip = cat.slug === 'rentals' && listings.length > 0 && (homes?.total ?? total) > 1
  const rentalsAreas = rentalsStrip && districts.length > 0
  // Registry-driven (src/lib/category-guides.ts) and only over real stock: a guide rail under an
  // empty category is a signpost to nothing, which is why it lives in the non-empty branch below.
  // ⚠️ MARKETPLACE ONLY: on eno.forum these links would promote its self-canonical COPIES of eno.vn's
  // guides before the owner decides the cross-host canonicals — /llms.txt and the footer omit them there.
  // /c/rentals: the library's renting guides first, then its own hand-written ones (src/lib/rental-guide-links.ts, owner 2026-12-21).
  const guides = total > 0 && !IS_SERVICES ? folderGuides(cat.slug === 'rentals'
    ? rentalGuides(pageLang(lang), { handWritten: guidesForCategory(cat.slug, pageLang(lang), RENTAL_GUIDE_LIMIT) })
    : guidesForCategory(cat.slug, pageLang(lang)), lang) : []
  // The rest of the category's guides, on the guides hub (category-guides.ts categoryGuidesHub): en|vi only, under a shown block.
  const guidesHub = guides.length > 0 && !liveFolderOf(lang) ? categoryGuidesHub(cat.slug, pageLang(lang)) : undefined
  const hostUrl = process.env.NEXT_PUBLIC_APP_URL || 'https://eno.vn'
  // The crumb names follow the page's language, equal to the visible crumbs in `(index)/layout.tsx` (V2).
  const crumbs = crumbNames(cat, pageLang(lang))
  /**
   * The explorer, in the page's language: the `/vi` twin on a Vietnamese page (never the English-pinned
   * `/`, A1-LANG), carrying `homes=1` while the preview is homes only (D1b) — the same condition
   * `serverScope` sends it under. The explorer reads it (explorer-url.ts `homesOnly`).
   */
  const homesQuery: Record<string, string> = homes ? { [HOMES_ONLY_PARAM.key]: HOMES_ONLY_PARAM.value } : {}
  const explorerHref = localizedHref(`/?${new URLSearchParams({ category: cat.slug, ...homesQuery }).toString()}`, lang)
  /**
   * The Filters button under the grid only where the grid does not hold the whole scope, or where no sort strip carries
   * Filters (2026-11-07 audit). Under a grid that shows everything (3, 7, 9 cards) the strip's own Filters chip is a screen
   * above, and a second one after the last row read as an unexplained duplicate in the space before the guides. Past a page
   * it stays, beside "Show more": a reader who went through 48 cards without finding it narrows from there. One listing
   * draws no strip (`sortable` below), so there it is the one way into the explorer. The two totals are the strip's own.
   */
  const gridEndFilters = (homes?.total ?? total) <= 1 || (homes?.total ?? rentals?.total ?? total) > listings.length
  const isTeachers = cat.slug === TEACHERS_CATEGORY_SLUG
  /**
   * ⛔ A GOODS CATEGORY ON A PHONE (owner-approved 2026-11-14, cook r06 goods: "after this cook round build all best options and
   * deploy"; target still cook/compare/r06/goods__electronics.jpg; src/lib/goods-surface.ts — /c/electronics, /c/fashion, …):
   * the wrapping display H1 (layout.tsx), no masthead hairline, the strip opaque with the count at its end (pinned, filled
   * pills, since build 8) and the goods grid (SellerListings `look`; its cards end on their price since build 8), then the lede WHOLE right under the grid (lede-placement.ts `ledePlacementFor`), then
   * Guides as plain rows and Other categories, each 32px apart with no rule over them. Every phone class is `max-sm:`; the one
   * desktop change is the lede's place in the DOM (after the grid, before Guides — it was after Other categories).
   */
  const goods = isGoodsCategory(cat.slug)
  /** A place's chip in /c/rentals' one row, phone and computer alike. */
  const placeChip = (d: (typeof districts)[number]) => (
    <Badge key={d.slug} size="md" interactive render={<Link href={localizedHref(`/c/${cat.slug}/${d.slug}`, lang)} prefetch={false} />} className={STRIP_PLACE_CHIP}>
      <PlaceName en={d.label.en} vi={d.label.vi} />
      <span className="sr-only"> — <Bilingual en={cat.name} vi={cat.nameVi || cat.name} /></span>
    </Badge>
  )
  // N8: the teaching cross-links, in the page's language (localizedHref — the `/vi` twin on a Vietnamese page).
  const teachingJobsHref = localizedHref(`/?${new URLSearchParams(TEACHING_JOBS).toString()}`, lang)
  // On eno.forum the sign-up form — like every teacher page, the "Other categories" chip to /c/teachers included — is
  // eno.vn's, linked directly rather than through the forum's 308 (teacherSurfaceHref, src/lib/teachers/surface.ts); on
  // eno.vn every href is exactly what it was.
  const teacherJoinHref = teacherSurfaceHref(localizedHref('/teachers/join', lang))
  // The post form with THIS category already picked (the wizard preselects a postable `?category=` when there is no
  // draft to resume) — /c/services' "Post your service" line and every empty page's "Post a listing".
  const postHereHref = localizedHref(`/post?${new URLSearchParams({ category: cat.slug }).toString()}`, lang)
  /**
   * ⛔ TEACHERS FIRST ON A PHONE (UI climb batch 91, 2026-11-14; blind A/B on live eno.vn, Opus +0.18/+0.18, GPT +0.23; owner
   * 2026-10-18 "products first on a phone's first screen", 2026-11-13 "only whats necessary"). /c/teachers serves the schools and
   * parents who hire; these two lines speak to TEACHERS ("Looking for a teaching job?", "New to teaching in Vietnam?"), so below
   * sm they render right AFTER the grid, and the schools' "Need a cover teacher?" door (layout, CategoryLedeLinks) stays above it.
   * From sm, and on an empty page (no grid to follow), they stay above, as before.
   * ⚠️ RENDERED TWICE, CSS PICKS ONE (`max-sm:hidden` above, `sm:hidden` after): server HTML, no client DOM move and no shift,
   * and display:none takes the hidden copy out of the accessibility tree and the tab order, so each width has ONE copy.
   */
  // Only when a line will render (TeachingJobsLink prints nothing at 0 jobs; eno.forum has no guide line): an empty wrapper
  // would pass its margin on and leave a blank band under the grid (review, 2026-11-14).
  const teacherLines = isTeachers && (teachingJobs > 0 || !IS_SERVICES) ? (
    <>
      <TeachingJobsLink count={teachingJobs} href={teachingJobsHref} />
      {!IS_SERVICES && <TeachGuideLink />}
    </>
  ) : null
  /**
   * ⛔ /c/jobs ON A PHONE: THE HEADING LINE HOLDS THE LIST'S CONTROLS, THE CITIES ARE ONE ROW UNDER IT, THE JOBS ARE CARDS, AND THE
   * THREE QUESTION LINES FOLLOW THE LIST (owner-approved 2026-11-14, cook r06 jobs — "after this cook round build all best
   * options and deploy"; stills cook/compare/r06/jobs__jobs.jpg). Only over a non-empty grid (`jobsPhoneHead`): the layout's H1
   * is `max-sm:sr-only` and SellerListings `phoneHead` paints its words with sort and Filters at the line's end, the phone copy
   * of the city chips under it; the page's own city row, question lines and masthead hairline are `max-sm:hidden`, and the
   * lines' phone copy renders after the grid-end Filters (batch 91's /c/teachers pattern: two server copies, CSS shows one per
   * width — no client move, no shift). It reverses there the teacher visibility plan's §4 channel 6 "above the grid" (N8,
   * 2026-10-18) and "By city:" as visible words (the label stays the group's name). From sm, and on an empty page: unchanged
   * but for the heading, which an empty page paints itself (the H1 is sr-only below sm at every count).
   * ⛔ THE LINES FOLLOW THE LIST AT EVERY WIDTH since 2026-12-23 (owner-approved, hub question 62): one server copy.
   */
  const isJobs = cat.slug === TEACHING_JOBS.category
  // The "Shows pay" chip's count (hub question 80): the ids the order above put first.
  const paidJobs = isJobs ? (await paidJobIds()).length : 0
  const jobsPhoneHead = isJobs && listings.length > 0
  // The H1's own words (the layout's), aria-hidden: the sr-only H1 is what a screen reader reads.
  const jobsHeading = <p aria-hidden className="text-t-display text-foreground [overflow-wrap:anywhere]"><Bilingual en={cat.name} vi={cat.nameVi || cat.name} /> <Tr text="in Vietnam" /></p>
  // /c/jobs' three lines (N8 and the schools' door — the notes where they render), built once for their two places.
  const jobLines = isJobs ? (
    <>
      <TeacherProfileLink href={teacherJoinHref} />
      {!IS_SERVICES && <TeachGuideLink />}
      <PostJobLink href={postHereHref} />
    </>
  ) : null

  const jsonLd = {
    '@context': 'https://schema.org',
    '@graph': [
      {
        '@type': 'BreadcrumbList',
        itemListElement: [
          { '@type': 'ListItem', position: 1, name: crumbs.home, item: hostUrl },
          { '@type': 'ListItem', position: 2, name: crumbs.category, item: `${hostUrl}/c/${cat.slug}` },
        ],
      },
      {
        '@type': 'ItemList',
        itemListElement: listings.slice(0, 20).map((l, i) => ({
          // Positions run on across pages: page 2's first listing is the 25th.
          '@type': 'ListItem', position: (page - 1) * PAGE_SIZE + i + 1, url: `${hostUrl}/listings/${l.id}`, name: l.title,
        })),
      },
    ],
  }


  // Jobs read as rows on a phone (owner, 2026-11-10: item 2 of the decision scorecard). A different client component, not a
  // prop: the row's code then loads on this one category's page only (seller-listings.tsx `phoneRow` has the record).
  // Real logos for the jobs' tiles, where /schools has one we reviewed (schools/job-logos.ts); the others keep their letter.
  const employerLogos = cat.slug === 'jobs' ? await loadJobLogos(cat.id) : undefined
  const CategoryListings = cat.slug === 'jobs' ? SellerListingsPhoneRows : SellerListings
  // Batch 93: the heading line's count and the strip's live count share one per-render store (heading-count.tsx), only where
  // the count moves; everywhere else the page is exactly the fragment it was.
  const CountScope = rentalsStrip ? HeadingCountProvider : Fragment
  return (
    <CountScope>
      {/* ⚠️ /c/rentals BELOW sm: THE HEADING LINE AND THE CHECK LINE ARE DRAWN HERE, FIRST (batch 93, decision 5). The layout's
          H1 is `max-sm:sr-only` and its check line `max-sm:hidden` on rentals ((index)/layout.tsx says why): the count sits at
          this line's right end, and only the page knows the count. Server-rendered from the same listings and the same total as
          `serverScope` below, so the first HTML already holds the words and hydration changes nothing (heading-count.tsx). With
          no strip (0–1 results) there is no count, and the line is the H1's own, as before. From sm `sm:hidden` takes it all out.
          ⛔ ONE DISPLAY LINE (owner-approved 2026-11-14, cook r06 rentals-a): the page's name at the display role (`text-t-display`,
          28/34 bold — the page's one display element; it was the title step, ~20px) and the count AFTER it as a flex sibling on
          the same baseline (heading-count.tsx), DOM order = visual order. `py-0.5`: `truncate` clips at the padding box, and
          2px each side keeps a Vietnamese stacked mark whole.
          ⛔ THE NAME ALONE (owner-approved 2026-11-15 (build 7), cook r07 rentals): the count is the scope's total in words,
          "5,344 listings" (heading-count.tsx `headingCountText`; the seed is that total alone). (The free availability-check line
          that sat under the row went with the feature, owner 2026-11-25.)
          ⛔ THE NAME WHOLE, ON THE COUNT'S LINE (owner-approved 2026-12-20, the 10/10 hub's question 43: "the count sits at the end
          of the heading line"; cook r14b "rentals-c1", blind-judged +0.51 to +0.66 over live — it reverses the 28/34 display role
          here, which cut "Apartments in Viet…" at 390): 24/30 −0.02em bold, 22/28 from 360 to 389px, 18/26 under 360 (globals.css
          `.rentals-heading-line` — CSS steps, nothing measured in the browser), 8px to the count, which never shrinks. The flex row
          never wraps, so the count can never drop off the heading's line; a headline longer than the line still ends on an
          ellipsis (never rewritten). */}
      {cat.slug === 'rentals' && (
        <div className="sm:hidden">
          <div className="flex items-baseline gap-2">
            <RentalsPhoneHeading headline={headline} name={cat.name} nameVi={cat.nameVi} className="rentals-heading-line min-w-0 flex-1 truncate py-0.5 text-foreground" />
            {rentalsStrip && <HeadingCount seed={{ total: homes?.total ?? rentals?.total ?? total }} />}
          </div>
        </div>
      )}
      {/* The lede renders here, under the skeleton, only if LEDE_PLACEMENT says 'page'; since H1b it says
          'layout' and the lede is in (index)/layout.tsx, under the H1 (decision H-c, lede-placement.ts). */}
      {/* Never on a goods category, whatever LEDE_PLACEMENT says: its lede renders after the grid (below), exactly once. */}
      {LEDE_PLACEMENT === 'page' && !isGoodsCategory(cat.slug) && <CategoryLedeBlock slug={cat.slug} />}
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(jsonLd).replace(/</g, '\\u003c') }} />

      {/* ⚠️ ONE SWIPE ROW ON A PHONE, WRAPPING FROM sm (C1-FOLD, 2026-09-29). Every canonical place is
          a chip, and at 390px the 29 on /c/rentals wrapped into ~9 rows that pushed the first card to
          1018px. Every chip stays a server-rendered <a> — nothing is hidden from a crawler or put
          behind a drawer. `py-1` is room for the chips' 3px focus ring inside the scroller, which
          clips at its padding box; `overflow-y-hidden` keeps it a one-axis scroller, so a vertical
          drag that starts on a chip still scrolls the page (explorer-toolbar.tsx measured that trap). */}
      {/* ⚠️ EXCEPT ON /c/rentals BELOW sm, WHERE IT RIDES THE SORT STRIP (owner-approved 2026-11-14, decision 5: `rentalsAreas`
          above). The row stays from sm, and on every other category. */}
      {/* ⛔ …AND FROM sm TOO, on /c/rentals (blind test of 25 Dec 2026, three of three judges; the owner's 14 Nov "rentals one control
          row"): every one of its links opens the pinned strip instead (`deskLead`, below). */}
      {districts.length > 0 && !rentalsAreas && (
        <AreaChipsRow>
          <span className="shrink-0 whitespace-nowrap text-xs font-semibold text-ink-4"><Tr text="By area:" /></span>
          {/* 2026-11-06 audit: the row opens on where the reader is, "All" (this page, in the applied look; not a link, so
              `aria-current`). It listed only the places to go, so nothing on it said what the grid below covers. A district
              page opens on its own place the same way, and /c/jobs' city row on "All N".
              ⚠️ Not in /c/rentals' phone strip (owner-approved 2026-11-14, decision 5): there "By area:" and "All" go — the H1
              names the whole page, and the strip holds only controls. From sm this row, with both, is unchanged. */}
          <Badge size="md" aria-current="page" className={cn('shrink-0 whitespace-nowrap px-3.5 py-1.5 font-semibold', PILL_ON)}><Tr text="All" /></Badge>
          {/* The map, chosen by area: right after "All", so the row still opens on where the reader is (category-map-chip.tsx).
              Under `rentalsAreas` it is in the strip instead (it is a phone chip, and there the row is not on a phone). */}
          <CategoryMapChip slug={cat.slug} homesOnly={!!homes} lang={pageLang(lang)} />
          {/* prefetch={false}: every chip in view was a district page request on every category view — two on a phone,
              up to 41 on a desktop row (speed plan item 7, measured on production 2026-10-16). */}
          {districts.map((d) => (
            <Badge key={d.slug} size="md" interactive render={<Link href={localizedHref(`/c/${cat.slug}/${d.slug}`, lang)} prefetch={false} />} className="relative shrink-0 whitespace-nowrap px-3.5 py-1.5 font-semibold text-body hover:bg-accent hover:text-accent-foreground">
              {/* English place names on English pages ("District 2", not "Quận 2"). */}
              <PlaceName en={d.label.en} vi={d.label.vi} />
              {/* The category after the place, for screen readers and crawlers: "Binh Thanh District" alone was one anchor for
                  /c/rentals/binh-thanh AND /c/services/binh-thanh (Seobility crawl 7, identical anchor text). */}
              <span className="sr-only"> — <Bilingual en={cat.name} vi={cat.nameVi || cat.name} /></span>
            </Badge>
          ))}
        </AreaChipsRow>
      )}

      {/* /c/jobs: "Theo tỉnh/thành / By city" with counts, the jobs page's "By area" (rentals-11) — only
          with two cities or more, where there is a choice to make. */}
      {/* ⛔ Not over a grid: below sm its phone copy rides under the heading line (owner-approved 2026-11-14, cook r06 jobs —
          SellerListings `phoneHead.subhead`), and from sm it opens the sort strip (owner-approved 2026-12-24, hub question 70 —
          `deskLead`), so the page has one control row, not two. */}
      {jobCities.length > 1 && !jobsPhoneHead && <JobCityChips cities={jobCities} total={total} />}

      {/* N8 (nav audit): a teacher who came looking for WORK is pointed at the jobs, and a teacher browsing
          jobs at the profile form — one line each, above the grid or the empty state (teaching-links.tsx).
          /c/teachers' two lines (`teacherLines`, below): above the grid from sm, after it on a phone (batch 91). */}
      {/* From sm the schools' cover door joins them and the three are ONE row (owner-approved 2026-12-25, hub question 79); its phone
          copy stays in the layout, under the lede. */}
      {isTeachers && (
        <div className={cn('sm:mt-2 sm:flex sm:flex-wrap sm:gap-x-7 sm:gap-y-1 sm:*:mt-0', listings.length > 0 && 'max-sm:hidden')}>
          <TeacherCoverLink className="text-sm text-muted-foreground max-sm:hidden" />
          {listings.length === 0 && teacherLines}
        </div>
      )}
      {/* /c/jobs (`jobLines`): the teacher's profile line, then the teacher library's hub (teacher visibility plan, 2026-10-18;
          marketplace only — eno.forum 308s the library to eno.vn), then a school's door AFTER the teacher lines, so those stay
          together (teacher visibility plan §4 channel 6; copy approved in the plan, 2026-10-18): "Hiring? Post your job ad", to
          the post form with Jobs picked — postHereHref, as OfferServiceLink below. Both editions; on eno.forum, with no guide
          line, it follows the profile line. After the list; on an empty page, here. */}
      {/* ⛔ After the list at every width over a grid (owner-approved 2026-12-23, hub question 62). */}
      {!jobsPhoneHead && jobLines}
      {/* Owner, 2026-10-14: a provider's way in — "Post your service", Services already picked. */}
      {cat.slug === 'services' && <OfferServiceLink href={postHereHref} />}

      {/* Masthead boundary — on the content box, like the sort strip's own hairline below and the
          home toolbar's (C1-HAIRLINE); it used to bleed to the page frame with negative margins.
          Tighter on a phone, where the fold is the budget (C1-FOLD).
          ⚠️ Off a phone on /c/rentals while the strip carries the controls (owner-approved 2026-11-14, decision 5: "gone with the
          row"); the strip keeps its own hairline. */}
      {/* …and off a phone on /c/jobs over a grid (owner-approved 2026-11-14, cook r06 jobs): its heading line opens the list. */}
      {/* …and off a phone on a goods category (owner-approved 2026-11-14, cook r06 goods — `goods`): the H1 opens the list there. */}
      {/* …and off a phone on /c/teachers over a grid (owner-approved 2026-11-15, build 7 — cook r07 teachers: one line fewer, the
          title block's own hairline goes; the strip's rule under the controls stays), the controls 16px under the cover door. */}
      {/* …and at every width on /c/jobs where the city chips open the strip (hub question 70): the strip's hairline is the one. */}
      {/* …and at every width wherever a control row follows (`sortable`: two listings or more; lap 3, 26 Dec 2026): that row's own hairline is the one. */}
      {/* With no row (none or one listing) the hairline stands, off a phone where it stood off one before. */}
      {jobsPhoneHead && jobCities.length > 1 ? null : rentalsStrip || ((goods || isTeachers) && total > 1) ? null : jobsPhoneHead || goods || (isTeachers && listings.length > 0) ? <div aria-hidden className="mt-4 border-t border-border max-sm:hidden sm:mt-5" /> : <div aria-hidden className="mt-4 border-t border-border sm:mt-5" />}

      {listings.length > 0 ? (
        <>
          {/* /c/jobs on a phone: nothing above draws there (the H1 is sr-only, the rest `max-sm:hidden`), so the heading line opens
              on <main>'s own 16px. */}
          <div className={cn('mt-2 sm:mt-3', jobsPhoneHead && 'max-sm:mt-0', jobsPhoneHead && jobCities.length > 1 && 'sm:mt-4', isTeachers && 'max-sm:mt-4')}>
            {/* sr-only h2: the card titles below are h3s, and without this the outline
                jumps h1 → h3 (detector-confirmed skip; same fix as the home feed header). */}
            <h2 className="sr-only"><Tr text="Listings" /></h2>
            {/* A sort strip over a single card reads absurd — the tablist earns its row
                only once there is something to reorder. */}
            {/* ⛔ SORT AND SHOW-MORE ARE SCOPED QUERIES OVER THE WHOLE CATEGORY, IN PLACE (C1-DEADEND,
                2026-09-29). This strip used to be links into the explorer — a sort LEFT the page, into
                a URL canonicalised to / — because the page held a 48-card preview and sorting it in
                memory could never reach a cheaper item outside it. `serverScope` makes every sort and
                page a /api/listings query with the category in `params`, as the district pages and
                storefronts already do; the first page above is that query's own offset 0. The
                explorer's facets are one tap away in the strip (`stripEnd`). `sortable` keys off
                `total`, not the page: one card shown of two hundred still needs a sort.
                ⛔ `serverScope.params` AND `scopedWhere` ARE ONE SCOPE, CHANGED TOGETHER OR NOT AT ALL
                (scope-parity-contract.test.ts): while /c/rentals narrows to places (`rentalsFacts` →
                `RENTAL_PLACES`), the params carry `kind=places` under the SAME condition and the total
                is the places total (`rentals` IS `rentalsFacts`); while homes are live (D1b), `homes=1` and
                the homes total, beside the homes-only `scopedWhere`. */}
            <CategoryListings
              listings={listings}
              serverScope={{
                params: {
                  category: cat.slug,
                  ...(rentalsFacts ? { [PLACES_KIND_PARAM.key]: PLACES_KIND_PARAM.value } : {}),
                  ...(homes ? { [HOMES_ONLY_PARAM.key]: HOMES_ONLY_PARAM.value } : {}),
                },
                total: homes?.total ?? rentals?.total ?? total,
                pageSize: PAGE_SIZE,
                // Page N's rows start at the API's offset (N−1)×PAGE_SIZE, and Show more is the link to the next page
                // (src/lib/category-pages.ts): this category's own address in the page's language, as every chip here links.
                paging: { page, base: localizedHref(`/c/${cat.slug}`, lang) },
              }}
              // The strip's Filters, as the browse chip (owner, 2026-10-18: the home's sort pill + Filters chip on /c).
              // On /c/rentals' phone its glyph is the strip's 18px (owner-approved 2026-11-14, cook r06 rentals-a).
              stripEnd={<CategoryFiltersLink slug={cat.slug} query={homesQuery} className={cn(PILL_BOX, PILL_REST, 'py-0 hover:no-underline')} glyphClassName={rentalsStrip ? 'h-4 w-4 max-sm:size-4.5' : undefined} />}
              // Pinned under the header like Home's toolbar (UI climb 2026-11-09): a re-sort deep in a category no longer
              // means scrolling back to the top.
              pinStrip
              // ⛔ A goods category on a phone (owner-approved 2026-11-14, cook r06 goods — `goods`): the opaque strip with no rule, the
              // sort pill's word alone, the count muted at its end, and the goods grid. Since build 8 (owner-approved 2026-11-15, cook
              // r08 goods) the strip stays pinned with filled pills and a hairline once stuck, and the cards end on their price in
              // rows 40px apart (20 in build 7, 32 in r06).
              look={goods ? 'goods' : undefined}
              priceLabel={cat.slug === 'jobs' ? 'salary' : 'price'}
              // /c/rentals on a phone (batch 93, decision 5): ONE swipe row — the pill, Filters, then Map and every district as
              // the strip's own chips (server <a>, like the row's), and the count on the heading line. Only where the strip
              // renders (`rentalsStrip`); the "By area" row is the same links from sm.
              // ⛔ FILTERS, THEN FOUR PRICES, OPEN THE ROW (owner, 2026-12-23, hub question 57: "yes"); the sort pill, Map and the places
              // follow, a swipe away. It reverses the 2026-11-14 order "the pill, Filters, then Map".
              phoneOneRow={rentalsStrip ? {
                lead: homes ? (
                  <>
                    <CategoryFiltersLink slug={cat.slug} query={homesQuery} className={cn(PILL_BOX, PILL_REST, 'py-0 hover:no-underline')} glyphClassName="size-4.5" />
                    {/* No area chips, no `chips` row below: the prices stay here. */}
                    {!rentalsAreas && <RentalPriceLinks query={homesQuery} />}
                    {districts.slice(0, cityChips.length).map(placeChip)}
                  </>
                ) : undefined,
                deskEnd: homes && !rentalsAreas ? <RentalPriceLinks query={homesQuery} /> : undefined,
                chips: rentalsAreas ? (
                  <>
                    <CategoryMapChip slug={cat.slug} homesOnly={!!homes} lang={pageLang(lang)} className={STRIP_MAP_CHIP} glyphClassName="size-4.5" />
                    {homes && <RentalPriceLinks query={homesQuery} />}
                    {/* Without homes there is no `lead` to hold the cities: they stay here. */}
                    {(homes ? districts.slice(cityChips.length) : districts).map(placeChip)}
                  </>
                ) : null,
              } : undefined}
              // ⛔ /c/rentals ON A PHONE: ONE COLUMN OF LARGE SQUARE CARDS, and the one row stays pinned (owner-approved 2026-11-14,
              // cook r06 rentals-a — listing-grid.ts LISTING_GRID_WIDE, seller-listings.tsx `phoneWide`). Below sm only; the
              // district pages keep their two-up grid (an owner call on stills first).
              phoneWide={cat.slug === 'rentals'}
              // /c/jobs on a phone (owner-approved 2026-11-14, cook r06 jobs; the note at `jobsPhoneHead`): the heading line with the
              // sort and Filters as 44px round icon buttons at its end, the city chips' phone copy under it.
              phoneHead={jobsPhoneHead ? {
                heading: jobsHeading,
                end: <CategoryFiltersLink slug={cat.slug} query={homesQuery} iconOnly className={cn(PILL_BOX, PILL_REST, 'size-11 justify-center p-0 hover:no-underline')} glyphClassName="size-5" />,
                subhead: jobCities.length > 1 ? <JobCityChips cities={jobCities} total={total} paid={paidJobs} variant="phone" /> : undefined,
              } : undefined}
              // ⛔ /c/jobs from sm: the cities open the strip, the order and Filters end it (owner-approved 2026-12-24, hub question 70).
              // ⛔ …and /c/rentals' Map, cities, prices and districts, /c/teachers' places and subjects (blind test of 25 Dec 2026): one row
              // from sm, and it stays on screen (`stayStrip`).
              deskLead={jobsPhoneHead && jobCities.length > 1 ? <JobCityChips cities={jobCities} total={total} paid={paidJobs} variant="strip" />
                : rentalsAreas ? (
                  <StripLead of="rentals">
                    <CategoryMapChip slug={cat.slug} homesOnly={!!homes} lang={pageLang(lang)} className={STRIP_CHIP} />
                    {districts.slice(0, cityChips.length).map(placeChip)}
                    {homes && <><StripRule /><RentalPriceLinks query={homesQuery} /></>}
                    {districts.length > cityChips.length && <StripRule />}
                    {districts.slice(cityChips.length).map(placeChip)}
                  </StripLead>
                )
                : isTeachers ? <StripLead of="teachers"><TeacherChoiceLinks /></StripLead>
                : undefined}
              // …and a goods category's tabs (lap 3): 3,000 listings down, the subcategories and Filters are still at hand.
              stayStrip={rentalsAreas || isTeachers || goods || cat.slug === 'jobs'}
              employerLogos={employerLogos}
              countTeachers={isTeachers}
              phoneChips={isTeachers ? <TeacherChoiceLinks /> : undefined}
              // ⛔ A goods category's tabs pick a subcategory, the order moves into the sort select (owner, 2026-12-21, hub question 47).
              subcats={subcatTabs(cat.slug, subcatCountRows)}
              sortable={(homes?.total ?? total) > 1}
            />
          </div>
          {/* /c/teachers on a phone: the teachers' two lines right after the grid (batch 91, above). `mt-6` collapses with
              the first line's own `mt-3`, so 24px under the grid. */}
          {teacherLines && <div className="mt-6">{teacherLines}</div>}
          {homes && <OtherRentalsLink n={homes.offices} href={localizedHref('/?category=rentals&subcategory=office-rental', lang)} />}
          {/* /c/jobs on a phone: centred, 24px under the list (owner-approved 2026-11-14, cook r06 jobs). */}
          {gridEndFilters && <div className={cn('mt-8', jobsPhoneHead && 'max-sm:mt-6 max-sm:flex max-sm:justify-center')}>
            {/* The strip's own Filters glyph at h-4, gap-1.5 on the BUTTON (asChild concatenates the child's className). */}
            {/* nofollow + no prefetch: /?category= is canonicalised to /, and a prefetch would render
                the full explorer for everyone who scrolls this far (as the strip's Filters link). */}
            {/* 2026-11-06 audit: the house secondary button (the district page's "← All …", the grid's "Show more"), not the
                brand CTA. Under a short grid the blue block read as the page's main action, for a door the sort strip holds. */}
            <Button asChild variant="outline" size="none" className="gap-1.5 border-line-strong font-bold hover:bg-muted hover:text-foreground">
              <Link href={explorerHref} rel="nofollow" prefetch={false} className="min-h-10 px-5">
                {/* 2026-11-06 audit, second pass: the grid's end says what the strip's chip says ("Filters", with its glyph)
                    because it is the same door: this category, and homes while the grid is homes, into the explorer's facets
                    (CategoryFiltersLink). "Search with filters" read as a second search mode; "Refine in full search" before it. */}
                <SlidersHorizontal className="h-4 w-4" aria-hidden /> <Bilingual en="Filters" vi="Bộ lọc" />
              </Link>
            </Button>
          </div>}
          {/* /c/jobs on a phone: the three question lines after the list (`jobsPhoneHead`). `mt-8` collapses with the first line's
              own `mt-3`, so 32px under what precedes them; the lines keep their 12px. */}
          {jobsPhoneHead && <div className="mt-8">{jobLines}</div>}
          {rentals && <RentalsDistricts allHcmc={rentals.allHcmc} top={rentals.top} />}
          {/* /c/rentals only: five questions AI assistants were asked and did not answer with eno.vn (owner 2026-11-29, the AI-
              visibility plan; src/lib/rentals-faq.ts), as an accordion and FAQPage JSON-LD, before the guides. */}
          {/* Page 1 only: its FAQPage JSON-LD marks up one instance of the questions, as Google asks of repeated FAQ content. */}
          {cat.slug === 'rentals' && page === 1 && <RentalsFaq lang={lang} />}
          {/* ⛔ A GOODS CATEGORY'S LEDE CLOSES THE LISTINGS (owner-approved 2026-11-14, cook r06 goods — lede-placement.ts): whole, right
              under the grid, before Guides, in the DOM (the keyboard meets it where the eye does), inline in the first HTML. */}
          {ledePlacementFor(cat.slug) === 'after-grid' && <CategoryLedeBlock slug={cat.slug} placement="after-grid" />}
          {/* Keep the area row unchanged. One or two qualifying places still deserve a path.
              loadDistrictChips has merged spellings and checked the indexing floor. */}
          {page === 1 && districts.length === 0 && chips.length > 0 && chips.length <= 2 && (
            <ul className="mt-6 flex flex-wrap gap-x-5 gap-y-1">
              {chips.map((d) => (
                <li key={d.slug}>
                  <Link href={localizedHref(`/c/${cat.slug}/${d.slug}`, lang)} prefetch={false}
                    className="inline-flex min-h-11 items-center gap-1 text-sm font-medium underline underline-offset-4">
                    <Bilingual en={cat.name} vi={cat.nameVi || cat.name} />
                    <span>·</span>
                    <PlaceName en={d.label.en} vi={d.label.vi} />
                  </Link>
                </li>
              ))}
            </ul>
          )}
          {/* Goods (`goods`): plain rows on a phone — the title and its arrow, no blurb, no rule over the section. */}
          <CategoryGuides guides={guides} compactOnPhone={goods} phoneGuidesHref={guidesHub} />
          <ModelPriceLinks pages={pricePages} lang={pageLang(lang)} />
          {/* /c/teachers: a plain, followed link to every live profile the grid above does not show — what Show-more
              loads on a tap, in the HTML for crawlers (teacher-links.tsx). AFTER the guide rail, so a reader who finished
              the grid meets the guides first, not a long block of names. Nothing on any other category. */}
          {isTeachers && <MoreTeachers teachers={moreTeachers} />}
          {/* Goods (`goods`) on a phone: 32px under Guides with no rule, the heading the section role, the chips 12px under it. */}
          <section className={cn('mt-12 border-t border-border pt-8', goods && 'max-sm:mt-8 max-sm:border-t-0 max-sm:pt-0')}>
            <h2 className={'h-section h-phone-section text-foreground'}><Tr text="Other categories" /></h2>
            <div className={cn('mt-4 flex flex-wrap gap-2', goods && 'max-sm:mt-3')}>
              {otherCats.map((c) => (
                <Badge key={c.slug} size="md" interactive render={<Link href={teacherSurfaceHref(localizedHref(`/c/${c.slug}`, lang))} />} className={OTHER_CATEGORY_CHIP}>
                  <Bilingual en={c.name} vi={c.nameVi || c.name} />
                </Badge>
              ))}
            </div>
          </section>
        </>
      ) : (
        /* Supply-side zero state: the visitor most likely to land on an empty category is
           someone with that item to SELL — convert them instead of dead-ending. The sibling
           chips live INSIDE this state (not in a separate tail section) so the empty page has
           exactly one recovery surface — and they stay real <a> links, which the noindex/
           follow:true decision in generateMetadata depends on. */
        <>
        {/* /c/jobs below sm: the H1 is sr-only at every count (layout.tsx), so the page names itself here (owner-approved
            2026-11-14, cook r06 jobs). */}
        {isJobs && <div className="sm:hidden">{jobsHeading}</div>}
        <EmptyState
          tone="bare"
          size="lg"
          media={<Mascot name="search" className="h-40 w-40" />}
          // ⚠️ /c/teachers speaks to TEACHERS, not sellers: a profile is not a listing that "reaches
          // buyers", and its way in is /teachers/join, not /post (disc-03 / rentals-01).
          // ⚠️ WHO MAY WRITE TO A TEACHER IS A DAILY LADDER, NOT "BUSINESSES ONLY" (owner, 2026-10-13 — the teacher
          // DM ladder, src/lib/teachers/dm-quota.ts): any signed-in account may start chats with a few new teachers a
          // day, so the subtitle names schools and companies first and "others looking for a teacher" after them — it
          // must not read as schools only. It promises no contact details: the phone, email and CV reach a chat only
          // when the teacher taps Share in it (src/lib/teachers/share.ts).
          title={isTeachers
            ? <Bilingual en="No teacher profiles here yet — be the first." vi="Chưa có hồ sơ giáo viên nào — hãy là người đầu tiên." />
            : <Tr text="No listings here yet — be the first to post one." />}
          subtitle={isTeachers
            ? <Bilingual en="Create a free profile, and schools, companies and others looking for a teacher can message you on eno." vi="Tạo hồ sơ miễn phí để các trường học, công ty và những người đang tìm giáo viên có thể nhắn tin cho bạn trên eno." />
            : <Tr text="Your listing goes live in minutes and reaches buyers across Vietnam." />}
          action={
            <div className="flex max-w-2xl flex-col items-center gap-6">
              <div className="flex flex-col items-center gap-3">
                <Button asChild variant="cta" size="none">
                  <Link href={isTeachers ? teacherJoinHref : postHereHref} className="px-5 py-2.5">
                    {isTeachers
                      ? <Bilingual en="Create your free teacher profile" vi="Tạo hồ sơ giáo viên miễn phí" />
                      : <Tr text="Post a listing" />}
                  </Link>
                </Button>
                {/* The anchor names what the LINK does (browse) and only promises the alert as
                    a step there — same honest-anchor rule as the SEO landings. */}
                {!isTeachers && (
                  <Link href={explorerHref} rel="nofollow" prefetch={false} className="text-sm font-semibold text-accent-foreground hover:underline">
                    <Tr text="Or browse the category — you can set an alert there" />
                  </Link>
                )}
              </div>
              {otherCats.length > 0 && (
                <div className="flex flex-col items-center gap-3">
                  <span className="text-xs font-semibold text-ink-4"><Tr text="Explore other categories" /></span>
                  <div className="flex flex-wrap justify-center gap-2">
                    {otherCats.map((c) => (
                      <Badge key={c.slug} size="md" interactive render={<Link href={teacherSurfaceHref(localizedHref(`/c/${c.slug}`, lang))} />} className={OTHER_CATEGORY_CHIP}>
                        <Bilingual en={c.name} vi={c.nameVi || c.name} />
                      </Badge>
                    ))}
                  </div>
                </div>
              )}
            </div>
          }
        />
        {/* ⛔ …AND AN EMPTY GOODS CATEGORY KEEPS ITS LEDE (commit review, 2026-11-14): the layout leaves goods to the page
            (ledePlacementFor), so without this line an empty /c/electronics had none at all. Here, closing the empty state that
            stands where the grid would be — exactly where the layout drew it before. The two branches are exclusive, so the
            page still renders it once. */}
        {ledePlacementFor(cat.slug) === 'after-grid' && <CategoryLedeBlock slug={cat.slug} placement="after-grid" />}
        </>
      )}
    </CountScope>
  )
}
