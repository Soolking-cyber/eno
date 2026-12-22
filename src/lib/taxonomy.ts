// The edition flag itself — import-free by design so client components can read it and have the
// dead branch minified away. See the note on DESK_SHORTCUTS below for why the gate is load-bearing.
// ─────────────────────────────────────────────────────────────────────────────
// CANONICAL TAXONOMY — single source of truth for categories, subcategories,
// listing types (intent), and per-category facets.
//
// Consumed by: prisma/seed.ts (category upserts), the home category grid, the
// facet bar, the post wizard, and the SEO landing pages. Editing this file +
// reseeding categories is the ONLY place taxonomy changes are made.
//
// Design (per product decisions 2026-06-23):
//   • "What it is" (category/subcategory) is separate from "intent" (listingType).
//     A motorbike lives in Vehicles whether it's rented (rent) or sold (sell).
//   • Subcategory is chosen explicitly at post time (auto-suggested by keywords)
//     and stored on Listing.subcategorySlug — reliable filtering, accurate facets.
//   • Free & Giveaways and Wanted/ISO are INTENT SHORTCUTS (listingType filters
//     surfaced as chips), not real categories — so they don't double-code.
// ─────────────────────────────────────────────────────────────────────────────

import type { CategoryColor } from './types'
// Relative specifier (the visa-shop.ts idiom): `@/…` does not resolve under vitest, and
// this file's visa wiring is unit-tested in src/lib/taxonomy.visa.test.ts. speed.ts is a
// pure, import-free, side-effect-free module — safe to pull into a client bundle.
import { VISA_ENTRY_TYPES, VISA_SPEED_CODES, VISA_SPEED_SPECS } from './visa/speed'
// ⛔ THE ELECTRONICS SPEC CHIPS ARE GENERATED FROM ONE TABLE (src/lib/electronics-specs.ts), which
// is also what the extractor validates against. They were hand-written here and drifted: the `cpu`
// chips said `intel-i5`/`apple-silicon` while every row stores `i5`/`m4`, so those chips matched
// nothing and read as an empty catalogue. Add an electronics spec THERE, never here.
import { specFacets } from './electronics-specs'
// Import-free and build-time inlined (see edition.ts), so the post picker's gate below minifies
// away on the edition it does not apply to.
import { IS_MARKETPLACE } from './edition'
import { COVER_AREAS, COVER_SLOTS, coverSlotLabel } from './teachers/cover'
import { ANYWHERE, HANOI_DISTRICT_KEYS, HCMC_DISTRICT_KEYS, HUBS, ONLINE, PROVINCE_PLACES, placeLabel } from './teachers/places'

// ── Intent axis ──────────────────────────────────────────────────────────────
export type ListingType = 'sell' | 'rent' | 'free' | 'wanted' | 'wholesale' | 'service' | 'job' | 'event' | 'teacher'

export const LISTING_TYPES: { value: ListingType; label: string; labelVi: string; icon: string }[] = [
  { value: 'sell', label: 'For sale', labelVi: 'Cần bán', icon: 'Tag' },
  { value: 'rent', label: 'For rent', labelVi: 'Cho thuê', icon: 'KeyRound' },
  { value: 'free', label: 'Free', labelVi: 'Cho tặng', icon: 'Gift' },
  // ⚠️ `wanted` REVERSES THE DIRECTION OF A LISTING — it is the only intent where the poster is the
  // BUYER. Anything that reads listingType to decide who does what (contact copy, offers, the
  // price line) has to account for that; a "price" on a wanted post is a budget, not an ask.
  { value: 'wanted', label: 'Wanted', labelVi: 'Cần mua', icon: 'PackageSearch' },
  { value: 'wholesale', label: 'Wholesale', labelVi: 'Bán sỉ', icon: 'Boxes' },
  { value: 'service', label: 'Service', labelVi: 'Dịch vụ', icon: 'Wrench' },
  { value: 'job', label: 'Job', labelVi: 'Việc làm', icon: 'Briefcase' },
  { value: 'event', label: 'Event', labelVi: 'Sự kiện', icon: 'CalendarDays' },
  // A teacher's public profile (2026-09-30). Written ONLY by the teacher publish core
  // (src/lib/teachers/publish.ts) — never offered by the post wizard.
  { value: 'teacher', label: 'Teacher', labelVi: 'Giáo viên', icon: 'GraduationCap' },
]

export const LISTING_TYPE_LABEL: Record<ListingType, { en: string; vi: string }> = Object.fromEntries(
  LISTING_TYPES.map((t) => [t.value, { en: t.label, vi: t.labelVi }]),
) as Record<ListingType, { en: string; vi: string }>

// Intent shortcuts surfaced in the category grid (not real categories — they map
// to a listingType filter across all categories).
export const INTENT_SHORTCUTS: { type: ListingType; name: string; nameVi: string; icon: string }[] = [
  { type: 'free', name: 'Free & Giveaways', nameVi: 'Cho tặng miễn phí', icon: 'Gift' },
  // Owner, 2026-08-16: "cant we have both, wanted chip and the category renders all wanted
  // products". Both is what this list IS — an intent tile sits in the category grid and browses
  // like a category, while the data underneath stays one taxonomy. A wanted motorbike is still a
  // motorbike in Vehicles; it does not get a second Motorbike subcategory to drift out of sync.
  { type: 'wanted', name: 'Wanted', nameVi: 'Cần mua', icon: 'PackageSearch' },
  { type: 'wholesale', name: 'Wholesale', nameVi: 'Bán sỉ', icon: 'Boxes' },
]

// ── Facets (per-category structured attributes) ──────────────────────────────
// A range facet stores a precise NUMBER on a dedicated Listing column (queryable
// as a min/max range), not in the stringly-typed `attributes` JSON. `column` is
// the Listing field; the wizard renders a draggable slider + number input, and the
// advanced filter renders a min–max range over the same scale.
export type RangeColumn = 'year' | 'mileageKm' | 'engineL' | 'engineCc' | 'areaM2' | 'salaryM'
export type RangeMeta = {
  min: number
  max: number
  step: number
  unit?: string        // shown after the value, e.g. 'km', 'L' (year has none)
  column: RangeColumn  // dedicated Listing column this facet reads/writes
}
export type FacetDef = {
  key: string
  label: string
  labelVi: string
  // How it renders: 'toggle' = segmented button group (short enums — gear, fuel);
  // 'select' = dropdown (longer lists — color); 'range' = numeric slider + min/max
  // filter over `range.column`. Default 'select'.
  kind?: 'toggle' | 'select' | 'range'
  range?: RangeMeta // required when kind === 'range'
  // Restrict this facet to certain subcategory slugs (e.g. cc engine for motorbikes
  // vs litre engine for cars). Absent = applies to every subcategory in the category.
  subcats?: string[]
  // NOT required to publish. The post wizard requires every non-range facet of the
  // chosen subcategory before it will publish (that IS the gate — see isRequiredFacet),
  // which is right for "condition"/"transmission" but wrong for a facet that only
  // describes ONE kind of listing inside a shared subcategory: services/visa-legal
  // holds work-permit and tax listings as well as e-visa products, and an ordinary
  // seller must not be blocked by a chip that means nothing for their service.
  // Standing owner policy is maximum posting leniency at launch — mark such a facet
  // optional rather than narrowing the subcategory. Absent/false = required as before.
  optional?: boolean
  // The mirror image of `subcats`: applies everywhere in the category EXCEPT these
  // subcategories. Use it when a facet is right for almost the whole category and
  // meaningless in one corner of it — listing the other dozen subcategories in
  // `subcats` instead would silently drop each new subcategory out of the facet.
  excludeSubcats?: string[]
  // DERIVED, never asked. The value is computed server-side from something the app
  // already knows, so the wizard must not render a chip for it and it can never gate
  // publishing — but it is still a real facet for FILTERING, and sanitizeAttributes
  // still whitelists its key, so browse keeps working.
  derived?: boolean
  /**
   * FILTER-ONLY: the facet narrows browse but is never a property OF a listing — nothing stores it in
   * `attributes`, the post forms never ask for it, the PDP never prints it, and /api/categories (the
   * native apps' post schema) does not list it. Today only `posted`, which filters `postedAt`
   * (src/lib/posted-filter.ts). Always set `derived` with it, so the wizard's own filter skips it too.
   */
  filterOnly?: boolean
  /**
   * PLACE NAMES: the options are places (cover-lesson areas), rendered as their own English or Vietnamese
   * name and never sent through `tr()` — a district is never machine-translated (PlaceName's rule).
   * ⚠️ Except an option marked `word` (below): every place-name reader goes through facetOptionLabel
   * (src/components/marketplace/facet-chip-label.ts), which applies both rules.
   */
  placeNames?: boolean
  /**
   * MULTI-SELECT, AND-ED (GoPlus partnership, owner 2026-10-19: "add more filter chips so they can search one with no
   * landlord, with car access etc"). A renter who wants "No live-in landlord" AND "Car access" picks both chips of ONE
   * facet; the value travels as a comma list in canonical (taxonomy) order, `attr_amenities=no-landlord,car-alley`, and
   * a row must carry EVERY picked value. The ONE reading of that list is src/lib/multi-facet.ts — the feed and the
   * saved-search alert (attr-match.ts attrWhere), the chip counts (attrMatcher, and facet-counts.ts counting each
   * option as "the rows this tap would leave"), the Filter panel's toggles, the explorer's URL round-trip and its
   * active chips all go through it, so no reader can split the list differently. Unknown parts are dropped, never an
   * error. Only for a multi-valued facet stored in `facetTokens` — a facet a human answers once (bedrooms) stays
   * single-select, where a second pick could only ever empty the feed.
   * ⛔ A multi facet the POST FORM ASKS (not `derived` — amenities since 2026-10-20) is written from a seller's picks by
   * multi-facet.ts sellerFacetTokens ONLY: the facet's own option values, never in `attributes`, other tokens untouched.
   */
  multi?: boolean
  /**
   * `orMore` marks an OPEN-ENDED top bucket ("6+"): the chip matches its own stored value AND every
   * larger count — see `attrNeedles` in src/lib/attr-match.ts, which the feed filter and the chip
   * counts both read, so the count and the tap cannot disagree about what "6+" means.
   * `word` (teacher onboarding redesign, 2026-10-08) marks an option of a `placeNames` facet that is a WORD, not a
   * place — "Can teach in"'s Online and "Will move anywhere". Its label goes through `tr()` like any other copy, so
   * the nine machine-translated languages translate it (it is a literal here, so gen-ui-strings harvests it); a
   * place beside it stays its own name.
   */
  options: { value: string; label: string; labelVi: string; orMore?: boolean; word?: boolean }[]
}

/** A facet the post wizard BLOCKS PUBLISH on. Range facets (year/mileage/engine) were
 *  never part of the gate — they have a value at every position of the slider — and an
 *  `optional` facet opts out by declaration. One predicate, used by the wizard's
 *  completeness checklist AND its red-flagging, so the two can never disagree. */
export function isRequiredFacet(f: FacetDef): boolean {
  return f.kind !== 'range' && !f.optional && !f.derived
}

/** Facets the POST WIZARD shows as chips. `derived` ones are computed from the account,
 *  so asking would be redundant at best and contradictory at worst (a seller could tick
 *  "Individual" on a registered business account). They stay in facetsFor() because
 *  browse still filters on them.
 *  ⚠️ The e-visa product chips (entry type, speed) are asked of EVERY poster since 2026-10-14: the owner opened the
 *  e-Visa subcategory to anyone on both editions ("Anyone posts, live after check"), which retired O-34's rule that only
 *  an official partner was asked them on eno.vn. */
export function askableFacetsFor(categorySlug: string, subcategorySlug?: string | null): FacetDef[] {
  return facetsFor(categorySlug, subcategorySlug).filter((f) => !f.derived)
}

/** A listing's attributes as a plain object — the JSON string a row stores, or the object a client
 *  sends; null when it is neither (absent, junk, an array). A fresh object for a string input.
 *  Exported for src/lib/provider-licence.ts (2026-10-14), which reads the two licence keys the same way. */
export function attributeBag(attributes: unknown): Record<string, unknown> | null {
  let bag: unknown = attributes
  if (typeof bag === 'string') {
    try { bag = JSON.parse(bag) } catch { return null }
  }
  return bag && typeof bag === 'object' && !Array.isArray(bag) ? (bag as Record<string, unknown>) : null
}

// Newest selectable model year — current year + 1 (dealers list next-year models).
const MAX_YEAR = new Date().getFullYear() + 1

/**
 * ROOM COUNTS (bedrooms, bathrooms, floors) — 1, 2, 3, 4, 5 exactly, then an open-ended `6+`.
 *
 * ⛔ THE TOP BUCKET USED TO BE `3+` AND IT WAS A CLAMP, NOT A LABEL. Every importer wrote
 * `Math.min(beds, 3)`, so '3' meant "three or more" in storage while a buyer read "3 BR"; a
 * 4-bedroom house and a 9-bedroom villa were indistinguishable. Owner, 2026-09-25: "divide more …
 * not just 3+ go up to 6+". Measured on production the same day from the "Bedrooms: N" fact line
 * every imported rental carries: apartments 1-5 and 6+ all have rows, houses peak at FOUR bedrooms
 * (776) — the bucket the old clamp hid.
 * ⚠️ EACH EXACT BUCKET IS EXACT, AND `6+` IS ≥6 BY PREDICATE, NOT BY LUCK. Writers store the count
 * through `roomCountValue` (clamped at the top bucket, so storage stays inside this vocabulary), and
 * the filter additionally matches every larger stored count (`orMore`, src/lib/attr-match.ts) — a
 * row some older writer stored as '7' is still a 6+ row.
 * ⚠️ OLD LINKS: `attr_bedrooms=3` was the "3+" chip; it is now the exact "3" chip. `3+` / `3plus`
 * are also accepted and mean ≥3 (attr-match.ts), so a hand-written "N+" link filters as it reads.
 */
export const ROOM_COUNT_TOP = 6
// ⚠️ SPELLED OUT, NOT GENERATED: scripts/gen-ui-strings.mjs harvests `label: '…'` literals from this
// file for the machine-translated languages, and a label built in a loop is invisible to it.
const BEDROOM_COUNT_OPTIONS: FacetDef['options'] = [
  { value: '1', label: '1 BR', labelVi: '1 PN' },
  { value: '2', label: '2 BR', labelVi: '2 PN' },
  { value: '3', label: '3 BR', labelVi: '3 PN' },
  { value: '4', label: '4 BR', labelVi: '4 PN' },
  { value: '5', label: '5 BR', labelVi: '5 PN' },
  { value: '6', label: '6+ BR', labelVi: '6+ PN', orMore: true },
]
const ROOM_COUNT_OPTIONS: FacetDef['options'] = [
  { value: '1', label: '1', labelVi: '1' },
  { value: '2', label: '2', labelVi: '2' },
  { value: '3', label: '3', labelVi: '3' },
  { value: '4', label: '4', labelVi: '4' },
  { value: '5', label: '5', labelVi: '5' },
  { value: '6', label: '6+', labelVi: '6+', orMore: true },
]

/**
 * The stored facet value for a room count: '1'…'6', the top bucket absorbing everything above it,
 * or null when there is no positive count. ⛔ A MISSING COUNT IS NOT A STUDIO — absent or 0 stays
 * null (no attribute), never '0'; the importers' own notes record 446 offices once filed as studios.
 */
export function roomCountValue(n: unknown): string | null {
  const v = typeof n === 'string' ? Number(n.trim()) : n
  if (typeof v !== 'number' || !Number.isFinite(v) || v < 1) return null
  return String(Math.min(Math.floor(v), ROOM_COUNT_TOP))
}

/**
 * `attributes` JSON for an imported home: the bedroom and bathroom facets, each omitted when
 * unknown, or null when neither is known. One helper for every importer so the stored shape (and
 * its clamp) cannot differ by source.
 */
export function roomAttributes(r: { bedrooms?: unknown; bathrooms?: unknown }): string | null {
  const out: Record<string, string> = {}
  const beds = roomCountValue(r.bedrooms)
  const baths = roomCountValue(r.bathrooms)
  if (beds) out.bedrooms = beds
  if (baths) out.bathrooms = baths
  return Object.keys(out).length ? JSON.stringify(out) : null
}

// ── Subcategories ────────────────────────────────────────────────────────────
export type SubcatDef = {
  slug: string
  name: string
  nameVi: string
  /** lucide icon name (resolved via CategoryIcon) — every subcat has one. */
  icon: string
  keywords: string[]
}

// ── Categories ───────────────────────────────────────────────────────────────
/**
 * Categories nobody POSTS into: their rows are written by a dedicated flow (teachers → the teacher
 * form). They stay in TAXONOMY for browse, filters and SEO, but every posting and classification
 * surface — the post wizard, /api/categories, AI classify / visual search / concierge, and the
 * create/update cores — must skip them. Use `isPostableCategory` rather than naming the slug.
 */
export const NON_POSTING_CATEGORIES: ReadonlySet<string> = new Set(['teachers'])
export function isPostableCategory(slug: string | null | undefined): boolean {
  return !!slug && !NON_POSTING_CATEGORIES.has(slug)
}
export type CategoryDef = {
  slug: string
  name: string
  nameVi: string
  icon: string // lucide icon name (must be registered in category-icons.tsx)
  color: CategoryColor // cosmetic — all collapse to the single brand blue
  description: string
  types: ListingType[] // intents valid for this category (drives wizard + filters)
  subcategories: SubcatDef[]
  facets: FacetDef[]
}

// Exported for the facet bar's quick "Condition" pill, which also offers it on the "all" browse state (no category).
// The post form asks three words (listing-condition.ts CONDITION_CHOICES); like_new counts as 'new' here.
export const CONDITION_FACET: FacetDef = {
  key: 'condition',
  label: 'Condition',
  labelVi: 'Tình trạng',
  kind: 'toggle',
  options: [
    { value: 'new', label: 'New / Like new', labelVi: 'Mới / Như mới' },
    { value: 'used', label: 'Used', labelVi: 'Đã dùng' },
  ],
}
const COND = CONDITION_FACET

// ── Visa products ────────────────────────────────────────────────────────────
// A Vietnam e-Visa service is sold as an ORDINARY listing: one product = one entry
// type at one processing speed, priced by whoever posts it on Listing.price. These
// two coordinates are where such a listing lives.
export const VISA_CATEGORY_SLUG = 'services'
export const VISA_SUBCATEGORY_SLUG = 'visa-legal'

/** Is this category+subcategory the slot an e-visa PRODUCT is sold from — the e-Visa subcategory? Says nothing
 *  about WHO posted it. Since 2026-10-14 the slot is e-visa only: work-permit, tax and legal services have their own
 *  subcategory, `legal-permits` (Legal & permits). */
export function isVisaProductSlot(categorySlug: string, subcategorySlug?: string | null): boolean {
  return categorySlug === VISA_CATEGORY_SLUG && subcategorySlug === VISA_SUBCATEGORY_SLUG
}

/**
 * ⛔ THE LICENCE AISLES (owner, 2026-10-14: "Check them too"): e-Visa AND Legal & permits. Both are conditional
 * services under the /prohibited page's rule, so a listing in either is shown only after eno's team has checked the
 * provider's licence (licenceCheckHold below; the values and the stamp in src/lib/provider-licence.ts and
 * src/lib/licence-stamp.ts). The SQL guards (licenceClearedWhere / licenceClearedSql) spell the same two slugs.
 * ⚠️ NOT isVisaProductSlot: that one still means "an e-visa PRODUCT is sold here" (the entry-type and speed chips, the
 * desk's catalogue), which Legal & permits is not.
 */
export const LICENCE_CHECK_SUBCATEGORIES = ['visa-legal', 'legal-permits'] as const

/** Is this category+subcategory one of the licence aisles (LICENCE_CHECK_SUBCATEGORIES)? Says nothing about WHO posted. */
export function isLicenceCheckSlot(categorySlug: string, subcategorySlug?: string | null): boolean {
  return categorySlug === VISA_CATEGORY_SLUG && (LICENCE_CHECK_SUBCATEGORIES as readonly string[]).includes(subcategorySlug ?? '')
}

/**
 * The marketplace edition's own CATEGORY descriptions, where it has one. O-34 (2026-09-30) began this to keep visa
 * wording out of eno.vn's chrome; the owner reversed that for the e-Visa subcategory on 2026-10-14 (both editions,
 * anyone posts), so `services` reads the canonical text again. tickets-travel keeps its own: visa runs are still not
 * offered for posting on eno.vn (POST_HIDDEN_ON_MARKETPLACE).
 * ⚠️ READ THROUGH categoryDescriptionFor(), NEVER BAKED INTO TAXONOMY. Unlike the subcategory names,
 * `description` is DATA: scripts/sync-categories.ts writes it into Category.description in the ONE
 * database both editions share, so an edition-dependent value there would flip with whichever env last
 * ran the sync. TAXONOMY keeps the canonical text; each edition applies its own at read time.
 */
export const MARKETPLACE_CATEGORY_DESCRIPTIONS: Readonly<Record<string, string>> = {
  'tickets-travel': 'Event tickets, tours & experiences, and transport.',
}

/** The description this edition shows for a category: the marketplace's own where it has one
 *  (MARKETPLACE_CATEGORY_DESCRIPTIONS), else the canonical one (TAXONOMY / Category.description). */
export function categoryDescriptionFor(slug: string, canonical: string | null | undefined, marketplace: boolean = IS_MARKETPLACE): string | null {
  return (marketplace ? MARKETPLACE_CATEGORY_DESCRIPTIONS[slug] : undefined) ?? canonical ?? null
}

/**
 * The two things eno.vn SELLS, pinned to the head of the home category grid.
 *
 * ⚠️ WHY THESE NEED NAMING AT ALL. Measured 2026-07-28: `/` took 570 page views in seven days
 * and `/vietnam-evisa` took ZERO. The products were never actually unreachable — the grid is
 * ordered by real demand and `services` already sat SECOND (electronics 303, services 106), and
 * the business rail already carried the desk. What was missing was a NAME: nobody scanning
 * category tiles reads "Services" as "Vietnam e-Visa", and the trip planner had no tile at all.
 *
 * ⚠️ NO BESPOKE CHROME, DELIBERATELY. A previous attempt built a visa pricing table plus an admin
 * grid and threw it away, because a visa service is an ORDINARY LISTING whose type and speed are
 * taxonomy facets. So the e-Visa entry is a FILTER, not a route: it applies
 * ?category=services&subcategory=visa-legal and the ordinary explorer renders all 14 SKUs with
 * the visaEntryType/visaSpeed chips and vnd.ts prices that already exist. Verified against the
 * live API: that filter returns exactly 14. The trip planner is the one that is genuinely not a
 * listing — it is a tool — so it routes.
 *
 * ⚠️ THE HREF IS DERIVED FROM THE SLUG CONSTANTS ABOVE, never typed out, so it cannot drift from
 * the taxonomy the way the SEO landing pages did (two of them shipped pointing at `house-rentals`
 * and `motorbike-rentals`, neither of which is a real Category slug, and nothing caught it because
 * a wrong slug does not throw — it just renders an empty rail that looks like "no inventory yet").
 *
 * ⚠️ CalendarDays FOR THE TRIP TILE, NOT Map. `Map` is ALREADY on this screen: it is the area
 * selector inside the hero search pill (listings-explorer.tsx:1572), a few pixels above this grid.
 * Reusing the glyph would put one icon on one screen meaning two different things. Caught by a
 * reviewer; both icons are registered in category-icons.tsx.
 *
 * Shape mirrors INTENT_SHORTCUTS above, plus the kind/href pair the tile needs.
 */
/**
 * ⚠️ EMPTY ON THE MARKETPLACE EDITION. These two tiles read "Vietnam e-Visa" and "Trip planner" and
 * sit ABOVE THE FOLD on the most-crawled page of the site — the single most visible mention of an
 * unlicensed service on eno.vn, which is a licensed sàn TMĐT.
 *
 * ⚠️ GATED IN THE DATA, NOT AT THE RENDER SITE, and that is deliberate. The plan proposed wrapping
 * the `.map` in listings-explorer.tsx; gating here means the NEXT consumer of this constant is
 * covered too, without anyone remembering. It is exported, so "there is only one call site today" is
 * a fact with a short shelf life. It also keeps the change out of listings-explorer.tsx, a landmine
 * file whose pagination sentinel must never be touched incidentally.
 *
 * ⛔ THE SENTENCE THAT USED TO BE HERE WAS FALSE, AND IT WAS ONE ENV FLIP FROM PUTTING A TRIP
 * PLANNER ON eno.vn'S HOME PAGE. It claimed "`IS_SERVICES` is a build-time constant, so on a
 * marketplace build this is a literal `[]`" — but there was no `IS_SERVICES` in the expression at
 * all. The only thing emptying this was the `@/lib/edition-services-copy` ALIAS in next.config.ts,
 * and that alias is skipped whenever `MARKETPLACE_HOSTS_SERVICES` is on. The render site
 * (category-rail.tsx, via listings-explorer.tsx) is ungated too, so turning the flag on to host a
 * partner's visa CHAT would also have shipped "Vietnam e-Visa" and "Trip planner" tiles above the
 * fold on the most-crawled page on the site — the second while itineraries are deliberately off.
 *
 * ⚠️ A GATE DECIDES WHAT RENDERS; AN ALIAS DECIDES WHAT SHIPS. Both are wanted, and they are not
 * substitutes: the alias keeps the words out of the artifact, this keeps the tiles off the page
 * even in a build where the alias is not applied. The repo has been bitten by treating either one
 * as sufficient — see the note on the visa-start alias in next.config.ts.
 */
export const DESK_SHORTCUTS: {
  key: string; name: string; nameVi: string; icon: string; kind: 'filter' | 'route'; href: string
}[] = []
// ⛔ NO DESK TILES ON EITHER EDITION SINCE 2026-09-13 — owner, pointing at the "Vn e-Visa" and "Trip
// planner" tiles: "also remove these 2 on eno.forum too". The visa desk stays reachable from its
// listings and the footer's e-Visa link; /itinerary still works.

// Entry-type copy. The VALUES and their order come from VISA_ENTRY_TYPES (the engine's
// own union), so a new entry type is a TYPE ERROR here instead of a chip that silently
// never appears. Only two exist: src/lib/visa/schema.ts models entryType alone, over one
// window (MAX_EVISA_VALIDITY_DAYS = 90) — 90-day is implied by both options, so don't
// invent other validities here.
const VISA_ENTRY_TYPE_COPY: Record<(typeof VISA_ENTRY_TYPES)[number], { label: string; labelVi: string }> = {
  single: { label: 'Single entry', labelVi: 'Nhập cảnh một lần' },
  multiple: { label: 'Multiple entry', labelVi: 'Nhập cảnh nhiều lần' },
}
const VISA_ENTRY_TYPE_OPTIONS = VISA_ENTRY_TYPES.map((value) => ({ value, ...VISA_ENTRY_TYPE_COPY[value] }))

// Processing-speed copy is DERIVED, never restated: src/lib/visa/speed.ts owns both the
// codes and their wording (see the ⚠️ block at the top of that file). Restating them here
// is what let 'Normal processing' and 'Standard' drift apart while the buyer's chip and
// the operator's tier claimed to be the same thing — and a restated VALUE would be worse
// still: parseVisaSpeedCode() only accepts these seven, so a rename in one file alone
// would make every already-posted product unresolvable and therefore unsellable.
// ⚠️ scripts/gen-ui-strings.mjs harvests EN copy out of THIS file by regex, so these seven
// labels are no longer harvested — the script needs src/lib/visa/speed.ts added to that
// block (it would also pick up the turnaround copy, which has never been harvested).
const VISA_SPEED_OPTIONS = VISA_SPEED_CODES.map((code) => ({
  value: code,
  label: VISA_SPEED_SPECS[code].label,
  labelVi: VISA_SPEED_SPECS[code].labelVi,
}))

/**
 * Apparel sizes — SHARED by `fashion-beauty` and `sports` (and kids' clothing), because a shopper
 * who filters "M" in one aisle and "M" in the next must be filtering the same thing. Two copies of
 * this list is exactly how that stops being true.
 */
const APPAREL_SIZE_OPTIONS = [
  { value: 'xs-s', label: 'XS–S', labelVi: 'XS–S' },
  { value: 'm', label: 'M', labelVi: 'M' },
  { value: 'l', label: 'L', labelVi: 'L' },
  { value: 'xl-up', label: 'XL+', labelVi: 'XL+' },
  { value: 'free-size', label: 'Free size', labelVi: 'Free size' },
]

/**
 * Shoe sizes, EU — shared by `fashion-beauty` › shoes, `sports` › sports-shoes and `baby-kids` ›
 * kids-shoes.
 *
 * ⚠️ `free-size` IS FOOTWEAR THAT HAS NO SIZE: insoles, heel wedges, shoe care, laces, stretchers.
 * Owner, 2026-09-07, from the shoes filter: *"there are footwear products that fit all sizes add 1
 * extra sizing unit to select for products that fit all sized"* — sent with
 * `/?category=fashion-beauty&subcategory=shoes` open over two trimmable insole listings, both of
 * which had had to pick an EU number that was simply untrue.
 *
 * ⚠️ `free-size`, NOT `one-size`, AND LAST RATHER THAN FIRST — both copied from the apparel `size`
 * facet above, which already answers exactly this question with exactly this value. Two sibling
 * facets answering "no particular size" with different values would be the kind of drift nobody
 * notices until a query has to know about both. "Free size" is also the term Vietnamese retail uses.
 *
 * ⚠️ IT IS AN EQUALITY BUCKET, NOT A WILDCARD, and that is worth knowing before someone calls it a
 * bug. Facet values are matched exactly (feed-query.ts), so a free-size insole does NOT appear under
 * `EU 40` — same as a free-size dress not appearing under `M`. Consistent with every other facet in
 * the app; making it match every numeric size would be a filtering change, not a taxonomy one.
 *
 * ⚠️ EU ONLY, AND IMPORTED CATALOGUES ARE CONVERTED INTO IT. SuperSports publishes US and UK sizes;
 * src/lib/supersports-taxonomy.ts converts them with a gender-aware chart and declines to guess when
 * the system is not a shoe system at all. A second set of US chips would split the same inventory
 * across two filters.
 */
const SHOE_SIZE_OPTIONS = [
  { value: 'eu-35', label: 'EU 35', labelVi: '35' },
  { value: 'eu-36', label: 'EU 36', labelVi: '36' },
  { value: 'eu-37', label: 'EU 37', labelVi: '37' },
  { value: 'eu-38', label: 'EU 38', labelVi: '38' },
  { value: 'eu-39', label: 'EU 39', labelVi: '39' },
  { value: 'eu-40', label: 'EU 40', labelVi: '40' },
  { value: 'eu-41', label: 'EU 41', labelVi: '41' },
  { value: 'eu-42', label: 'EU 42', labelVi: '42' },
  { value: 'eu-43', label: 'EU 43', labelVi: '43' },
  { value: 'eu-44-plus', label: 'EU 44+', labelVi: '44+' },
  { value: 'free-size', label: 'Free size', labelVi: 'Free size' },
]

// Shared colour palette — used by several product categories.
const COLOR_OPTIONS = [
  { value: 'black', label: 'Black', labelVi: 'Đen' },
  { value: 'white', label: 'White', labelVi: 'Trắng' },
  { value: 'grey', label: 'Grey / Silver', labelVi: 'Xám / Bạc' },
  { value: 'red', label: 'Red', labelVi: 'Đỏ' },
  { value: 'blue', label: 'Blue', labelVi: 'Xanh dương' },
  { value: 'green', label: 'Green', labelVi: 'Xanh lá' },
  { value: 'neutral', label: 'Beige / Gold', labelVi: 'Be / Vàng' },
  { value: 'other', label: 'Other', labelVi: 'Khác' },
]

export const TAXONOMY: CategoryDef[] = [
  // 1 ── VEHICLES ─────────────────────────────────────────────────────────────
  {
    slug: 'vehicles',
    name: 'Vehicles',
    nameVi: 'Xe cộ',
    icon: 'CarFront',
    color: 'sky',
    description: 'Buy or sell motorbikes, bicycles, cars, e-bikes, parts & gear. (To rent, see the Rentals category.)',
    types: ['sell', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'motorbike', name: 'Motorbike', nameVi: 'Xe máy', icon: 'Gauge', keywords: ['motorbike', 'scooter', 'vision', 'airblade', 'air blade', 'lead', 'sh', 'vespa', 'xe ga', 'tay ga', 'manual', 'wave', 'sirius', 'exciter', 'winner', 'xe máy', 'xe số', 'côn tay'] },
      { slug: 'bicycle', name: 'Bicycle', nameVi: 'Xe đạp', icon: 'Bike', keywords: ['bicycle', 'bike', 'mountain bike', 'road bike', 'xe đạp'] },
      { slug: 'car', name: 'Car', nameVi: 'Ô tô', icon: 'Car', keywords: ['car', 'ô tô', 'sedan', 'suv', 'toyota', 'honda civic', 'mazda'] },
      { slug: 'ebike-scooter', name: 'E-bike', nameVi: 'Xe điện', icon: 'Zap', keywords: ['e-bike', 'ebike', 'electric', 'vinfast', 'xe điện'] },
      { slug: 'parts-gear', name: 'Parts', nameVi: 'Phụ tùng', icon: 'Wrench', keywords: ['helmet', 'parts', 'tire', 'phụ tùng', 'mũ bảo hiểm', 'nón'] },
      { slug: 'vehicle-other', name: 'Other', nameVi: 'Khác', icon: 'Truck', keywords: ['truck', 'van', 'boat', 'trailer', 'xe tải', 'xe van', 'thuyền', 'khác'] },
    ],
    facets: [
      // Precise, draggable numeric specs (slider + type-in). Engine is subcategory-
      // aware: cc for motorbikes, LITRES (0.1 steps) for cars. Year & mileage exact.
      { key: 'year', label: 'Year', labelVi: 'Đời xe', kind: 'range', options: [],
        range: { min: 1990, max: MAX_YEAR, step: 1, column: 'year' } },
      // xe.chotot's #1 motorbike facet — a filter now, not a subcategory split.
      { key: 'bikeType', label: 'Bike type', labelVi: 'Loại xe', kind: 'toggle',
        subcats: ['motorbike'], options: [
        { value: 'scooter', label: 'Scooter', labelVi: 'Tay ga' },
        { value: 'semi-auto', label: 'Semi-auto', labelVi: 'Xe số' },
        { value: 'clutch', label: 'Clutch', labelVi: 'Tay côn' },
      ] },
      { key: 'transmission', label: 'Transmission', labelVi: 'Hộp số', kind: 'toggle',
        subcats: ['car'], options: [
        { value: 'automatic', label: 'Automatic', labelVi: 'Số tự động' },
        { value: 'manual', label: 'Manual', labelVi: 'Số sàn' },
      ] },
      { key: 'fuel', label: 'Fuel', labelVi: 'Nhiên liệu', kind: 'toggle',
        subcats: ['car'], options: [
        { value: 'petrol', label: 'Petrol', labelVi: 'Xăng' },
        { value: 'diesel', label: 'Diesel', labelVi: 'Dầu' },
        { value: 'hybrid', label: 'Hybrid', labelVi: 'Hybrid' },
        { value: 'electric', label: 'Electric', labelVi: 'Điện' },
      ] },
      // Uniquely-Vietnamese trust/price axis (bonbanh + chotot first-class filter).
      { key: 'origin', label: 'Origin', labelVi: 'Xuất xứ', kind: 'toggle',
        subcats: ['motorbike', 'car'], options: [
        { value: 'domestic', label: 'Assembled VN', labelVi: 'Lắp ráp trong nước' },
        { value: 'imported', label: 'Imported', labelVi: 'Nhập khẩu' },
      ] },
      { key: 'mileage', label: 'Mileage', labelVi: 'Số km đã đi', kind: 'range', options: [],
        range: { min: 0, max: 300000, step: 1000, unit: 'km', column: 'mileageKm' } },
      { key: 'bodyType', label: 'Body type', labelVi: 'Kiểu dáng', subcats: ['car'], options: [
        { value: 'sedan', label: 'Sedan', labelVi: 'Sedan' },
        { value: 'suv-crossover', label: 'SUV/Crossover', labelVi: 'SUV / Crossover' },
        { value: 'hatchback', label: 'Hatchback', labelVi: 'Hatchback' },
        { value: 'pickup', label: 'Pickup', labelVi: 'Bán tải' },
        { value: 'minivan-mpv', label: 'MPV/Minivan', labelVi: 'Minivan (MPV)' },
        { value: 'van', label: 'Van', labelVi: 'Van' },
        { value: 'coupe', label: 'Coupe', labelVi: 'Coupe (2 cửa)' },
        { value: 'convertible', label: 'Convertible', labelVi: 'Mui trần' },
        { value: 'wagon', label: 'Wagon', labelVi: 'Wagon' },
      ] },
      { key: 'engineCc', label: 'Engine', labelVi: 'Phân khối', kind: 'range', options: [],
        subcats: ['motorbike'],
        range: { min: 50, max: 1500, step: 5, unit: 'cc', column: 'engineCc' } },
      { key: 'engineL', label: 'Engine', labelVi: 'Dung tích', kind: 'range', options: [],
        subcats: ['car'],
        range: { min: 0.8, max: 6.0, step: 0.1, unit: 'L', column: 'engineL' } },
      { key: 'color', label: 'Color', labelVi: 'Màu sắc', options: COLOR_OPTIONS },
    ],
  },

  // ★ RENTALS (tourists & expats) ──────────────────────────────────────────────
  // The ONE place anything is rented. Tourists/expats look for "rent a bike",
  // "rent an apartment", "hotel" as nouns — not "Vehicles → filter Rent". So every
  // rental (transport + homes + short stays) lives here, intent always `rent`, with
  // the KeyRound 🔑 icon + "Cho thuê" (literally "for rent") as the visual signal.
  // Vehicles & Property are therefore BUY/SELL-ONLY — clean, non-overlapping split.
  {
    slug: 'rentals',
    name: 'Rentals',
    nameVi: 'Cho thuê',
    icon: 'KeyRound',
    color: 'sky',
    description: 'Rent — never buy. Motorbikes, cars, bicycles, e-bikes, plus apartments, houses, rooms, hotels & serviced stays. By the day, week or month. Built for tourists & expats.',
    types: ['rent', 'wanted'],
    subcategories: [
      /**
       * ⛔ ORDERED 58.COM-STYLE SINCE 2026-09-18 — owner: "make rentals follow 58.com hierarchy".
       * 58 opens its rent desk on WHERE YOU LIVE and works outward: whole places first, then the
       * shared and short-stay shapes, then commercial space, with vehicle hire last (58 keeps that
       * in another desk entirely; this marketplace deliberately keeps every rental in one place —
       * see the category note above — so it becomes the tail rather than a separate category).
       * ⚠️ NOT ONE SLUG CHANGED, and that is the point: `Listing.subcategorySlug` rows in production
       * point at these strings, so a rename is a data migration. This is an ORDER change, and the
       * chip plate renders taxonomy order now (category-rail.tsx), so this list IS the hierarchy the
       * visitor sees. Keep new entries in their group.
       */
      // Homes — a whole place first, then the shared shapes (58: 整租 before 合租).
      { slug: 'apartment-rental', name: 'Apartment', nameVi: 'Căn hộ', icon: 'Building2', keywords: ['apartment rental', 'rent apartment', 'condo for rent', 'apartment for rent', 'thuê căn hộ', 'thuê chung cư'] },
      { slug: 'house-rental', name: 'House', nameVi: 'Nhà', icon: 'House', keywords: ['house rental', 'rent house', 'villa for rent', 'townhouse for rent', 'thuê nhà', 'thuê nhà nguyên căn', 'thuê biệt thự'] },
      { slug: 'room-rental', name: 'Room', nameVi: 'Phòng trọ', icon: 'BedSingle', keywords: ['room rental', 'rent room', 'roommate', 'shared room', 'thuê phòng', 'phòng trọ', 'ở ghép'] },
      // Short stays — the tourist/just-arrived end of the same axis (58: 短租).
      { slug: 'hotel-short-stay', name: 'Hotel', nameVi: 'Khách sạn', icon: 'Hotel', keywords: ['hotel', 'hostel', 'guesthouse', 'short stay', 'short-term stay', 'nightly', 'airbnb', 'khách sạn', 'nhà nghỉ', 'lưu trú ngắn hạn'] },
      { slug: 'homestay-serviced', name: 'Homestay', nameVi: 'Homestay', icon: 'ConciergeBell', keywords: ['homestay', 'serviced apartment', 'service apartment', 'furnished stay', 'căn hộ dịch vụ'] },
      // Commercial space (58: 商铺 / 写字楼).
      { slug: 'office-rental', name: 'Office', nameVi: 'Mặt bằng', icon: 'Store', keywords: ['office rental', 'commercial space', 'retail space', 'shopfront', 'mặt bằng', 'văn phòng cho thuê', 'thuê mặt bằng'] },
      // Vehicle hire — last, and the one group 58 would put in a different desk.
      { slug: 'motorbike-rental', name: 'Motorbike', nameVi: 'Xe máy', icon: 'Gauge', keywords: ['motorbike rental', 'scooter rental', 'rent a bike', 'bike rental', 'rent motorbike', 'vision', 'airblade', 'air blade', 'wave', 'monthly bike', 'thuê xe máy', 'thuê xe ga', 'thuê xe số'] },
      { slug: 'car-rental', name: 'Car', nameVi: 'Ô tô', icon: 'CarFront', keywords: ['car rental', 'rent a car', 'self drive', 'self-drive', 'with driver', 'car hire', 'thuê ô tô', 'thuê xe hơi', 'thuê xe tự lái', 'thuê xe có tài'] },
      { slug: 'bicycle-rental', name: 'Bicycle', nameVi: 'Xe đạp', icon: 'Bike', keywords: ['bicycle rental', 'bike hire', 'rent bicycle', 'thuê xe đạp'] },
      { slug: 'ebike-rental', name: 'E-bike', nameVi: 'Xe điện', icon: 'Zap', keywords: ['e-bike rental', 'ebike rental', 'electric scooter rental', 'thuê xe điện'] },
    ],
    facets: [
      // Owner, 2026-10-02: "we need recency filter when property was posted up to 7 days". Filters
      // `postedAt` (src/lib/posted-filter.ts), not `attributes`. On every rentals view EXCEPT vehicle
      // hire — on the whole-category view it narrows every row, cars included, which is what a buyer
      // asking for "posted this week" means; `excludeSubcats` (not `subcats`) is what keeps it there,
      // since facetsFor() drops a `subcats` facet when no subcategory is chosen.
      // ⚠️ VI "Ngày đăng" (posting date), NOT "Đăng tin": that phrase is the "post an ad" button, and a
      // buyer would read the heading as an action (a reviewer's catch). Options read as one series.
      { key: 'posted', label: 'Posted', labelVi: 'Ngày đăng', kind: 'toggle', derived: true, filterOnly: true,
        excludeSubcats: ['motorbike-rental', 'car-rental', 'bicycle-rental', 'ebike-rental'], options: [
        { value: '1d', label: 'Last 24 hours', labelVi: 'Trong 24 giờ' },
        { value: '3d', label: 'Last 3 days', labelVi: 'Trong 3 ngày' },
        { value: '7d', label: 'Last 7 days', labelVi: 'Trong 7 ngày' },
      ] },
      { key: 'rentalPeriod', label: 'Rental period', labelVi: 'Kỳ thuê', kind: 'toggle', options: [
        { value: 'hourly', label: 'Hourly', labelVi: 'Theo giờ' },
        { value: 'daily', label: 'Daily', labelVi: 'Theo ngày' },
        { value: 'weekly', label: 'Weekly', labelVi: 'Theo tuần' },
        { value: 'monthly', label: 'Monthly', labelVi: 'Theo tháng' },
        { value: 'long-term', label: 'Long term', labelVi: 'Dài hạn' },
      ] },
      // batdongsan/nhatot rank Diện tích right after price on rent panels too.
      // ⚠️ "Size", NOT "Area" (E-FILTER-SHEET, 2026-09-29): the toolbar's LOCATION pill is "Area" /
      // "Khu vực", so the Filter panel offered two different "Area"s in English. Vietnamese already
      // told them apart (Diện tích vs Khu vực). The PDP spec row and the post form read this label too.
      { key: 'areaM2', label: 'Size', labelVi: 'Diện tích', kind: 'range', options: [],
        subcats: ['apartment-rental', 'house-rental', 'room-rental', 'office-rental'],
        range: { min: 0, max: 500, step: 5, unit: 'm²', column: 'areaM2' } },
      { key: 'furnishing', label: 'Furnishing', labelVi: 'Nội thất', kind: 'toggle',
        subcats: ['apartment-rental', 'house-rental', 'room-rental', 'office-rental', 'homestay-serviced'], options: [
        { value: 'premium', label: 'Premium', labelVi: 'Nội thất cao cấp' },
        { value: 'fully', label: 'Furnished', labelVi: 'Nội thất đầy đủ' },
        { value: 'partly', label: 'Unfurnished', labelVi: 'Nhà trống' },
      ] },
      // Owner, 2026-09-30: "proper classification for apartments duplex studio with balcony". Filled
      // for imports by scripts/classify-apartment-rentals.ts from each source's OWN structured fields
      // (its property-type field, never a guess from size). ⚠️ STUDIO LIVES HERE, not as bedrooms=0:
      // sources list a studio as "1 bedroom", and rewriting that count would drop it out of the
      // 1-bedroom chip — the bedrooms Studio chip stays empty and so stays hidden (offeredKeys).
      { key: 'aptType', label: 'Apartment type', labelVi: 'Loại căn hộ', kind: 'toggle', optional: true,
        subcats: ['apartment-rental'], options: [
        { value: 'studio', label: 'Studio', labelVi: 'Studio' },
        { value: 'duplex', label: 'Duplex', labelVi: 'Duplex' },
        { value: 'penthouse', label: 'Penthouse', labelVi: 'Penthouse' },
        // "/ mini" because the sources file both under one type (Nhà Tốt: "Căn hộ dịch vụ, mini"); a
        // plain "Serviced" would promise housekeeping that a mini flat does not have.
        { value: 'serviced', label: 'Serviced / mini', labelVi: 'Dịch vụ / mini' },
        { value: 'officetel', label: 'Officetel', labelVi: 'Officetel' },
      ] },
      // MULTI-VALUED (a flat has a balcony AND a pool), so it is stored as `facetTokens` (src/lib/facet-tokens.ts), never
      // in `attributes` — core/listings.ts sanitizeAttributes drops every multi key.
      // ⛔ ASKED IN THE POST FORM SINCE 2026-10-20 (owner: "also add those filter chips when someone posts in our app") — the
      // web wizard, which the iOS/Android apps show too, and /api/categories (`multi` + `optional`). Until then it was
      // `derived` (importer-only). ⚠️ `optional`: never required to publish (standing leniency policy) — a seller who picks
      // none publishes exactly as before. A seller's picks reach `facetTokens` ONLY through multi-facet.ts sellerFacetTokens
      // (createListingCore / updateListingCore), which keeps nothing but THIS facet's own option values — no typed character
      // can become a token — and replaces only the `amenities:*` tokens. ⛔ Asked of a `rent` ad only, never a "Looking to
      // rent" one: the page lists amenities on a rent ad only, so a Wanted ad's picks would filter but show nowhere
      // (multi-facet.ts sellerMultiFacets, reviewer's catch 2026-10-20).
      // ⛔ MULTI-SELECT SINCE 2026-10-19 (`multi` above, src/lib/multi-facet.ts) — the GoPlus partnership brought every
      // room's own amenity list (23 keys, scripts/import-goplus.ts), and a renter narrows by several at once.
      // ORDER IS THE CHIP ORDER, AND THE FIRST TWO ARE GOPLUS'S OWN HEADLINE FILTERS: "Không chung chủ" (the landlord
      // does not live in the building) and "Hẻm xe hơi" (a car reaches the door) are what a renter in HCMC asks first,
      // so they lead, then the house rules, then what is in the room, then the building. VIETNAMESE IS GOPLUS'S OWN
      // WORDING (their site's labels), so a renter who searched there reads the same chip here.
      // ⚠️ VALUES ARE STORAGE: `balcony`, `pool`, `gym` and `pets` were written by the classifier before 2026-10-19
      // (src/lib/apartment-classify.ts) and keep their spelling; a value renamed here orphans every row holding it.
      // The PDP lists a row's amenities in this order with these labels (src/lib/rental-facts.ts).
      // ⛔ TWO WASHERS, NEVER ONE NEUTRAL ONE (reviewer's catch, 2026-10-20). GoPlus's `washer` is a BUILDING key — the
      // shared machine (goplus-listing.ts GOPLUS_BUILDING_WIDE_KEYS; 596 rooms carry it, measured that day) — and its
      // label states exactly that. Asked of a seller, it left a flat with its own machine a choice between skipping it and
      // claiming "shared", so `private-washer` sits beside it, in the words GoPlus's own staff type ("Máy giặt riêng").
      // Relabelling `washer` "Washing machine" instead would have dropped a true "shared" from 596 room pages.
      { key: 'amenities', label: 'Amenities', labelVi: 'Tiện ích', kind: 'toggle', optional: true, multi: true,
        subcats: ['apartment-rental'], options: [
        { value: 'no-landlord', label: 'No live-in landlord', labelVi: 'Không chung chủ' },
        { value: 'car-alley', label: 'Car access', labelVi: 'Hẻm xe hơi' },
        { value: 'free-hours', label: 'No curfew', labelVi: 'Giờ giấc tự do' },
        { value: 'pets', label: 'Pets allowed', labelVi: 'Cho nuôi thú cưng' },
        { value: 'private-wc', label: 'Private bathroom', labelVi: 'WC riêng' },
        { value: 'aircon', label: 'Air conditioning', labelVi: 'Máy lạnh' },
        { value: 'window', label: 'Window', labelVi: 'Cửa sổ' },
        { value: 'balcony', label: 'Balcony', labelVi: 'Ban công' },
        { value: 'kitchen', label: 'Kitchenette', labelVi: 'Kệ bếp' },
        { value: 'fridge', label: 'Fridge', labelVi: 'Tủ lạnh' },
        { value: 'private-washer', label: 'Private washing machine', labelVi: 'Máy giặt riêng' },
        { value: 'washer', label: 'Shared washing machine', labelVi: 'Máy giặt chung' },
        { value: 'water-heater', label: 'Water heater', labelVi: 'Máy nước nóng' },
        { value: 'bed', label: 'Bed and mattress', labelVi: 'Giường nệm' },
        { value: 'wardrobe', label: 'Wardrobe', labelVi: 'Tủ quần áo' },
        { value: 'mezzanine', label: 'Mezzanine loft', labelVi: 'Gác lửng' },
        { value: 'drying-yard', label: 'Drying area', labelVi: 'Sân phơi' },
        { value: 'wifi', label: 'Wi-Fi', labelVi: 'Wifi' },
        { value: 'elevator', label: 'Elevator', labelVi: 'Thang máy' },
        { value: 'fingerprint-lock', label: 'Fingerprint lock', labelVi: 'Khoá vân tay' },
        { value: 'security', label: '24/7 security', labelVi: 'An ninh 24/7' },
        { value: 'parking', label: 'Motorbike parking', labelVi: 'Chỗ để xe' },
        { value: 'ev-parking', label: 'E-bikes accepted', labelVi: 'Nhận xe điện' },
        { value: 'pool', label: 'Pool', labelVi: 'Hồ bơi' },
        { value: 'gym', label: 'Gym', labelVi: 'Phòng gym' },
      ] },
      // "Has video" (GoPlus's "Có video" filter, 2026-10-19). FILTER-ONLY like `posted`: it reads the `video` COLUMN
      // (src/lib/video-filter.ts — attr-match.ts turns it into `video IS NOT NULL`), never `attributes`. One option,
      // named like its facet, so the active chip reads "Has video", never "Has video: Has video" (facet-chip-label.ts).
      // ⚠️ KEY `hasVideo`, NOT `video` — the teachers category's "Intro video" facet owns `video` (a token, below).
      { key: 'hasVideo', label: 'Has video', labelVi: 'Có video', kind: 'toggle', derived: true, filterOnly: true,
        subcats: ['apartment-rental'], options: [
        { value: 'yes', label: 'Has video', labelVi: 'Có video' },
      ] },
      { key: 'bedrooms', label: 'Bedrooms', labelVi: 'Phòng ngủ', kind: 'toggle',
        subcats: ['apartment-rental', 'house-rental', 'room-rental'], options: [
        { value: '0', label: 'Studio', labelVi: 'Studio' },
        ...BEDROOM_COUNT_OPTIONS,
      ] },
      // ⚠️ OPTIONAL: a seller is never blocked on it (standing leniency policy). The importers fill
      // it from the source's own bathroom count (roomAttributes).
      { key: 'bathrooms', label: 'Bathrooms', labelVi: 'Số toilet', kind: 'toggle', optional: true,
        subcats: ['apartment-rental', 'house-rental', 'room-rental'], options: ROOM_COUNT_OPTIONS },
      // ONE key, TWO facets, because a car and a bike name their gearbox differently in Vietnamese:
      // a car is 'Số tự động' / 'Số sàn' (as Vehicles › Car says it), a bike 'Xe ga' / 'Côn tay'. The
      // stored values are the same, so filters, importers and the chip counts are unchanged; the
      // `subcats` lists are disjoint, so facetsFor() never returns both.
      { key: 'transmission', label: 'Transmission', labelVi: 'Hộp số', kind: 'toggle',
        subcats: ['car-rental'], options: [
        { value: 'automatic', label: 'Automatic', labelVi: 'Số tự động' },
        { value: 'manual', label: 'Manual', labelVi: 'Số sàn' },
      ] },
      { key: 'transmission', label: 'Transmission', labelVi: 'Hộp số', kind: 'toggle',
        subcats: ['motorbike-rental'], options: [
        { value: 'automatic', label: 'Automatic', labelVi: 'Tự động / Xe ga' },
        { value: 'manual', label: 'Manual', labelVi: 'Số / Côn tay' },
      ] },
      // Mioto-class car-rental sites lead with 4/5/7-chỗ.
      { key: 'seats', label: 'Seats', labelVi: 'Số chỗ', kind: 'toggle',
        subcats: ['car-rental'], options: [
        { value: '4', label: '4 seats', labelVi: '4 chỗ' },
        { value: '5', label: '5 seats', labelVi: '5 chỗ' },
        { value: '7', label: '7 seats', labelVi: '7 chỗ' },
        { value: '9plus', label: '9+ seats', labelVi: '9+ chỗ' },
      ] },
      { key: 'delivery', label: 'Delivery', labelVi: 'Giao nhận', kind: 'toggle',
        subcats: ['motorbike-rental', 'car-rental', 'bicycle-rental', 'ebike-rental'], options: [
        { value: 'delivered', label: 'Delivered to you', labelVi: 'Giao tận nơi' },
        { value: 'pickup', label: 'Self-pickup', labelVi: 'Tự đến lấy' },
      ] },
      { key: 'guests', label: 'Guests', labelVi: 'Số khách', kind: 'toggle',
        subcats: ['hotel-short-stay', 'homestay-serviced'], options: [
        { value: '1-2', label: '1–2', labelVi: '1–2 khách' },
        { value: '3-4', label: '3–4', labelVi: '3–4 khách' },
        { value: '5plus', label: '5+', labelVi: '5+ khách' },
      ] },
    ],
  },

  // 2 ── PROPERTY (buy/sell only) ──────────────────────────────────────────────
  // Real estate to BUY or SELL. Anything for rent (apartments, houses, rooms) lives
  // in the Rentals category instead — Property never carries the `rent` intent.
  {
    slug: 'property',
    name: 'Property',
    nameVi: 'Nhà đất',
    icon: 'Building2',
    color: 'teal',
    description: 'Apartments, houses, land, offices & retail — to buy or sell. (To rent a home, see the Rentals category.)',
    types: ['sell', 'wanted'],
    subcategories: [
      { slug: 'apartment', name: 'Apartment', nameVi: 'Căn hộ', icon: 'Building', keywords: ['apartment', 'condo', 'buy apartment', 'căn hộ', 'chung cư', 'mua căn hộ'] },
      { slug: 'house', name: 'House', nameVi: 'Nhà', icon: 'House', keywords: ['house', 'villa', 'townhouse', 'buy house', 'nhà nguyên căn', 'nhà phố', 'biệt thự', 'mua nhà'] },
      { slug: 'land', name: 'Land', nameVi: 'Đất', icon: 'LandPlot', keywords: ['land', 'plot', 'lot', 'đất', 'đất nền', 'lô đất', 'thổ cư'] },
      { slug: 'office-retail', name: 'Office', nameVi: 'Văn phòng', icon: 'Store', keywords: ['office', 'retail', 'commercial', 'shop', 'văn phòng', 'mặt bằng'] },
    ],
    facets: [
      // batdongsan ranks Diện tích co-equal with price — a true from–to range.
      { key: 'areaM2', label: 'Size', labelVi: 'Diện tích', kind: 'range', options: [],
        range: { min: 0, max: 2000, step: 10, unit: 'm²', column: 'areaM2' } },
      { key: 'bedrooms', label: 'Bedrooms', labelVi: 'Phòng ngủ', kind: 'toggle',
        subcats: ['apartment', 'house'], options: [
        { value: '0', label: 'Studio', labelVi: 'Studio' },
        ...BEDROOM_COUNT_OPTIONS,
      ] },
      { key: 'legalStatus', label: 'Legal status', labelVi: 'Pháp lý', kind: 'toggle', options: [
        { value: 'red-pink-book', label: 'Title deed', labelVi: 'Sổ đỏ / Sổ hồng' },
        { value: 'sale-contract', label: 'Sale contract', labelVi: 'Hợp đồng mua bán' },
        { value: 'pending-book', label: 'Deed pending', labelVi: 'Đang chờ sổ' },
        { value: 'other-papers', label: 'Other papers', labelVi: 'Giấy tờ khác' },
      ] },
      { key: 'direction', label: 'Direction', labelVi: 'Hướng nhà',
        subcats: ['apartment', 'house', 'land'], options: [
        { value: 'east', label: 'East', labelVi: 'Đông' },
        { value: 'west', label: 'West', labelVi: 'Tây' },
        { value: 'south', label: 'South', labelVi: 'Nam' },
        { value: 'north', label: 'North', labelVi: 'Bắc' },
        { value: 'northeast', label: 'Northeast', labelVi: 'Đông Bắc' },
        { value: 'southeast', label: 'Southeast', labelVi: 'Đông Nam' },
        { value: 'northwest', label: 'Northwest', labelVi: 'Tây Bắc' },
        { value: 'southwest', label: 'Southwest', labelVi: 'Tây Nam' },
      ] },
      { key: 'furnishing', label: 'Furnishing', labelVi: 'Nội thất', kind: 'toggle',
        subcats: ['apartment', 'house'], options: [
        { value: 'premium', label: 'Premium', labelVi: 'Nội thất cao cấp' },
        { value: 'fully', label: 'Furnished', labelVi: 'Nội thất đầy đủ' },
        { value: 'partly', label: 'Basic finish', labelVi: 'Hoàn thiện cơ bản' },
        { value: 'bare', label: 'Bare shell', labelVi: 'Bàn giao thô' },
      ] },
      { key: 'houseType', label: 'House type', labelVi: 'Loại nhà', subcats: ['house'], options: [
        { value: 'nha-rieng', label: 'Detached', labelVi: 'Nhà riêng' },
        { value: 'nha-mat-pho', label: 'Street-front', labelVi: 'Nhà mặt phố' },
        { value: 'biet-thu', label: 'Villa', labelVi: 'Biệt thự' },
        { value: 'lien-ke', label: 'Townhouse', labelVi: 'Nhà liền kề' },
        { value: 'shophouse', label: 'Shophouse', labelVi: 'Shophouse' },
      ] },
      { key: 'bathrooms', label: 'Bathrooms', labelVi: 'Số toilet', kind: 'toggle',
        subcats: ['apartment', 'house'], options: ROOM_COUNT_OPTIONS },
      { key: 'floors', label: 'Floors', labelVi: 'Số tầng', kind: 'toggle',
        subcats: ['house'], options: ROOM_COUNT_OPTIONS },
    ],
  },

  // 3 ── MOVING SALE (flagship) ─────────────────────────────────────────────────
  {
    slug: 'moving-sale',
    // ⚠️ "Moving Sale", not "Moving" — owner, 2026-09-21, pointing at the rail chip. It is the only
    // two-word English label in the taxonomy (every other is terse on purpose: "Home" for
    // furniture-appliances, "Kids", "Travel") and the chip is `line-clamp-2`, so it wraps by design.
    // ⛔ IT ALSO DISAMBIGUATES A REAL COLLISION: the `moving-delivery` SUBCATEGORY under Services is
    // also called "Moving" (a removals service), which is what made the label impossible to grep for.
    // The two are different things and both names are now correct; do not "fix" one to match the other.
    name: 'Moving Sale',
    nameVi: 'Thanh lý',
    icon: 'PackageOpen',
    color: 'brand',
    description: 'Leaving Vietnam? Whole-home liquidations — furniture, appliances and more in one go.',
    types: ['sell', 'free'],
    subcategories: [
      { slug: 'whole-home', name: 'Full home', nameVi: 'Trọn gói', icon: 'Boxes', keywords: ['whole home', 'everything', 'moving out', 'cả nhà', 'trọn gói'] },
      { slug: 'furniture', name: 'Furniture', nameVi: 'Nội thất', icon: 'Armchair', keywords: ['sofa', 'table', 'bed', 'cabinet', 'desk', 'ghế', 'bàn', 'giường', 'tủ'] },
      { slug: 'appliances', name: 'Appliances', nameVi: 'Đồ gia dụng', icon: 'WashingMachine', keywords: ['fridge', 'washer', 'microwave', 'aircon', 'tủ lạnh', 'máy giặt', 'lò vi sóng', 'máy lạnh'] },
      { slug: 'kitchen-home', name: 'Kitchen', nameVi: 'Đồ bếp', icon: 'CookingPot', keywords: ['kitchen', 'cookware', 'plates', 'bếp', 'nồi', 'chén'] },
      { slug: 'misc', name: 'Other', nameVi: 'Khác', icon: 'Shapes', keywords: ['misc', 'various', 'linh tinh'] },
    ],
    facets: [
      COND,
      // Garage-sale behavior is driven by seller urgency (leaving date ≈ discount depth).
      { key: 'urgency', label: 'Urgency', labelVi: 'Mức độ gấp', kind: 'toggle', options: [
        { value: 'this-week', label: 'This week', labelVi: 'Đi trong tuần' },
        { value: 'this-month', label: 'This month', labelVi: 'Trong tháng' },
        { value: 'flexible', label: 'Flexible', labelVi: 'Linh hoạt' },
      ] },
    ],
  },

  // 4 ── FURNITURE & APPLIANCES ─────────────────────────────────────────────────
  {
    slug: 'furniture-appliances',
    name: 'Home',
    nameVi: 'Nhà cửa',
    icon: 'Sofa',
    color: 'indigo',
    description: 'Sofas, beds, tables, storage, lighting, fridges, washers, ACs, plants & garden.',
    types: ['sell', 'free', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'sofa-seating', name: 'Sofa', nameVi: 'Sofa', icon: 'Sofa', keywords: ['sofa', 'couch', 'armchair', 'chair', 'ghế', 'sofa'] },
      { slug: 'tables-desks', name: 'Tables', nameVi: 'Bàn', icon: 'Table', keywords: ['table', 'desk', 'dining', 'bàn', 'bàn làm việc'] },
      { slug: 'beds-mattresses', name: 'Beds', nameVi: 'Giường nệm', icon: 'BedDouble', keywords: ['bed', 'mattress', 'giường', 'nệm'] },
      { slug: 'storage', name: 'Storage', nameVi: 'Tủ kệ', icon: 'Archive', keywords: ['wardrobe', 'cabinet', 'shelf', 'tủ', 'kệ'] },
      { slug: 'lighting-decor', name: 'Decor', nameVi: 'Trang trí', icon: 'Lamp', keywords: ['lamp', 'light', 'decor', 'rug', 'đèn', 'trang trí', 'thảm'] },
      { slug: 'white-goods', name: 'Appliances', nameVi: 'Điện máy', icon: 'WashingMachine', keywords: ['fridge', 'refrigerator', 'washer', 'air conditioner', 'aircon', 'tủ lạnh', 'máy giặt', 'máy lạnh'] },
      { slug: 'kitchenware', name: 'Kitchen', nameVi: 'Đồ bếp', icon: 'CookingPot', keywords: ['kitchen', 'cookware', 'pan', 'pot', 'bếp', 'nồi', 'chảo'] },
      { slug: 'plants-garden', name: 'Plants', nameVi: 'Cây cảnh', icon: 'Sprout', keywords: ['plant', 'garden', 'pot', 'cây', 'cây cảnh', 'sân vườn'] },
      /**
       * ⚠️ ADDED 2026-09-13 FROM MEASURED STOCK, NOT FOR COMPLETENESS: Tiki's catalogue carries hundreds
       * of consumables and hand tools (dishwasher tablets, detergent, tissue, bin bags, packing tape,
       * winches, drain covers) that are none of the furniture or appliance aisles above.
       */
      { slug: 'household-supplies', name: 'Household', nameVi: 'Đồ gia dụng', icon: 'BrushCleaning', keywords: ['detergent', 'cleaning', 'tissue', 'tools', 'nước giặt', 'nước rửa', 'giấy vệ sinh', 'khăn giấy', 'dụng cụ', 'túi rác'] },
    ],
    facets: [
      COND,
      { key: 'material', label: 'Material', labelVi: 'Chất liệu', kind: 'toggle',
        subcats: ['sofa-seating', 'tables-desks', 'beds-mattresses', 'storage'], options: [
        { value: 'wood', label: 'Wood', labelVi: 'Gỗ' },
        { value: 'fabric', label: 'Fabric/Leather', labelVi: 'Vải / Da' },
        { value: 'metal', label: 'Metal', labelVi: 'Kim loại' },
        { value: 'glass', label: 'Glass', labelVi: 'Kính' },
        { value: 'rattan-bamboo', label: 'Rattan', labelVi: 'Mây tre' },
      ] },
    ],
  },

  // 5 ── ELECTRONICS ────────────────────────────────────────────────────────────
  {
    slug: 'electronics',
    name: 'Electronics',
    nameVi: 'Điện tử',
    icon: 'Smartphone',
    color: 'indigo',
    description: 'Phones, laptops, TVs, audio, cameras, gaming, accessories & components.',
    types: ['sell', 'free', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'phones-tablets', name: 'Phones', nameVi: 'Điện thoại', icon: 'TabletSmartphone', keywords: ['iphone', 'ipad', 'phone', 'tablet', 'samsung', 'điện thoại', 'máy tính bảng'] },
      { slug: 'laptops-pcs', name: 'Laptops', nameVi: 'Laptop', icon: 'Laptop', keywords: ['macbook', 'laptop', 'pc', 'computer', 'dell', 'asus', 'thinkpad', 'máy tính'] },
      { slug: 'tv-monitors', name: 'TVs', nameVi: 'Tivi', icon: 'TvMinimal', keywords: ['tv', 'television', 'monitor', 'tivi', 'màn hình'] },
      { slug: 'audio', name: 'Audio', nameVi: 'Âm thanh', icon: 'Headphones', keywords: ['speaker', 'headphone', 'airpods', 'earbuds', 'loa', 'tai nghe'] },
      { slug: 'cameras', name: 'Cameras', nameVi: 'Máy ảnh', icon: 'Camera', keywords: ['camera', 'sony', 'canon', 'fujifilm', 'lens', 'máy ảnh', 'ống kính'] },
      { slug: 'gaming', name: 'Gaming', nameVi: 'Máy game', icon: 'Gamepad2', keywords: ['playstation', 'ps5', 'xbox', 'nintendo', 'switch', 'console', 'game'] },
      /**
       * ⛔ THE BIG ACCESSORY TYPES ARE THEIR OWN AISLES (owner: "branch out massive ones"). One
       * `accessories` bucket held 3,132 products — a third of the whole electronics catalogue in a
       * single unfilterable chip, which is the same "can't find anything" problem as no
       * subcategory at all. Split by MEASURED size, not by neatness: cases 1,126, screen
       * protectors 422, keyboards & mice 394, bags 287, cables+chargers 421, power banks 177.
       * ⚠️ THE TAIL STAYS IN `accessories` — watch straps (68), stands (68) and styluses (20) are
       * too thin to earn a chip, and the brand + model filters are what narrow those.
       */
      { slug: 'phone-cases', name: 'Cases & covers', nameVi: 'Ốp lưng & bao da', icon: 'Smartphone', keywords: ['ốp lưng', 'bao da', 'case', 'cover', 'ốp'] },
      { slug: 'screen-protectors', name: 'Screen protectors', nameVi: 'Dán màn hình', icon: 'Shapes', keywords: ['cường lực', 'dán màn', 'miếng dán', 'screen protector', 'tempered glass'] },
      { slug: 'keyboards-mice', name: 'Keyboards & mice', nameVi: 'Bàn phím & chuột', icon: 'Keyboard', keywords: ['bàn phím', 'keyboard', 'chuột', 'mouse', 'lót chuột', 'mousepad'] },
      { slug: 'bags-sleeves', name: 'Bags & sleeves', nameVi: 'Balo & túi chống sốc', icon: 'Briefcase', keywords: ['balo', 'túi chống sốc', 'backpack', 'sleeve', 'cặp laptop'] },
      { slug: 'cables-chargers', name: 'Cables & chargers', nameVi: 'Cáp & sạc', icon: 'Cable', keywords: ['cáp', 'cable', 'sạc', 'charger', 'adapter', 'hub'] },
      { slug: 'power-banks', name: 'Power banks', nameVi: 'Pin dự phòng', icon: 'Zap', keywords: ['pin dự phòng', 'sạc dự phòng', 'power bank'] },
      { slug: 'accessories', name: 'Other accessories', nameVi: 'Phụ kiện khác', icon: 'Boxes', keywords: ['phụ kiện', 'linh kiện', 'dây đeo', 'giá đỡ', 'tripod', 'bút cảm ứng'] },
      /**
       * ⚠️ THE FOUR BELOW WERE ADDED 2026-08-25 FROM MEASURED DEMAND, not from a wish to be
       * thorough. 3,070 imported electronics (32% of that catalogue) matched none of the seven
       * above, and clustering their titles put smartwatches, storage, networking and printers at
       * the top by a wide margin — each in the hundreds. CellphoneS carries all four as their own
       * top-level departments too, so this is where a shopper expects to look.
       * ⛔ DELIBERATELY STOPPING AT FOUR (owner: "keep tight not too many"). Power banks, tripods
       * and bags stay under `accessories`; the brand + model filters are what narrow those, and a
       * facet list with a three-product tail is worse than a short one.
       */
      { slug: 'smartwatch', name: 'Smartwatches', nameVi: 'Đồng hồ thông minh', icon: 'Watch', keywords: ['smartwatch', 'apple watch', 'galaxy watch', 'đồng hồ thông minh', 'smart band'] },
      { slug: 'storage', name: 'Storage', nameVi: 'Lưu trữ', icon: 'Archive', keywords: ['ssd', 'hdd', 'thẻ nhớ', 'usb', 'ổ cứng', 'memory card', 'flash drive'] },
      { slug: 'networking', name: 'Networking', nameVi: 'Mạng & Wifi', icon: 'Wifi', keywords: ['router', 'wifi', 'modem', 'phát sóng', 'access point', 'mesh'] },
      { slug: 'printers', name: 'Printers', nameVi: 'Máy in', icon: 'Printer', keywords: ['máy in', 'printer', 'mực in', 'toner', 'máy scan'] },
      /**
       * ⛔ TWO SHELVES ADDED 2026-09-19 FROM MEASURED VOLUME, NOT FROM TIDINESS. A new shelf is a new
       * page, a new filter and a permanent commitment, so the bar was real product volume with
       * nowhere honest to go. Ten analysts read 1,338 listings the classifier could not place and
       * proposed five new shelves; only these two cleared the bar, and the other three were routed
       * to existing shelves instead (personal care → beauty, car electronics → accessories, and
       * software subscriptions left unsorted because they are not shippable goods at all).
       *
       * ⚠️ `security-cameras` IS DELIBERATELY NOT `cameras`. That shelf is defined by photography
       * terms — máy ảnh, ống kính, gopro, dji, canon, nikon — and a shopper filtering Cameras wants
       * a mirrorless body. An Ezviz NVR and a 4-channel recorder on that shelf make the facet
       * useless in both directions, and CCTV is a self-contained buying journey here: camera, đầu
       * ghi, ổ cứng, lắp đặt. ~88 rows in the sample, roughly 680 across the catalogue.
       *
       * ⚠️ `pc-components` IS NOT `laptops-pcs` for the same reason: a mainboard is not a computer,
       * and mixing them means neither shelf answers its own question. ~124 rows in the sample,
       * roughly 960 catalogue-wide.
       */
      /**
       * ⚠️ `Cog` AND `Camera`, NOT `Cpu` AND `Cctv` — and the guard test is why. Icons come from the
       * project's own SPRITE (src/components/ui/icons), not straight from lucide, so naming a glyph
       * the sprite does not carry renders the fallback silently. `category-icons.resolve.test.ts`
       * caught it immediately. Adding a genuinely new glyph means changing the sprite, which is a
       * separate change from adding a shelf; these two are the closest carried glyphs.
       */
      /**
       * ⛔ NO BARE `cpu` / `ram` / `vga`, AND NO BARE CCTV BRAND. These keywords are matched by
       * `hay.includes(k)` further down this file — a raw SUBSTRING test with no word boundary and
       * none of the ordering guards `feed-taxonomy.ts` spent nine review rounds building. `ram`
       * alone matches inside "program" and inside every laptop that quotes "RAM 16GB"; `hikvision`
       * alone claims that brand's SSDs and monitors. opus caught the contradiction: the same tokens
       * the rule table proved leak cannot be safe here, where there is no table at all.
       * ⚠️ Keep every entry MULTI-WORD or unambiguous. This list is a fallback, not a classifier.
       */
      { slug: 'pc-components', name: 'PC components', nameVi: 'Linh kiện máy tính', icon: 'Cog', keywords: ['mainboard', 'bo mạch chủ', 'card màn hình', 'thanh ram', 'bộ vi xử lý', 'nguồn máy tính', 'vỏ case', 'tản nhiệt cpu'] },
      { slug: 'security-cameras', name: 'Security cameras', nameVi: 'Camera giám sát', icon: 'Camera', keywords: ['camera giám sát', 'camera quan sát', 'camera an ninh', 'camera ip', 'đầu ghi hình', 'đầu ghi camera'] },
    ],
    facets: [
      COND,
      /**
       * ⛔ EXACT VALUES, NOT BUCKETS, AND GENERATED FROM ONE TABLE (owner: "not 64gb+ bullshit
       * exact filter untill top spec like 256gb ram and so on or 2 tb storage"; and 2026-08-25:
       * "go into each subcategory and fix filter chips ex smartwatches have 40mm 44mm variants the
       * ones with LTE"). These were hand-written and had drifted from the stored values — the cpu
       * chips offered `intel-i5`/`apple-silicon` while rows store `i5`/`m4`, matching nothing.
       * ⚠️ EVERY ONE IS `subcats`-SCOPED, so a smartwatch shopper sees case size and LTE while a
       * laptop shopper sees processor and RAM. A flat category-wide facet list is what produced the
       * screenshot where smartwatches offered only Condition / Warranty / Colour.
       * Add or change a value in src/lib/electronics-specs.ts — never here.
       */
      ...specFacets(),
      { key: 'warranty', label: 'Warranty', labelVi: 'Bảo hành', kind: 'toggle', options: [
        { value: 'yes', label: 'In warranty', labelVi: 'Còn bảo hành' },
        { value: 'no', label: 'No warranty', labelVi: 'Hết bảo hành' },
      ] },
      { key: 'color', label: 'Color', labelVi: 'Màu sắc', options: COLOR_OPTIONS },
    ],
  },

  // 6 ── FASHION & BEAUTY ───────────────────────────────────────────────────────
  {
    slug: 'fashion-beauty',
    name: 'Fashion',
    nameVi: 'Thời trang',
    icon: 'Shirt',
    color: 'violet',
    description: "Women's & men's clothing, shoes, bags, watches, jewelry and cosmetics.",
    types: ['sell', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'womens', name: 'Women', nameVi: 'Nữ', icon: 'Venus', keywords: ['dress', 'women', 'skirt', 'đầm', 'váy', 'nữ'] },
      { slug: 'mens', name: 'Men', nameVi: 'Nam', icon: 'Mars', keywords: ['men', 'shirt', 'jacket', 'áo', 'quần', 'nam'] },
            { slug: 'shoes', name: 'Shoes', nameVi: 'Giày dép', icon: 'Footprints', keywords: ['shoes', 'sneakers', 'heels', 'giày', 'dép'] },
      { slug: 'bags', name: 'Bags', nameVi: 'Túi xách', icon: 'ShoppingBag', keywords: ['bag', 'backpack', 'wallet', 'túi', 'ví', 'balo'] },
      { slug: 'watches-jewelry', name: 'Watches', nameVi: 'Đồng hồ', icon: 'Watch', keywords: ['watch', 'jewelry', 'ring', 'necklace', 'đồng hồ', 'trang sức', 'nhẫn'] },
      { slug: 'beauty', name: 'Beauty', nameVi: 'Mỹ phẩm', icon: 'Sparkles', keywords: ['cosmetics', 'makeup', 'skincare', 'perfume', 'mỹ phẩm', 'nước hoa'] },
    ],
    facets: [
      COND,
      { key: 'gender', label: 'For', labelVi: 'Dành cho', kind: 'toggle', options: [
        { value: 'women', label: 'Women', labelVi: 'Nữ' },
        { value: 'men', label: 'Men', labelVi: 'Nam' },
        { value: 'unisex', label: 'Unisex', labelVi: 'Unisex' },
      ] },
      { key: 'size', label: 'Size', labelVi: 'Kích cỡ', kind: 'toggle',
        subcats: ['womens', 'mens'], options: APPAREL_SIZE_OPTIONS },
      { key: 'shoeSize', label: 'Shoe size', labelVi: 'Cỡ giày', subcats: ['shoes'], options: SHOE_SIZE_OPTIONS },
      { key: 'color', label: 'Color', labelVi: 'Màu sắc', options: COLOR_OPTIONS },
    ],
  },

  // 7 ── SPORTS ─────────────────────────────────────────────────────────────────
  /**
   * ⛔ ITS OWN AISLE, NOT A SHELF INSIDE "HOBBIES" (owner, 2026-09-17, choosing between a Sports
   * category and folding a 5,978-product sports catalogue into `hobbies-sports`/`fashion-beauty`).
   * The SuperSports import alone is ~5,600 adult products across running, swimming, gym, football,
   * tennis and golf — an aisle that size inside "Sở thích" (Hobbies), next to board games and art
   * supplies, is not a place anyone looks. `hobbies-sports` keeps its `fitness` shelf for the
   * second-hand dumbbell a resident is selling; this aisle is where a sports CATALOGUE lives.
   *
   * ⚠️ IT SHARES `size` / `shoeSize` / `color` VALUES WITH FASHION, deliberately and through the
   * same constants — a shopper who filters "M" in one aisle and "M" in the other must be filtering
   * the same thing, and two copies of the list is exactly how that stops being true.
   *
   * ⚠️ KIDS' SPORTS GOODS ARE NOT HERE — they go to `baby-kids` (owner's choice), which is why
   * `gender` has no `kids` value. See SUPERSPORTS_PLACEMENT in src/lib/supersports-taxonomy.ts.
   */
  {
    slug: 'sports',
    name: 'Sports',
    nameVi: 'Thể thao',
    icon: 'Volleyball',
    color: 'teal',
    description: 'Sportswear, running and training shoes, swimming, gym and yoga gear, rackets, balls and sports accessories.',
    types: ['sell', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'sportswear', name: 'Sportswear', nameVi: 'Quần áo thể thao', icon: 'Shirt', keywords: ['jersey', 'sportswear', 'training top', 'shorts', 'leggings', 'sports bra', 'áo thể thao', 'quần thể thao', 'áo đấu', 'áo bra', 'quần bó'] },
      { slug: 'sports-shoes', name: 'Sports shoes', nameVi: 'Giày thể thao', icon: 'Footprints', keywords: ['running shoes', 'trainers', 'sneakers', 'football boots', 'cleats', 'giày chạy bộ', 'giày thể thao', 'giày đá bóng', 'giày tennis'] },
      { slug: 'swimming', name: 'Swimming', nameVi: 'Bơi lội', icon: 'Waves', keywords: ['swim', 'swimsuit', 'goggles', 'swim cap', 'đồ bơi', 'kính bơi', 'mũ bơi', 'quần bơi'] },
      { slug: 'gym-yoga', name: 'Gym & yoga', nameVi: 'Gym & Yoga', icon: 'Dumbbell', keywords: ['gym', 'yoga mat', 'dumbbell', 'treadmill', 'massage gun', 'tạ', 'thảm yoga', 'máy chạy bộ', 'dụng cụ tập'] },
      { slug: 'racket-ball', name: 'Racket & ball', nameVi: 'Vợt & bóng', icon: 'Volleyball', keywords: ['racket', 'racquet', 'paddle', 'football', 'basketball', 'pickleball', 'vợt', 'bóng đá', 'bóng rổ', 'cầu lông'] },
      { slug: 'outdoor-cycling', name: 'Outdoor & cycling', nameVi: 'Ngoài trời & xe đạp', icon: 'Bike', keywords: ['cycling', 'skateboard', 'scooter', 'hiking', 'camping', 'xe đạp', 'ván trượt', 'leo núi'] },
      { slug: 'sports-accessories', name: 'Accessories', nameVi: 'Phụ kiện', icon: 'Boxes', keywords: ['socks', 'cap', 'gym bag', 'water bottle', 'sports glasses', 'vớ', 'tất', 'mũ', 'nón', 'túi thể thao', 'bình nước'] },
      { slug: 'sports-nutrition', name: 'Nutrition', nameVi: 'Dinh dưỡng', icon: 'CookingPot', keywords: ['energy gel', 'energy bar', 'protein', 'electrolyte', 'gel năng lượng', 'thanh năng lượng'] },
    ],
    facets: [
      COND,
      /**
       * ⚠️ NO `kids` VALUE, AND THAT IS NOT AN OVERSIGHT. Kids' sports goods are filed under
       * `baby-kids`, so a `kids` chip here would always count zero.
       * ⚠️ `optional` THROUGHOUT THIS AISLE. Standing owner policy is maximum posting leniency, and
       * every facet here describes a manufactured product: a resident selling one used racket must
       * not be blocked by a "which sport" chip, and the importer fills what the merchant states
       * rather than guessing (1,114 of the 5,978 products name no gender at all).
       */
      { key: 'gender', label: 'For', labelVi: 'Dành cho', kind: 'toggle', optional: true, options: [
        { value: 'women', label: 'Women', labelVi: 'Nữ' },
        { value: 'men', label: 'Men', labelVi: 'Nam' },
        { value: 'unisex', label: 'Unisex', labelVi: 'Unisex' },
      ] },
      // The sport itself — the one axis this aisle has that fashion does not. A product can belong
      // to several (a training shoe tagged both Running and Training), which is why it is stored in
      // `Listing.facetTokens` rather than `attributes`. See src/lib/facet-tokens.ts.
      { key: 'sport', label: 'Sport', labelVi: 'Môn thể thao', optional: true, options: [
        { value: 'running', label: 'Running', labelVi: 'Chạy bộ' },
        { value: 'training', label: 'Gym & training', labelVi: 'Gym & luyện tập' },
        { value: 'swimming', label: 'Swimming', labelVi: 'Bơi lội' },
        { value: 'football', label: 'Football', labelVi: 'Bóng đá' },
        { value: 'tennis', label: 'Tennis', labelVi: 'Tennis' },
        { value: 'pickleball', label: 'Pickleball', labelVi: 'Pickleball' },
        { value: 'basketball', label: 'Basketball', labelVi: 'Bóng rổ' },
        { value: 'golf', label: 'Golf', labelVi: 'Golf' },
        { value: 'yoga', label: 'Yoga', labelVi: 'Yoga' },
        { value: 'hiking', label: 'Hiking', labelVi: 'Leo núi' },
        { value: 'cycling', label: 'Cycling', labelVi: 'Xe đạp' },
      ] },
      { key: 'size', label: 'Size', labelVi: 'Kích cỡ', kind: 'toggle', optional: true,
        // ⚠️ `gym-yoga` IS IN THE LIST because gloves, straps and yoga wear carry letter sizes (a
        // reviewer's catch: the importer writes size tokens for that group, so a shelf without the
        // chip hides inventory it already knows how to filter).
        subcats: ['sportswear', 'swimming', 'sports-accessories', 'gym-yoga'], options: APPAREL_SIZE_OPTIONS },
      { key: 'shoeSize', label: 'Shoe size', labelVi: 'Cỡ giày', optional: true,
        subcats: ['sports-shoes'], options: SHOE_SIZE_OPTIONS },
      { key: 'color', label: 'Color', labelVi: 'Màu sắc', optional: true, options: COLOR_OPTIONS },
    ],
  },


  // 7 ── BABY & KIDS ────────────────────────────────────────────────────────────
  {
    slug: 'baby-kids',
    name: 'Kids',
    nameVi: 'Mẹ & Bé',
    icon: 'Baby',
    color: 'cyan',
    description: 'Strollers, car seats, baby gear, toys, kids clothing and maternity.',
    types: ['sell', 'free', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'strollers-seats', name: 'Strollers', nameVi: 'Xe đẩy', icon: 'Baby', keywords: ['stroller', 'pram', 'car seat', 'xe đẩy', 'ghế ô tô'] },
      { slug: 'baby-gear', name: 'Gear', nameVi: 'Đồ dùng', icon: 'Milk', keywords: ['crib', 'cot', 'high chair', 'baby', 'cũi', 'nôi', 'ghế ăn'] },
      { slug: 'toys', name: 'Toys', nameVi: 'Đồ chơi', icon: 'ToyBrick', keywords: ['toy', 'lego', 'game', 'đồ chơi'] },
      { slug: 'kids-clothing', name: 'Clothes', nameVi: 'Quần áo', icon: 'Shirt', keywords: ['kids clothes', 'children', 'quần áo trẻ em', 'đồ trẻ em'] },
      /**
       * Kids' FOOTWEAR, added 2026-09-17 with the Sports aisle. A child's running shoe, sandal or
       * football boot was previously either "Clothes" (wrong, and it made the clothes shelf
       * unbrowsable) or the adult shoes shelf (wrong aisle entirely). It is a separate shelf rather
       * than a facet because it is what a parent browses BY, and because it is the one kids shelf
       * that needs a size chip of its own.
       */
      { slug: 'kids-shoes', name: 'Shoes', nameVi: 'Giày dép', icon: 'Footprints', keywords: ['kids shoes', 'children shoes', 'sandals', 'giày trẻ em', 'dép trẻ em', 'giày bé'] },
      { slug: 'maternity', name: 'Maternity', nameVi: 'Đồ bầu', icon: 'Heart', keywords: ['maternity', 'pregnancy', 'đồ bầu', 'bà bầu'] },
    ],
    facets: [
      COND,
      // Carousell/Shopee baby verticals segment by child age band above all else.
      { key: 'ageRange', label: 'Age range', labelVi: 'Độ tuổi', kind: 'toggle',
        subcats: ['strollers-seats', 'baby-gear', 'toys', 'kids-clothing'], options: [
        { value: '0-6-months', label: '0–6 mo', labelVi: '0–6 tháng' },
        { value: '6-12-months', label: '6–12 mo', labelVi: '6–12 tháng' },
        { value: '1-3-years', label: '1–3 yrs', labelVi: '1–3 tuổi' },
        { value: '3-6-years', label: '3–6 yrs', labelVi: '3–6 tuổi' },
        { value: 'over-6-years', label: '6+ yrs', labelVi: 'Trên 6 tuổi' },
      ] },
      { key: 'kidsGender', label: 'For', labelVi: 'Dành cho', kind: 'toggle',
        subcats: ['kids-clothing', 'kids-shoes'], options: [
        { value: 'boy', label: 'Boy', labelVi: 'Bé trai' },
        { value: 'girl', label: 'Girl', labelVi: 'Bé gái' },
        { value: 'unisex', label: 'Unisex', labelVi: 'Unisex' },
      ] },
      /**
       * ⛔ `kids-shoes` DELIBERATELY HAS NO SIZE CHIP, AND THAT IS A MEASUREMENT, NOT AN OVERSIGHT.
       * The shared SHOE_SIZE_OPTIONS run EU 35–44+; a child's shoe is EU 20–34, so every chip would
       * count zero for ever — a filter that can only disappoint. SuperSports states kids' footwear
       * as "US C6"…"US C13" and "5-6 YRS", which is a different scale again. When there is enough
       * kids' footwear to justify it, this wants its own EU 20–34 facet and its own conversion
       * table; until then the size run is carried as the display-only `sizes` attribute.
       */
    ],
  },

  // 8 ── BOOKS & STATIONERY ─────────────────────────────────────────────────────
  /**
   * ⛔ ITS OWN AISLE BECAUSE HALF THE CATALOGUE IS BOOKS (owner, 2026-09-13: "products should be sorted
   * properly for the users to find fast precisely what they need"). Measured on prod that day: 48,775
   * listings sat in `electronics` with NO subcategory, 46,585 of them Tiki's, and title keywords alone
   * put ~23,100 of that bucket in books (a sample of the unmatched rest was mostly books too) — against
   * ~100 actual electronics. Books used to be one `hobbies-sports` subcategory with 0 listings; tens of
   * thousands of titles under "Hobbies" is not a place anyone looks.
   * ⚠️ SPLIT BY WHAT A VIETNAMESE BOOKSHOP SHELVES SEPARATELY (Tiki/Fahasa): literature, skills &
   * business, children's, textbooks, languages, comics. `books-other` keeps history/science/health from
   * forcing a guess. Stationery shares the aisle because the same shops sell it beside the books.
   */
  {
    slug: 'books-stationery',
    name: 'Books',
    nameVi: 'Sách',
    icon: 'BookOpen',
    color: 'sky',
    description: 'Books in Vietnamese and other languages, textbooks, children\'s books, comics, dictionaries and stationery.',
    types: ['sell', 'free', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'literature', name: 'Literature', nameVi: 'Văn học', icon: 'BookOpen', keywords: ['novel', 'fiction', 'literature', 'tiểu thuyết', 'văn học', 'truyện ngắn', 'thơ'] },
      { slug: 'self-help-business', name: 'Skills & business', nameVi: 'Kỹ năng & Kinh tế', icon: 'Presentation', keywords: ['self-help', 'business', 'kỹ năng', 'kinh tế', 'quản trị', 'marketing', 'đầu tư', 'tâm lý'] },
      { slug: 'childrens-books', name: "Children's books", nameVi: 'Sách thiếu nhi', icon: 'ToyBrick', keywords: ["children's book", 'picture book', 'thiếu nhi', 'truyện tranh cho bé', 'sách cho bé', 'mẫu giáo'] },
      { slug: 'textbooks-exam', name: 'Textbooks', nameVi: 'Giáo khoa & Tham khảo', icon: 'GraduationCap', keywords: ['textbook', 'workbook', 'exam', 'giáo khoa', 'tham khảo', 'luyện thi', 'bài tập', 'lớp'] },
      { slug: 'languages-dictionaries', name: 'Languages', nameVi: 'Ngoại ngữ & Từ điển', icon: 'Languages', keywords: ['dictionary', 'ielts', 'toeic', 'english', 'từ điển', 'tiếng anh', 'tiếng nhật', 'tiếng hàn', 'tiếng trung'] },
      { slug: 'comics-manga', name: 'Comics & manga', nameVi: 'Truyện tranh', icon: 'Palette', keywords: ['manga', 'comic', 'truyện tranh', 'light novel', 'conan', 'doraemon'] },
      { slug: 'books-other', name: 'Other books', nameVi: 'Sách khác', icon: 'Shapes', keywords: ['history', 'science', 'lịch sử', 'khoa học', 'văn hóa', 'sức khỏe', 'nấu ăn'] },
      { slug: 'stationery-office', name: 'Stationery', nameVi: 'Văn phòng phẩm', icon: 'ClipboardList', keywords: ['stationery', 'notebook', 'pen', 'văn phòng phẩm', 'bút', 'sổ', 'vở', 'giấy'] },
    ],
    facets: [
      COND,
      // High-value for the bilingual audience: book language. ⚠️ Scoped to the BOOK subcategories —
      // category-wide it would ask a stationery seller for the "language" of a pen.
      { key: 'bookLanguage', label: 'Language', labelVi: 'Ngôn ngữ', kind: 'toggle',
        subcats: ['literature', 'self-help-business', 'childrens-books', 'textbooks-exam', 'languages-dictionaries', 'comics-manga', 'books-other'], options: [
        { value: 'english', label: 'English', labelVi: 'Tiếng Anh' },
        { value: 'vietnamese', label: 'Vietnamese', labelVi: 'Tiếng Việt' },
        { value: 'other', label: 'Other', labelVi: 'Khác' },
      ] },
    ],
  },

  // 9 ── HOBBIES & SPORTS ───────────────────────────────────────────────────────
  {
    slug: 'hobbies-sports',
    name: 'Hobbies',
    nameVi: 'Sở thích',
    icon: 'Dumbbell',
    color: 'sky',
    description: 'Fitness gear, instruments, board games, collectibles, art supplies, camping & outdoors.',
    types: ['sell', 'free', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'fitness', name: 'Sports', nameVi: 'Thể thao', icon: 'Dumbbell', keywords: ['dumbbell', 'weights', 'yoga', 'gym', 'treadmill', 'tạ', 'thể thao'] },
      { slug: 'instruments', name: 'Instruments', nameVi: 'Nhạc cụ', icon: 'Guitar', keywords: ['guitar', 'piano', 'keyboard', 'instrument', 'đàn', 'nhạc cụ'] },
      // ⚠️ `books` MOVED to `books-stationery` (2026-09-13). Old `?category=hobbies-sports&subcategory=books`
      // links are rewritten by LEGACY_SUBCATEGORY_MOVES below, not dropped.
      { slug: 'board-games', name: 'Board games', nameVi: 'Board game', icon: 'Dices', keywords: ['board game', 'boardgame', 'collectible', 'figure', 'lego', 'sưu tầm'] },
      { slug: 'camping-outdoor', name: 'Camping', nameVi: 'Cắm trại', icon: 'Tent', keywords: ['camping', 'tent', 'hiking', 'outdoor', 'cắm trại', 'lều'] },
      { slug: 'art-crafts', name: 'Art', nameVi: 'Nghệ thuật', icon: 'Palette', keywords: ['art', 'painting', 'craft', 'tranh', 'thủ công'] },
    ],
    facets: [COND],
  },

  // 9 ── PETS ───────────────────────────────────────────────────────────────────
  {
    slug: 'pets',
    name: 'Pets',
    nameVi: 'Thú cưng',
    icon: 'PawPrint',
    color: 'teal',
    description: 'Dogs, cats, adoption & rehoming, supplies, birds, fish and more.',
    types: ['sell', 'free', 'wanted'],
    subcategories: [
      { slug: 'dogs', name: 'Dogs', nameVi: 'Chó', icon: 'Dog', keywords: ['dog', 'puppy', 'chó', 'cún'] },
      { slug: 'cats', name: 'Cats', nameVi: 'Mèo', icon: 'Cat', keywords: ['cat', 'kitten', 'mèo'] },
      { slug: 'adoption', name: 'Adoption', nameVi: 'Nhận nuôi', icon: 'HeartHandshake', keywords: ['adopt', 'adoption', 'rehome', 'rescue', 'nhận nuôi', 'cho nhận nuôi'] },
      { slug: 'supplies', name: 'Supplies', nameVi: 'Phụ kiện', icon: 'Bone', keywords: ['pet food', 'cage', 'leash', 'thức ăn', 'lồng', 'phụ kiện thú cưng'] },
      { slug: 'other-pets', name: 'Other', nameVi: 'Khác', icon: 'Bird', keywords: ['bird', 'fish', 'aquarium', 'hamster', 'chim', 'cá', 'thú cưng khác'] },
    ],
    facets: [
      // chotot thú cưng: age bucket + vaccination + sex for live animals.
      { key: 'petAge', label: 'Age', labelVi: 'Độ tuổi', kind: 'toggle',
        subcats: ['dogs', 'cats', 'adoption', 'other-pets'], options: [
        { value: 'under-3-months', label: 'Baby', labelVi: 'Dưới 3 tháng' },
        { value: '3-12-months', label: 'Young', labelVi: '3–12 tháng' },
        { value: 'over-1-year', label: 'Adult', labelVi: 'Trên 1 tuổi' },
      ] },
      { key: 'vaccinated', label: 'Vaccination', labelVi: 'Tiêm phòng', kind: 'toggle',
        subcats: ['dogs', 'cats', 'adoption', 'other-pets'], options: [
        { value: 'vaccinated', label: 'Vaccinated', labelVi: 'Đã tiêm' },
        { value: 'not-vaccinated', label: 'Not yet', labelVi: 'Chưa tiêm' },
      ] },
      { key: 'petSex', label: 'Sex', labelVi: 'Giới tính', kind: 'toggle',
        subcats: ['dogs', 'cats', 'adoption', 'other-pets'], options: [
        { value: 'male', label: 'Male', labelVi: 'Đực' },
        { value: 'female', label: 'Female', labelVi: 'Cái' },
      ] },
      { ...COND, subcats: ['supplies'] },
    ],
  },

  // 10 ── JOBS ──────────────────────────────────────────────────────────────────
  {
    slug: 'jobs',
    name: 'Jobs',
    nameVi: 'Việc làm',
    icon: 'Briefcase',
    color: 'violet',
    description: 'Teaching, hospitality, IT, sales, marketing, admin, healthcare, trades, remote & internships.',
    types: ['job', 'wanted'],
    subcategories: [
      { slug: 'teaching', name: 'Teaching', nameVi: 'Giảng dạy', icon: 'GraduationCap', keywords: ['teacher', 'teaching', 'english', 'tutor', 'esl', 'giáo viên', 'gia sư'] },
      { slug: 'hospitality', name: 'Hospitality', nameVi: 'Nhà hàng', icon: 'ConciergeBell', keywords: ['barista', 'waiter', 'chef', 'hotel', 'f&b', 'phục vụ', 'pha chế'] },
      { slug: 'sales-cs', name: 'Sales', nameVi: 'Bán hàng', icon: 'Headset', keywords: ['sales', 'customer service', 'telesale', 'bán hàng', 'cskh'] },
      { slug: 'it-design', name: 'IT', nameVi: 'IT', icon: 'Code', keywords: ['developer', 'software', 'engineer', 'designer', 'it', 'thiết kế', 'lập trình'] },
      { slug: 'marketing-media', name: 'Marketing', nameVi: 'Marketing', icon: 'Megaphone', keywords: ['marketing', 'content', 'media', 'social media', 'truyền thông'] },
      { slug: 'office-admin', name: 'Admin', nameVi: 'Văn phòng', icon: 'ClipboardList', keywords: ['admin', 'office', 'accountant', 'hr', 'hành chính', 'kế toán'] },
      { slug: 'healthcare', name: 'Healthcare', nameVi: 'Y tế', icon: 'Stethoscope', keywords: ['nurse', 'doctor', 'healthcare', 'y tế', 'điều dưỡng'] },
      { slug: 'trades-labor', name: 'Trades', nameVi: 'Thợ', icon: 'HardHat', keywords: ['driver', 'labor', 'technician', 'lao động', 'tài xế', 'kỹ thuật'] },
      { slug: 'remote-freelance', name: 'Remote', nameVi: 'Freelance', icon: 'Laptop', keywords: ['remote', 'freelance', 'work from home', 'từ xa', 'freelancer'] },
      { slug: 'internship', name: 'Internship', nameVi: 'Thực tập', icon: 'Sprout', keywords: ['intern', 'internship', 'thực tập'] },
      { slug: 'job-other', name: 'Other', nameVi: 'Khác', icon: 'Shapes', keywords: ['other', 'khác'] },
    ],
    facets: [
      // VietnamWorks/TopCV panel order: salary → type → experience → work mode.
      { key: 'salary', label: 'Salary', labelVi: 'Mức lương', kind: 'range', options: [],
        range: { min: 0, max: 100, step: 1, unit: 'tr/tháng', column: 'salaryM' } },
      { key: 'jobtype', label: 'Type', labelVi: 'Loại hình', options: [
        { value: 'fulltime', label: 'Full-time', labelVi: 'Toàn thời gian' },
        { value: 'parttime', label: 'Part-time', labelVi: 'Bán thời gian' },
        { value: 'contract', label: 'Contract', labelVi: 'Hợp đồng' },
        { value: 'freelance', label: 'Freelance', labelVi: 'Tự do' },
        { value: 'temporary', label: 'Temporary', labelVi: 'Thời vụ' },
        { value: 'remote', label: 'Remote', labelVi: 'Từ xa' },
      ] },
      { key: 'experience', label: 'Experience', labelVi: 'Kinh nghiệm', kind: 'toggle', options: [
        { value: 'no-experience', label: 'None', labelVi: 'Không cần' },
        { value: 'under-1-year', label: 'Under 1yr', labelVi: 'Dưới 1 năm' },
        { value: '1-3-years', label: '1–3 yrs', labelVi: '1–3 năm' },
        { value: '3-5-years', label: '3–5 yrs', labelVi: '3–5 năm' },
        { value: 'over-5-years', label: '5+ yrs', labelVi: 'Trên 5 năm' },
      ] },
      { key: 'workMode', label: 'Work mode', labelVi: 'Hình thức', kind: 'toggle', options: [
        { value: 'on-site', label: 'On-site', labelVi: 'Tại chỗ' },
        // "(Vietnam)": a remote job's markup states applicants in Vietnam, and Google wants the page to say it (listing-jsonld.ts jobLd).
        { value: 'remote', label: 'Remote (Vietnam)', labelVi: 'Từ xa (Việt Nam)' },
        { value: 'hybrid', label: 'Hybrid', labelVi: 'Kết hợp' },
      ] },
      // ⚠️ OPTIONAL — IT HAS ONE OPTION. As a required facet the only way to publish a job was to
      // tick "English: Required", so a role that needs no English could not be posted without
      // claiming it did (found while tailoring the job post, 2026-10-01). Untouched = not required.
      { key: 'english', label: 'English', labelVi: 'Tiếng Anh', optional: true, options: [
        { value: 'required', label: 'Required', labelVi: 'Yêu cầu' },
      ] },
    ],
  },

  // 10b ── TEACHERS (owner, 2026-09-30) ─────────────────────────────────────────
  // ⛔ NOT A POSTING CATEGORY. Every row is written by the teacher form (teacher.eno.vn →
  // src/lib/teachers/publish.ts), and every facet below is DERIVED from the structured
  // TeacherProfile, so the post wizard must never offer it (POSTING_EXCLUDED_CATEGORIES).
  // Multi-valued facets (workIn, cert, ageGroup, subject, jobType) live in Listing.facetTokens.
  // ⛔ Teacher rows are excluded from every listing query by default — see scopedListingWhere.
  // ONBOARDING REDESIGN (owner, 2026-10-08) — what changed here, and why each old link still works:
  //   · `workIn` KEEPS ITS KEY and is relabelled "Can teach in": its options are the one place vocabulary
  //     (src/lib/teachers/places.ts — 12 cities, HCMC's 24 districts, 27 provinces, Online, "will move anywhere"),
  //     and a filter expands across city ↔ district ↔ province ↔ anywhere in attr-match.ts (workInFilterKeys). The
  //     14 old values are all still options, so every old attr_workIn LINK keeps working. ⚠️ Not "and saved search"
  //     (corrected 2026-10-09): no teachers alert ever fires (the alert cron leaves this category out) and nothing
  //     offers to save a teachers search any more (saved-search.ts savedSearchOffered) — an old one opens as a link.
  //   · `inVietnam` (new, toggle): the teacher answered "Where are you now?" with a place in Vietnam.
  //   · `jobType` no longer offers Online (a PLACE now) — the token is still derived from 'online' in the teach areas,
  //     so an old attr_jobType=online link still matches. `ageGroup` keeps Business as an option the form never asks:
  //     it is derived from the Business English subject.
  //   · `native` is set only once the English level is answered; `experience` only once the band is.
  {
    slug: 'teachers',
    name: 'Teachers',
    nameVi: 'Giáo viên',
    icon: 'GraduationCap',
    color: 'violet',
    description: 'English and subject teachers looking for work in Vietnam — experience, qualifications and an intro video.',
    types: ['teacher'],
    subcategories: [
      { slug: 'english', name: 'English', nameVi: 'Tiếng Anh', icon: 'Languages', keywords: ['english', 'esl', 'efl', 'tiếng anh'] },
      { slug: 'exam-prep', name: 'IELTS & exams', nameVi: 'IELTS & luyện thi', icon: 'ClipboardList', keywords: ['ielts', 'toefl', 'toeic', 'cambridge', 'sat', 'luyện thi'] },
      { slug: 'subjects', name: 'Subjects in English', nameVi: 'Môn học bằng tiếng Anh', icon: 'BookOpen', keywords: ['math', 'science', 'stem', 'toán', 'khoa học'] },
      { slug: 'other-languages', name: 'Other languages', nameVi: 'Ngoại ngữ khác', icon: 'Map', keywords: ['chinese', 'korean', 'japanese', 'french', 'german', 'tiếng trung', 'tiếng hàn', 'tiếng nhật'] },
    ],
    facets: [
      // COVER LESSONS (owner, 2026-10-07) — first, so a school looking for a cover sees them first. All three
      // are derived from TeacherProfile by src/lib/teachers/cover.ts and exist on a row only while the teacher
      // has cover switched on. ⛔ `coverSlot` is ONE combined day-part key (see COVER_SLOTS for why), and a
      // `coverArea` filter expands to umbrellas and city-wide keys in attr-match.ts (coverAreaFilterKeys).
      { key: 'cover', label: 'Cover lessons', labelVi: 'Dạy thay', kind: 'toggle', derived: true, options: [
        { value: 'open', label: 'Available for cover', labelVi: 'Nhận dạy thay' },
      ] },
      { key: 'coverSlot', label: 'Free for cover', labelVi: 'Rảnh dạy thay', derived: true,
        options: COVER_SLOTS.map((s) => ({ value: s, label: coverSlotLabel(s, 'en'), labelVi: coverSlotLabel(s, 'vi') })) },
      { key: 'coverArea', label: 'Cover area', labelVi: 'Khu vực dạy thay', derived: true, placeNames: true,
        options: COVER_AREAS.map((a) => ({ value: a.key, label: a.en, labelVi: a.vi })) },
      { key: 'salary', label: 'Expected salary', labelVi: 'Mức lương mong muốn', kind: 'range', options: [],
        range: { min: 0, max: 150, step: 1, unit: 'tr/tháng', column: 'salaryM' } },
      // "CAN TEACH IN" — the teacher's one teach-area list, every key a token (src/lib/teachers/places.ts). Place names
      // are never machine-translated (placeNames), and are built from places.ts rather than restated here.
      { key: 'workIn', label: 'Can teach in', labelVi: 'Có thể dạy tại', derived: true, placeNames: true, options: [
        ...HUBS.map((k) => ({ value: k, label: placeLabel(k, 'en'), labelVi: placeLabel(k, 'vi') })),
        ...HCMC_DISTRICT_KEYS.map((k) => ({ value: k, label: placeLabel(k, 'en'), labelVi: placeLabel(k, 'vi') })),
        ...HANOI_DISTRICT_KEYS.map((k) => ({ value: k, label: placeLabel(k, 'en'), labelVi: placeLabel(k, 'vi') })),
        ...PROVINCE_PLACES.map((p) => ({ value: p.key, label: p.nameEn, labelVi: p.name })),
        // Words, not places (`word`): translated like any copy, where the places around them never are.
        { value: ONLINE, label: 'Online', labelVi: 'Trực tuyến', word: true },
        { value: ANYWHERE, label: 'Will move anywhere', labelVi: 'Sẵn sàng chuyển đến bất kỳ đâu', word: true },
      ] },
      { key: 'inVietnam', label: 'In Vietnam now', labelVi: 'Đang ở Việt Nam', kind: 'toggle', derived: true, options: [
        { value: 'yes', label: 'In Vietnam now', labelVi: 'Đang ở Việt Nam' },
      ] },
      { key: 'native', label: 'Native speaker', labelVi: 'Người bản ngữ', kind: 'toggle', derived: true, options: [
        { value: 'native', label: 'Native', labelVi: 'Bản ngữ' },
        { value: 'non-native', label: 'Non-native', labelVi: 'Không bản ngữ' },
      ] },
      { key: 'experience', label: 'Experience', labelVi: 'Kinh nghiệm', kind: 'toggle', derived: true, options: [
        { value: 'under-1-year', label: 'Under 1yr', labelVi: 'Dưới 1 năm' },
        { value: '1-3-years', label: '1–3 yrs', labelVi: '1–3 năm' },
        { value: '3-5-years', label: '3–5 yrs', labelVi: '3–5 năm' },
        { value: '5-10-years', label: '5–10 yrs', labelVi: '5–10 năm' },
        { value: 'over-10-years', label: '10+ yrs', labelVi: '10 năm trở lên' },
      ] },
      { key: 'cert', label: 'Certificate', labelVi: 'Chứng chỉ', derived: true, options: [
        { value: 'tefl', label: 'TEFL', labelVi: 'TEFL' },
        { value: 'tesol', label: 'TESOL', labelVi: 'TESOL' },
        { value: 'celta', label: 'CELTA', labelVi: 'CELTA' },
        { value: 'delta', label: 'DELTA', labelVi: 'DELTA' },
        { value: 'tkt', label: 'TKT', labelVi: 'TKT' },
        { value: 'pgce', label: 'PGCE', labelVi: 'PGCE' },
        { value: 'teaching-license', label: 'Teaching licence', labelVi: 'Giấy phép giảng dạy' },
        { value: 'other-cert', label: 'Other', labelVi: 'Khác' },
      ] },
      { key: 'degree', label: 'Degree', labelVi: 'Bằng cấp', derived: true, options: [
        { value: 'phd', label: 'PhD', labelVi: 'Tiến sĩ' },
        { value: 'master', label: "Master's", labelVi: 'Thạc sĩ' },
        { value: 'bachelor', label: "Bachelor's", labelVi: 'Cử nhân' },
        { value: 'associate', label: 'Associate / college', labelVi: 'Cao đẳng' },
        { value: 'no-degree', label: 'No degree', labelVi: 'Không có bằng' },
      ] },
      // 'business' is a filter value only: derived from the Business English subject (the form asks kids/teens/adults).
      { key: 'ageGroup', label: 'Teaches', labelVi: 'Dạy lứa tuổi', derived: true, options: [
        { value: 'kids', label: 'Kids', labelVi: 'Trẻ em' },
        { value: 'teens', label: 'Teens', labelVi: 'Thiếu niên' },
        { value: 'adults', label: 'Adults', labelVi: 'Người lớn' },
        { value: 'business', label: 'Business', labelVi: 'Doanh nghiệp' },
      ] },
      { key: 'subject', label: 'Subject', labelVi: 'Môn dạy', derived: true, options: [
        { value: 'general-english', label: 'General English', labelVi: 'Tiếng Anh tổng quát' },
        { value: 'ielts', label: 'IELTS', labelVi: 'IELTS' },
        { value: 'toefl-toeic', label: 'TOEFL / TOEIC', labelVi: 'TOEFL / TOEIC' },
        { value: 'cambridge', label: 'Cambridge', labelVi: 'Cambridge' },
        { value: 'phonics', label: 'Phonics', labelVi: 'Ngữ âm' },
        { value: 'business-english', label: 'Business English', labelVi: 'Tiếng Anh thương mại' },
        { value: 'stem', label: 'Maths & science', labelVi: 'Toán & khoa học' },
        { value: 'other-language', label: 'Other language', labelVi: 'Ngoại ngữ khác' },
      ] },
      // No Online chip: Online is a place ("Can teach in"). The `jobType:online` token is still derived from it, so an
      // old attr_jobType=online link keeps matching (attr-match.ts default branch).
      { key: 'jobType', label: 'Looking for', labelVi: 'Tìm việc', derived: true, options: [
        { value: 'fulltime', label: 'Full-time', labelVi: 'Toàn thời gian' },
        { value: 'parttime', label: 'Part-time', labelVi: 'Bán thời gian' },
        { value: 'private', label: 'Private tutoring', labelVi: 'Gia sư' },
      ] },
      { key: 'video', label: 'Intro video', labelVi: 'Video giới thiệu', kind: 'toggle', derived: true, options: [
        { value: 'has-video', label: 'Has video', labelVi: 'Có video' },
      ] },
    ],
  },

  // 11 ── SERVICES ──────────────────────────────────────────────────────────────
  {
    slug: 'services',
    name: 'Services',
    nameVi: 'Dịch vụ',
    icon: 'Wrench',
    color: 'cyan',
    description: 'e-Visa, legal & permits, language lessons, cleaning, moving, repairs, beauty, fitness, photography, childcare & more.',
    types: ['service', 'wanted'],
    subcategories: [
      // ⛔ THE e-VISA SUBCATEGORY, ONE NAME ON BOTH EDITIONS (owner, 2026-10-14: "also have an evisa dedicated subcategory",
      // then "Anyone posts, live after check"). The slug stays `visa-legal` — URLs, saved searches and the forum desk's
      // catalogue key on it. Anyone may post here; a listing from anyone but eno's own desk goes live only after eno's team
      // has checked the provider's licence (licenceCheckHold). A keyword GUESS that lands here counts as a pick (R3, plan
      // review 2026-10-14 — core/listings.ts): it needs the provider's values and waits for the check, never re-filed
      // under Services › Other and published. ⚠️ Visa keywords only — a bare
      // 'visa' does not match inside "evisa", so the longer spellings are listed too.
      { slug: 'visa-legal', name: 'e-Visa', nameVi: 'Visa điện tử', icon: 'Stamp', keywords: ['visa', 'e-visa', 'evisa', 'thị thực', 'visa điện tử', 'xin visa', 'làm visa', 'gia hạn visa', 'visa extension'] },
      // Work permits, residence cards, tax and legal help — out of the visa slot since 2026-10-14, and a LICENCE AISLE like
      // e-Visa (owner, 2026-10-14: "Check them too"): a listing from anyone but eno's own desk goes live only after eno's
      // team has checked the provider's licence (licenceCheckHold), and a keyword GUESS that lands here counts as a pick
      // (R3 — core/listings.ts). Right after e-Visa: a tie goes to the earlier subcategory.
      // ⚠️ SPECIFIC PHRASES ONLY (commit gate, 2026-10-14): now that a guess here asks for a licence, the bare words it
      // used to carry ('legal', 'tax', 'permit', 'giấy tờ', 'thuế') filed "Legal document translation" or a parking permit
      // here and asked its poster for a licence number. An explicit pick of the aisle still works for anything legal.
      { slug: 'legal-permits', name: 'Legal & permits', nameVi: 'Giấy tờ & pháp lý', icon: 'ClipboardList', keywords: ['work permit', 'work permits', 'residence card', 'temporary residence card', 'trc', 'lawyer', 'legal services', 'tax advisor', 'giấy phép lao động', 'thẻ tạm trú', 'luật sư', 'dịch vụ pháp lý', 'tư vấn pháp lý', 'tư vấn thuế'] },
      { slug: 'language-lessons', name: 'Languages', nameVi: 'Ngoại ngữ', icon: 'Languages', keywords: ['vietnamese lesson', 'english class', 'language', 'học tiếng việt', 'dạy tiếng', 'ngoại ngữ'] },
      { slug: 'coworking', name: 'Coworking', nameVi: 'Coworking', icon: 'LampDesk', keywords: ['coworking', 'co-working', 'hot desk', 'day pass', 'dedicated desk', 'shared office', 'workspace', 'không gian làm việc chung', 'văn phòng chia sẻ'] },
      { slug: 'airport-transfer', name: 'Airport', nameVi: 'Sân bay', icon: 'PlaneTakeoff', keywords: ['airport transfer', 'airport pickup', 'private transfer', 'driver', 'car with driver', 'đưa đón sân bay', 'tài xế', 'thuê xe có tài'] },
      { slug: 'cleaning', name: 'Cleaning', nameVi: 'Dọn dẹp', icon: 'BrushCleaning', keywords: ['cleaning', 'maid', 'housekeeping', 'dọn dẹp', 'giúp việc', 'vệ sinh'] },
      { slug: 'moving-delivery', name: 'Moving', nameVi: 'Chuyển nhà', icon: 'Truck', keywords: ['moving', 'delivery', 'transport', 'chuyển nhà', 'vận chuyển', 'giao hàng'] },
      // + plumbing / sửa ống nước / thợ điện nước (owner, 2026-10-14: "dog walking baby sitting plumbing etc."). ⚠️ Never a bare
      // 'điện nước': it is "utilities" ("giá đã bao gồm điện nước") and would file a cleaning or moving post here (gate).
      { slug: 'repair', name: 'Repair', nameVi: 'Sửa chữa', icon: 'Hammer', keywords: ['repair', 'handyman', 'plumber', 'plumbing', 'electrician', 'fix', 'sửa chữa', 'thợ', 'sửa ống nước', 'thợ điện nước', 'thợ điện'] },
      { slug: 'beauty-wellness', name: 'Beauty', nameVi: 'Làm đẹp', icon: 'Flower2', keywords: ['salon', 'spa', 'massage', 'nails', 'làm đẹp', 'thư giãn'] },
      { slug: 'fitness-pt', name: 'Fitness', nameVi: 'Thể hình', icon: 'BicepsFlexed', keywords: ['personal trainer', 'pt', 'yoga', 'fitness', 'gym', 'huấn luyện viên'] },
      { slug: 'photography', name: 'Photography', nameVi: 'Chụp ảnh', icon: 'Camera', keywords: ['photographer', 'photography', 'video', 'chụp ảnh', 'quay phim'] },
      { slug: 'childcare', name: 'Childcare', nameVi: 'Trông trẻ', icon: 'Baby', keywords: ['nanny', 'babysitter', 'babysitting', 'childcare', 'trông trẻ', 'giữ trẻ', 'bảo mẫu'] },
      { slug: 'pet-services', name: 'Pets', nameVi: 'Thú cưng', icon: 'PawPrint', keywords: ['pet grooming', 'pet sitting', 'pet sitter', 'dog walking', 'dog walker', 'vet', 'grooming', 'thú y', 'chăm sóc thú cưng', 'dắt chó', 'dắt chó đi dạo', 'trông thú cưng'] },
      // Mobile carriers' eSIMs and the plans that ride on them (scripts/import-esim.ts).
      // ⚠️ AFTER EVERY AISLE BUT 'internet-tv' AND 'service-other', AND ONLY eSIM-SPECIFIC KEYWORDS.
      // suggestSubcategory() files a post under the subcategory whose LONGEST whole-word keyword it
      // mentions, a tie going to the earlier one (since 2026-10-05; it was a first-match substring test in array order). Given a
      // bare 'data', 'gói cước' or 'nhà mạng' (any internet/TV package), it would pull cleaning,
      // moving and repair posts in here — and a long keyword now wins wherever it sits in the list.
      // Two reviewers caught the first cut doing that (with 'sim' and 'data' matching inside "simple"
      // and "database", which whole-word matching no longer does).
      // ⚠️ And nothing that reads as a PHYSICAL SIM ('sim card', 'sim du lịch'): trading pre-activated
      // SIMs is illegal (ND 163/2024) — publish-guard.ts blocks it by text — and a suggester must not
      // file such a post here as if it were a normal product.
      { slug: 'esim', name: 'eSIM', nameVi: 'eSIM', icon: 'CardSim', keywords: ['esim', 'e-sim', 'gói data'] },
      // Home internet and TV: fibre, Wi-Fi, cable and IPTV, from FPT Telecom (owner, 2026-11-27: src/lib/fpt-internet-partner.ts)
      // and later Viettel or VNPT. AFTER eSIM, so a tie in length goes to eSIM.
      // ⛔ NO BARE 'internet' OR 'viettel': both are longer than 'esim', and eSIM titles name them ("Viettel eSIM — new
      // prepaid number" in data/esim-carriers.json; "eSIM … unlimited internet"), so either would pull eSIM posts in here.
      // ⛔ NO BARE 'fpt' OR 'vnpt' EITHER (commit gate, opus 2026-11-27): a post with no other keyword ("Gia sư IELTS, sinh viên
      // Đại học FPT") would land here. A carrier counts only beside a home-internet word. And no bare 'truyền hình': at 11
      // letters it outranks 'sửa chữa', so "Sửa chữa tivi, đầu thu truyền hình" would leave Repair — only the TV-service
      // phrases. No bare 'wifi' / 'wi-fi' (round 2): a post lists Wi-Fi as an amenity ("Gym membership, free wifi"), and
      // at 4–5 letters it outranks 'gym', 'spa', 'vet' and, spelt 'wi-fi', 'esim' — only the installing phrases. Not 'gói
      // cước' or 'nhà mạng' either (the eSIM note above). Pinned in taxonomy.services-entry.test.ts.
      // ⚠️ A provider's OWN post here is priced like any service ('VND/service', no "/ month"): no Pricing chip says
      // "monthly" yet. Only the FPT rows, which the importer stamps 'VND/month', print the month.
      { slug: 'internet-tv', name: 'Internet & TV', nameVi: 'Internet & truyền hình', icon: 'Wifi', keywords: [
        'home internet', 'internet gia đình', 'internet cáp quang', 'fibre internet', 'fiber internet', 'internet installation',
        'lắp internet', 'lắp đặt internet', 'lắp mạng', 'lắp wifi', 'lắp đặt wifi', 'wifi gia đình', 'home wifi', 'fibre', 'fiber', 'cáp quang',
        'broadband', 'cable tv', 'iptv', 'truyền hình cáp', 'lắp truyền hình', 'lắp đặt truyền hình', 'truyền hình fpt',
        'truyền hình internet', 'internet và truyền hình', 'fpt telecom', 'fpt play', 'internet fpt', 'internet viettel',
        'internet vnpt', 'mytv',
      ] },
      { slug: 'service-other', name: 'Other', nameVi: 'Khác', icon: 'Shapes', keywords: ['other', 'khác'] },
    ],
    facets: [
      // Not asked for visa/legal work: it is online essentially by definition, and the rare
      // in-person case is something the applicant and the desk settle in the chat thread —
      // a chip that always reads "Online" is a required field that carries no information.
      // eSIM is excluded for the same reason: an eSIM is delivered as a QR code, always "Online".
      { key: 'serviceLocation', label: 'Location type', labelVi: 'Địa điểm', kind: 'toggle', excludeSubcats: ['visa-legal', 'legal-permits', 'esim'], options: [
        { value: 'at-customer', label: 'At yours', labelVi: 'Tận nơi' },
        { value: 'at-provider', label: 'At theirs', labelVi: 'Tại cơ sở' },
        { value: 'online', label: 'Online', labelVi: 'Trực tuyến' },
      ] },
      // ⛔ HOW THE SERVICE IS CHARGED (owner, 2026-10-14: "service price if its hourly or one time payment"). The answer stamps
      // the price unit (servicePriceBasisOf → listingMoneyFor): 'hourly' → 'VND/hour', which <Price> prints "/ giờ" on every
      // surface and JSON-LD marks HUR; 'one-time' keeps the service unit. Not asked where the price is a product's (e-Visa,
      // eSIM). Required in the wizard (a provider says which); the server reads an absent answer as one-time, which is
      // what every service was before, so old rows and API posts need nothing.
      // Not asked in Internet & TV either: a home internet plan is billed by the MONTH, which is neither answer. FPT's rows
      // are stored 'VND/month' (price-unit.ts MONTHLY_UNIT; src/lib/fpt-internet-partner.ts), a unit the edit path keeps
      // (core/listings.ts SERVICE_UNITS) — and a chip here would make an edit store "One-time" beside "/ month".
      { key: 'priceBasis', label: 'Pricing', labelVi: 'Cách tính giá', kind: 'toggle', excludeSubcats: ['visa-legal', 'esim', 'internet-tv'], options: [
        { value: 'hourly', label: 'Hourly', labelVi: 'Theo giờ' },
        { value: 'one-time', label: 'One-time', labelVi: 'Trọn gói' },
      ] },
      // DERIVED from the account, never asked. Profile.accountType already records whether
      // this seller onboarded as a business or an individual, so a chip here is a question
      // the app can answer itself — and one the seller could answer INCONSISTENTLY, ticking
      // "Individual" on a registered business. Still a live browse filter; only the asking
      // is gone (see askableFacetsFor + the write in createListingCore).
      { key: 'providerType', label: 'Provider', labelVi: 'Người cung cấp', kind: 'toggle', derived: true, options: [
        { value: 'individual', label: 'Individual', labelVi: 'Cá nhân' },
        { value: 'business', label: 'Business', labelVi: 'Doanh nghiệp' },
      ] },
      // ── Visa products ────────────────────────────────────────────────────────
      // A visa service is sold as an ORDINARY listing: one product = one entry type
      // at one processing speed, priced by whoever posts it on Listing.price. These
      // two facets are the product's parameters, so they ride in Listing.attributes
      // like every other facet — there is no separate visa pricing table and nothing
      // here encodes an amount. Scoped to `visa-legal` so cleaning/fitness/etc never
      // see them (same mechanism as motorbike `cc` vs car `litre`).
      //
      // ⚠️ BOTH ARE `optional`. Since 2026-10-14 the slot is e-visa only (legal work has its own
      // `legal-permits`) and open to every poster, but a visa EXTENSION or a provider who sells one
      // service for every entry type still has no single answer to give — and the owner's
      // launch-leniency policy forbids a gate that stops a publish for it. The e-visa surfaces
      // read these attributes defensively (parseVisaEntryType / parseVisaSpeedCode
      // answer null, never a guessed default), so an unset chip costs a product its
      // auto-fill, never a wrong government form.
      { key: 'visaEntryType', label: 'Entry type', labelVi: 'Loại nhập cảnh', kind: 'toggle',
        subcats: [VISA_SUBCATEGORY_SLUG], optional: true, options: VISA_ENTRY_TYPE_OPTIONS },
      // Turnaround as the BUYER reads it, worded once in src/lib/visa/speed.ts. The
      // submission cutoffs attached to each tier are an operational fact of the
      // provider, not a price, so they live in code — never in this admin-editable
      // data, and never as a number a client can send.
      { key: 'visaSpeed', label: 'Processing speed', labelVi: 'Tốc độ xử lý', kind: 'toggle',
        subcats: [VISA_SUBCATEGORY_SLUG], optional: true, options: VISA_SPEED_OPTIONS },
      // ── eSIM ─────────────────────────────────────────────────────────────────
      // Browse filters for the carrier catalogue. `optional` for the same leniency reason as the
      // visa chips: a resident posting here must not be stopped until they pick one.
      // `network` is whose TOWERS the SIM uses, not who sells it — iTel and Wintel ride VinaPhone,
      // VNSKY, Local and SIM FPT ride MobiFone — which is what decides coverage for the buyer.
      { key: 'planType', label: 'Plan type', labelVi: 'Loại gói', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: 'esim', label: 'eSIM', labelVi: 'eSIM' },
        { value: 'data', label: 'Data only', labelVi: 'Chỉ data' },
        { value: 'combo', label: 'Data + calls', labelVi: 'Data + gọi' },
      ] },
      { key: 'network', label: 'Network', labelVi: 'Hạ tầng mạng', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: 'viettel', label: 'Viettel', labelVi: 'Viettel' },
        { value: 'vinaphone', label: 'VinaPhone', labelVi: 'VinaPhone' },
        { value: 'mobifone', label: 'MobiFone', labelVi: 'MobiFone' },
        { value: 'vietnamobile', label: 'Vietnamobile', labelVi: 'Vietnamobile' },
      ] },
      // Who SELLS it — the brand on the receipt, which is not always whose towers it rides (above).
      { key: 'carrier', label: 'Carrier', labelVi: 'Nhà mạng', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: 'viettel', label: 'Viettel', labelVi: 'Viettel' },
        { value: 'vinaphone', label: 'VinaPhone', labelVi: 'VinaPhone' },
        { value: 'mobifone', label: 'MobiFone', labelVi: 'MobiFone' },
        { value: 'vietnamobile', label: 'Vietnamobile', labelVi: 'Vietnamobile' },
        { value: 'itel', label: 'iTel', labelVi: 'iTel' },
        { value: 'wintel', label: 'Wintel', labelVi: 'Wintel' },
        { value: 'vnsky', label: 'VNSKY', labelVi: 'VNSKY' },
        { value: 'local', label: 'Local', labelVi: 'Local' },
        { value: 'sim-fpt', label: 'SIM FPT', labelVi: 'SIM FPT' },
      ] },
      // How a FOREIGNER gets the eSIM — the question an expat or tourist has first. Read off each
      // carrier's own registration rules (data/esim-carriers.json): "online" means a passport is
      // accepted by the carrier's own online/app flow; "in a store" means the passport route exists
      // only at a counter; "Vietnamese ID" means no passport route is published at all.
      { key: 'foreigners', label: 'For foreigners', labelVi: 'Người nước ngoài', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: 'passport-online', label: 'Passport, online', labelVi: 'Hộ chiếu, mua online' },
        { value: 'passport-store', label: 'Passport, in a store', labelVi: 'Hộ chiếu, tại cửa hàng' },
        { value: 'vietnamese-id', label: 'Vietnamese ID needed', labelVi: 'Cần CCCD Việt Nam' },
      ] },
      // Plans only (the eSIM itself has no validity of its own). EXACT values, one chip each — owner,
      // 2026-09-25: "chips … how many gb/day and 30 days plan 1 day plan". Every option is listed up front
      // and the filter rail hides the ones with no listings, so only lengths that exist show. A new
      // length (say 60 days) is REFUSED by scripts/import-esim.ts until it gets an option here, rather
      // than silently filed under the nearest one.
      { key: 'validity', label: 'Validity', labelVi: 'Thời hạn', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: '1-day', label: '1 day', labelVi: '1 ngày' },
        { value: '3-days', label: '3 days', labelVi: '3 ngày' },
        { value: '5-days', label: '5 days', labelVi: '5 ngày' },
        { value: '7-days', label: '7 days', labelVi: '7 ngày' },
        { value: '10-days', label: '10 days', labelVi: '10 ngày' },
        { value: '15-days', label: '15 days', labelVi: '15 ngày' },
        { value: '30-days', label: '30 days', labelVi: '30 ngày' },
      ] },
      { key: 'dataStyle', label: 'Data allowance', labelVi: 'Kiểu data', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: 'daily', label: 'Per day', labelVi: 'Theo ngày' },
        { value: 'pool', label: 'One total pool', labelVi: 'Tổng dung lượng' },
        { value: 'unlimited', label: 'Unlimited', labelVi: 'Không giới hạn' },
      ] },
      // High-speed GB PER DAY, exact — for a throttled "unlimited" plan, the high-speed part before it
      // slows. A pool plan has no per-day figure and carries no value here. Same rule as validity: an
      // unlisted figure is refused by the importer, never rounded into a neighbour.
      { key: 'dailyData', label: 'Data per day', labelVi: 'Data mỗi ngày', kind: 'toggle', subcats: ['esim'], optional: true, options: [
        { value: '1gb', label: '1GB/day', labelVi: '1GB/ngày' },
        { value: '1-5gb', label: '1.5GB/day', labelVi: '1,5GB/ngày' },
        { value: '2gb', label: '2GB/day', labelVi: '2GB/ngày' },
        { value: '3gb', label: '3GB/day', labelVi: '3GB/ngày' },
        { value: '4gb', label: '4GB/day', labelVi: '4GB/ngày' },
        { value: '5gb', label: '5GB/day', labelVi: '5GB/ngày' },
        { value: '6gb', label: '6GB/day', labelVi: '6GB/ngày' },
        { value: '7gb', label: '7GB/day', labelVi: '7GB/ngày' },
        { value: '8gb', label: '8GB/day', labelVi: '8GB/ngày' },
        { value: '9gb', label: '9GB/day', labelVi: '9GB/ngày' },
        { value: '10gb', label: '10GB/day', labelVi: '10GB/ngày' },
        { value: '12gb', label: '12GB/day', labelVi: '12GB/ngày' },
      ] },
    ],
  },

  // 12 ── COMMUNITY & EVENTS ────────────────────────────────────────────────────
  {
    slug: 'community-events',
    name: 'Community',
    nameVi: 'Cộng đồng',
    icon: 'UsersRound',
    color: 'brand',
    description: 'Meetups, language exchange, classes, sports clubs, lost & found and volunteering.',
    types: ['event', 'free'],
    subcategories: [
      { slug: 'events-meetups', name: 'Events', nameVi: 'Sự kiện', icon: 'CalendarDays', keywords: ['event', 'meetup', 'party', 'sự kiện', 'gặp gỡ'] },
      { slug: 'language-exchange', name: 'Language', nameVi: 'Ngôn ngữ', icon: 'MessagesSquare', keywords: ['language exchange', 'conversation', 'giao lưu', 'trao đổi ngôn ngữ'] },
      { slug: 'classes-workshops', name: 'Classes', nameVi: 'Lớp học', icon: 'Presentation', keywords: ['class', 'workshop', 'course', 'lớp học', 'khóa học'] },
      { slug: 'sports-clubs', name: 'Sports', nameVi: 'Thể thao', icon: 'Volleyball', keywords: ['football', 'running', 'club', 'sports group', 'clb', 'chạy bộ'] },
      { slug: 'lost-found', name: 'Lost & Found', nameVi: 'Thất lạc', icon: 'PackageSearch', keywords: ['lost', 'found', 'mất', 'thất lạc', 'nhặt được'] },
      { slug: 'volunteers', name: 'Volunteers', nameVi: 'Tình nguyện', icon: 'HandHeart', keywords: ['volunteer', 'charity', 'cause', 'tình nguyện', 'từ thiện'] },
    ],
    facets: [
      { key: 'entryCost', label: 'Cost', labelVi: 'Chi phí', kind: 'toggle',
        subcats: ['events-meetups', 'language-exchange', 'classes-workshops', 'sports-clubs'], options: [
        { value: 'free', label: 'Free', labelVi: 'Miễn phí' },
        { value: 'paid', label: 'Paid', labelVi: 'Có phí' },
      ] },
      { key: 'eventFormat', label: 'Format', labelVi: 'Hình thức', kind: 'toggle',
        subcats: ['events-meetups', 'language-exchange', 'classes-workshops'], options: [
        { value: 'in-person', label: 'In person', labelVi: 'Trực tiếp' },
        { value: 'online', label: 'Online', labelVi: 'Trực tuyến' },
      ] },
    ],
  },

  // 13 ── TICKETS & TRAVEL ──────────────────────────────────────────────────────
  {
    slug: 'tickets-travel',
    name: 'Travel',
    nameVi: 'Du lịch',
    icon: 'Plane',
    color: 'sky',
    description: 'Event tickets, tours & experiences, transport, and visa runs.',
    types: ['sell', 'service', 'wanted'],
    subcategories: [
      { slug: 'event-tickets', name: 'Tickets', nameVi: 'Vé', icon: 'Ticket', keywords: ['ticket', 'concert', 'show', 'vé', 'vé sự kiện'] },
      { slug: 'tours', name: 'Tours', nameVi: 'Tour', icon: 'Map', keywords: ['tour', 'experience', 'trip', 'du lịch', 'trải nghiệm'] },
      { slug: 'transport', name: 'Transport', nameVi: 'Di chuyển', icon: 'BusFront', keywords: ['flight', 'bus', 'train', 'transfer', 'vé máy bay', 'xe khách'] },
      { slug: 'visa-runs', name: 'Visa runs', nameVi: 'Visa run', icon: 'Stamp', keywords: ['visa run', 'border run', 'visa run'] },
      { slug: 'vouchers', name: 'Vouchers', nameVi: 'Voucher', icon: 'TicketPercent', keywords: ['voucher', 'coupon', 'deal', 'ưu đãi'] },
    ],
    facets: [
      { key: 'ticketFormat', label: 'Format', labelVi: 'Hình thức vé', kind: 'toggle',
        subcats: ['event-tickets', 'vouchers'], options: [
        { value: 'e-ticket', label: 'E-ticket', labelVi: 'Vé điện tử' },
        { value: 'physical', label: 'Physical', labelVi: 'Vé giấy' },
        { value: 'voucher-code', label: 'Code', labelVi: 'Mã voucher' },
      ] },
      { key: 'tourDuration', label: 'Duration', labelVi: 'Thời lượng', kind: 'toggle',
        subcats: ['tours'], options: [
        { value: 'day-trip', label: 'Day trip', labelVi: 'Trong ngày' },
        { value: '2-3-days', label: '2–3 days', labelVi: '2–3 ngày' },
        { value: '4-plus-days', label: '4+ days', labelVi: 'Từ 4 ngày' },
      ] },
    ],
  },

  // 14 ── FOOD & DRINK ──────────────────────────────────────────────────────────
  {
    slug: 'food-drink',
    name: 'Food',
    nameVi: 'Ẩm thực',
    icon: 'UtensilsCrossed',
    color: 'brand',
    description: 'Home bakers & cooks, imported groceries, meal prep, catering, coffee & tea.',
    types: ['sell', 'service', 'wanted', 'wholesale'],
    subcategories: [
      { slug: 'home-baking', name: 'Homemade', nameVi: 'Nhà làm', icon: 'Cookie', keywords: ['baking', 'cake', 'homemade', 'bánh', 'nhà làm'] },
      { slug: 'groceries', name: 'Groceries', nameVi: 'Thực phẩm', icon: 'ShoppingBasket', keywords: ['groceries', 'imported', 'cheese', 'thực phẩm', 'nhập khẩu'] },
      { slug: 'meal-prep', name: 'Catering', nameVi: 'Suất ăn', icon: 'Salad', keywords: ['meal prep', 'catering', 'tiffin', 'suất ăn', 'đặt tiệc'] },
      { slug: 'coffee-tea', name: 'Coffee', nameVi: 'Cà phê', icon: 'Coffee', keywords: ['coffee', 'tea', 'beans', 'cà phê', 'trà'] },
    ],
    facets: [
      // Dietary tags are critical for the expat audience; ready-now vs pre-order.
      { key: 'dietary', label: 'Dietary', labelVi: 'Chế độ ăn', kind: 'toggle', options: [
        { value: 'vegetarian', label: 'Vegetarian', labelVi: 'Chay' },
        { value: 'vegan', label: 'Vegan', labelVi: 'Thuần chay' },
        { value: 'halal', label: 'Halal', labelVi: 'Halal' },
        { value: 'gluten-free', label: 'Gluten-free', labelVi: 'Không gluten' },
      ] },
      { key: 'orderType', label: 'Availability', labelVi: 'Tình trạng hàng', kind: 'toggle', options: [
        { value: 'ready-now', label: 'Ready now', labelVi: 'Có sẵn' },
        { value: 'pre-order', label: 'Pre-order', labelVi: 'Đặt trước' },
      ] },
    ],
  },
]

// ── Lookups ──────────────────────────────────────────────────────────────────
export const CATEGORY_BY_SLUG: Record<string, CategoryDef> = Object.fromEntries(
  TAXONOMY.map((c) => [c.slug, c]),
)

// Categories where a brand is meaningful (product categories). Client-safe; the
// server-only brand resolver (src/lib/brand.ts) re-exports this same set.
export const BRAND_CATEGORY_SLUGS = [
  'electronics', 'fashion-beauty', 'sports', 'vehicles', 'rentals', 'furniture-appliances', 'baby-kids', 'hobbies-sports',
] as const
export function categoryHasBrand(slug: string | null | undefined): boolean {
  return !!slug && (BRAND_CATEGORY_SLUGS as readonly string[]).includes(slug)
}

export function subcategoriesFor(categorySlug: string): SubcatDef[] {
  return CATEGORY_BY_SLUG[categorySlug]?.subcategories ?? []
}

/**
 * Subcategories a seller may NOT pick when POSTING on the marketplace edition (eno.vn), keyed
 * `category/subcategory`. Owner, 2026-09-30 (O-34, "do what's recommended"): a visa run is a
 * visa service, which the licensed sàn TMĐT does not offer, so eno.vn stops inviting new ones.
 * ⚠️ POSTING ONLY. The subcategory stays in TAXONOMY — browse, search, facets, storefronts and
 * every existing row are untouched, and eno.forum still offers it. The e-Visa subcategory
 * (services/visa-legal) is NOT in this set: the owner opened it to every poster on both editions on
 * 2026-10-14, behind a licence check (licenceCheckHold) — which retired O-34b's partner-only posting.
 * Visa runs were not part of that decision and stay hidden here.
 */
export const POST_HIDDEN_ON_MARKETPLACE: ReadonlySet<string> = new Set(['tickets-travel/visa-runs'])

/**
 * ⛔ e-VISA AND LEGAL & PERMITS LISTINGS GO LIVE AFTER A LICENCE CHECK (owner, 2026-10-14: "Anyone posts, live after
 * check", then for Legal & permits: "Check them too"). The /prohibited page says only a licensed business may list such
 * a service, and must show eno its licence before the listing goes live (Quy chế Article 5). So ANY account may post
 * into either licence aisle (LICENCE_CHECK_SUBCATEGORIES) on either edition, and a listing written there by anyone but
 * eno's own desk:
 *   · carries the provider's registered business name and licence number (providerLegalName / providerLicenceNo —
 *     src/lib/provider-licence.ts), both shown on its page;
 *   · is stored UNPUBLISHED (verified=false) and is published ONLY by Admin › Catalogue › Licence checks →
 *     'licence-approve', which compares the values with the copies the provider emailed and writes the approval stamp —
 *     the one stamp writer (src/lib/licence-stamp.ts);
 *   · goes back to the check whenever either value or the aisle changes (updateListingCore re-holds it).
 * Generic Activate never sets `verified` (api/admin/listings 'activate' writes the status only), and moderate 'approve'
 * — which has no UI — answers 409 licence_check_required for an unchecked row. Every publish of an EXISTING row ANDs
 * licenceClearedWhere / licenceClearedSql (the tripwire is in compliance/public-state-writes.test.ts), and
 * /api/cron/licence-holds (00:00 ICT) is the daily backstop that unpublishes any unchecked live row. Replaces O-34b
 * (2026-10-05), under which an ordinary seller could not post in the e-Visa aisle on eno.vn at all.
 * ⚠️ AN OFFICIAL PARTNER WAITS TOO (gate review, 2026-10-14): Seller.officialPartner says eno signed the business, not that
 * eno has seen a licence (GMBR plans trips, Hoàng Phi is a law firm) — the owner's rule is "until eno's team has seen the
 * provider's licence". VietKite's existing e-Visa listings are grandfathered by seller id only until the /prohibited
 * in-force date (LICENCE_GRANDFATHER, licence-stamp.ts); the sweep pulls any it has not had approved by then.
 * ⚠️ ONE PREDICATE, TWO WRITE PATHS: createListingCore (a new listing in an aisle) and updateListingCore (a move into or
 * between the aisles, a change of either value, or any edit of a row still waiting). An APPROVED listing stays live
 * through edits that change neither value nor its aisle — the check is of the provider, not the wording.
 */
export function licenceCheckHold(
  categorySlug: string, subcategorySlug: string | null | undefined, poster: { desk: boolean },
): boolean {
  return isLicenceCheckSlot(categorySlug, subcategorySlug) && !poster.desk
}

/**
 * WHERE A POST GOES WHEN NEITHER THE POSTER NOR A KEYWORD PICKED A SUBCATEGORY, for the categories that have a
 * catch-all. Services used to take its FIRST subcategory, which is the e-Visa slot — so "Dog walking, 2 hours" with no
 * pick filed as e-Visa (eno.forum did that already; with the slot open, eno.vn would have too). Every other category
 * keeps its first subcategory, as before.
 */
export const SUBCATEGORY_FALLBACK: Readonly<Record<string, string>> = { services: 'service-other' }

/**
 * ⛔ A TEACHER LOOKING FOR WORK IS A TEACHER PROFILE, NEVER A JOBS POST (owner, 2026-10-12: "someone created a job post
 * as a teacher profile which is our mistake so we have to mitigate it wont happen again"). Jobs › Teaching with the
 * "looking for work" intent (`wanted`) is the post a teacher makes when they meant /teachers/join: it lands where schools
 * do not look (they search /c/teachers), without the profile's protections — contact shared only on the teacher's own
 * tap, business-only messaging. Refused wherever a listing is written:
 *  · the post wizard (post-wizard.tsx): a card with the way in, and Publish held while the pair is chosen;
 *  · the create path (core/listings.ts createListingCore): an explicit pick AND a keyword guess — a guess of Teaching on
 *    a "looking for work" post comes from the poster's own words ("ESL teacher"), so it is the same post;
 *  · the edit path (updateListingCore): a MOVE into the pair, by subcategory or by intent. A row already there (posted
 *    before the rule) edits as usual.
 *  (The bulk core — CSV, /api/v1 bulk, MCP bulk, a sync — stores every Jobs row as hiring, `job`, so it cannot make one.)
 * Hiring (`job`) in Teaching, and "looking for work" in every other Jobs subcategory, are unchanged. Both editions: the
 * teacher form is live on both (teacher.eno.vn, teacher.eno.forum).
 */
export const TEACHER_SEEKING_POST = { category: 'jobs', subcategory: 'teaching', listingType: 'wanted' } as const

/**
 * ⛔ A JOB HAS NO CONDITION (2026-10-19): the condition is free text (60 characters) printed as a chip under the title, a job
 * is not "new" or "used", and the post form never asks a job for one — so a value an API client, a CSV or a sync row sends
 * for a Jobs listing (either intent) is stored as null by create, edit and the bulk core, and the job page prints none: no
 * words on a job page go round the job-text screen (job-listing.ts jobTextProblem) through it.
 */
export const storesCondition = (categorySlug: string | null | undefined): boolean => categorySlug !== 'jobs'

/** Is this the Jobs › Teaching "looking for work" post a teacher profile replaces (TEACHER_SEEKING_POST)? */
export function isTeacherSeekingPost(categorySlug: string, listingType: string | null | undefined, subcategorySlug: string | null | undefined): boolean {
  return categorySlug === TEACHER_SEEKING_POST.category && listingType === TEACHER_SEEKING_POST.listingType && subcategorySlug === TEACHER_SEEKING_POST.subcategory
}

/**
 * The refusal beside the code `teacher_profile_instead` (POST + PATCH /api/listings as `message`; /api/v1 in English).
 * It NAMES BOTH WAYS OUT (gate, 2026-10-12): a school that picked the wrong intent chooses Hiring; a keyword guess of
 * Teaching that refused a poster who never picked it — "Looking for work as an English-speaking receptionist" — picks
 * any other aisle. The post wizard types the same
 * sentences inline for the i18n harvest (taxonomy.post-picker.test.ts holds them equal). No apostrophes in the English
 * half: the harvester reads single-quoted strings only.
 */
export const TEACHER_PROFILE_REFUSAL = {
  en: 'Teachers looking for work: create a teacher profile instead. Schools search teacher profiles and message you directly. Hiring a teacher? Choose Hiring. Not looking for teaching work? Pick another subcategory.',
  vi: 'Giáo viên tìm việc: hãy tạo hồ sơ giáo viên. Các trường tìm hồ sơ giáo viên và nhắn tin trực tiếp cho bạn. Bạn đang tuyển giáo viên? Hãy chọn Tuyển dụng. Không tìm việc dạy học? Hãy chọn danh mục con khác.',
} as const

/** Is this subcategory offered in the post picker on this edition? `marketplace` is a parameter (defaulting to the
 *  build's edition) so the test can pin both editions in one process. */
export function isPostableSubcategory(
  categorySlug: string, subcategorySlug: string | null | undefined, marketplace: boolean = IS_MARKETPLACE,
): boolean {
  if (!subcategorySlug) return true
  return !(marketplace && POST_HIDDEN_ON_MARKETPLACE.has(`${categorySlug}/${subcategorySlug}`))
}

/**
 * The post wizard's subcategory chips: `subcategoriesFor` minus what this edition does not offer
 * for NEW posts. `keep` is the subcategory already on the form — an edited listing, a restored
 * draft — and stays listed even when hidden, so the chip row never loses the value it is showing
 * and a seller editing an old visa-run listing is not silently moved out of it.
 */
export function postableSubcategoriesFor(
  categorySlug: string, keep?: string | null, marketplace: boolean = IS_MARKETPLACE,
): SubcatDef[] {
  return subcategoriesFor(categorySlug).filter((s) => s.slug === keep || isPostableSubcategory(categorySlug, s.slug, marketplace))
}

// Facets for a category, narrowed to a subcategory when given. A facet with
// `subcats` only shows for those subcategories (e.g. cc engine for motorbikes, L
// for cars); facets without `subcats` always show. Passing no subcategory hides
// subcategory-specific facets (can't know which engine unit applies yet).
export function facetsFor(categorySlug: string, subcategorySlug?: string | null): FacetDef[] {
  const all = CATEGORY_BY_SLUG[categorySlug]?.facets ?? []
  return all.filter((f) => {
    if (f.excludeSubcats && subcategorySlug && f.excludeSubcats.includes(subcategorySlug)) return false
    return !f.subcats || (!!subcategorySlug && f.subcats.includes(subcategorySlug))
  })
}

// Range facets (numeric slider + min/max filter) for a category (+subcategory).
export function rangeFacetsFor(categorySlug: string, subcategorySlug?: string | null): (FacetDef & { range: RangeMeta })[] {
  return facetsFor(categorySlug, subcategorySlug).filter((f): f is FacetDef & { range: RangeMeta } => f.kind === 'range' && !!f.range)
}

/**
 * ⛔ THE URL PARAM A FILTER ON FACET `key` TRAVELS UNDER, ON THE VIEW (category, subcategory) — ONE MAPPING (2026-10-09).
 * A range facet of the view goes by its numeric COLUMN, `range_<column>` (the feed range-queries the column —
 * attr-match.ts rangeWhereFrom); every other key goes by itself, `attr_<key>`. The explorer writes its request and its
 * URL through it (explorer-url.ts applyFilterParams), a saved search writes its link — the alert's own where and the
 * notification's deep link — through it (saved-search.ts toUrlParams), and parseFilterParams reads it back. The saved
 * search had its own copy that wrote every key as `attr_<key>`: a range alert matched no row, and its link opened
 * without the range.
 * ⚠️ `'all'` / null / undefined subcategory = no subcategory, exactly as facetsFor reads it.
 */
export function facetParamName(key: string, categorySlug: string | null | undefined, subcategorySlug?: string | null): string {
  const sub = subcategorySlug && subcategorySlug !== 'all' ? subcategorySlug : null
  const range = categorySlug ? rangeFacetsFor(categorySlug, sub).find((f) => f.key === key) : undefined
  return range ? `range_${range.range.column}` : `attr_${key}`
}

// Allow-list of columns a `range_<col>` query param may target — guards the API
// from filtering on an arbitrary client-supplied field name.
export const RANGE_COLUMNS: readonly RangeColumn[] = ['year', 'mileageKm', 'engineL', 'engineCc', 'areaM2', 'salaryM']
export function isRangeColumn(s: string): s is RangeColumn {
  return (RANGE_COLUMNS as readonly string[]).includes(s)
}

export function typesFor(categorySlug: string): ListingType[] {
  return CATEGORY_BY_SLUG[categorySlug]?.types ?? ['sell']
}

// ── Money: the currency a listing is stored in ───────────────────────────────
// ⚠️ EVERY LISTING ON eno IS PRICED IN ĐỒNG. No category, no subcategory, no seller
// is an exception — including the e-Visa storefront, whose admin prices each product
// in VND exactly like every other seller (owner, 2026-07-22). A buyer who is charged
// in dollars is SHOWN the USD equivalent of that VND price and charged a
// SERVER-ISSUED quote of it; the conversion is a display/checkout concern and never
// a stored listing currency. A short-lived rule that stored visa products as '$'
// (f7f8ca40) was reverted for exactly this reason — do not reintroduce it.
//
// There is therefore no currency picker anywhere and a client can never send one:
// the whole money shape is DERIVED here, and the literal types below are the
// enforcement (an attempt to return anything but ₫/VND is a type error).

export type ListingMoney = {
  /** Listing.currency — the symbol stored on the row and rendered by <Price>. */
  currency: '₫'
  /** Listing.priceUnit — the suffix <Price> appends ('' = none, 'VND' = none). */
  priceUnit: string
  /** ISO code for ad/analytics payloads (Meta CAPI). Never for display. */
  isoCode: 'VND'
}

/**
 * The money shape a listing must be stored with — the ONE place either half is
 * decided, so a post and a later edit can never contradict each other.
 *
 * Always đồng. The only thing that varies is the price UNIT, which follows the
 * intent: monthly for rent/job, per-service for a service, bare otherwise.
 *
 * `categorySlug`/`subcategorySlug` stay in the contract because every caller knows
 * them and a future unit rule may want them — but they DO NOT and must not affect
 * the currency. Nor does the seller: the old `visaShopSeller` flag is gone.
 */
export function listingMoneyFor(input: {
  categorySlug: string
  subcategorySlug?: string | null
  listingType?: string | null
  /**
   * The period a RENT price is quoted per. Omitted (or null) means monthly — the property importers
   * omit it. Two writers pass it: the vehicle-rental importer (scripts/import-vehicle-rentals.ts — a
   * self-drive car is priced per DAY, and storing that figure as 'VND/month' would print
   * "850,000 đ / month" on a car that costs that per day), and createListingCore, which reads the
   * seller's "Kỳ thuê" chip from the posted attributes, so "Theo ngày" stores 'VND/day' rather than
   * the old unconditional monthly.
   * ⚠️ IGNORED for every listingType but 'rent' — a job's unit is its own business (job-listing.ts).
   * ⚠️ A value read from ATTRIBUTES goes through rentalPeriodOf() first ('long-term' → monthly, junk
   * → null): RENT_UNIT has no 'long-term' key, and an unmapped period would stamp "VND/undefined".
   * ⚠️ THE EDIT PATH CALLS THIS ONLY WHEN THE INTENT CROSSES THE JOB BOUNDARY (core/listings.ts
   * updateListingCore — Wanted → Job takes 'VND/month', Job → Wanted takes 'VND'; the jobs category
   * offers no 'rent'), WHEN IT CROSSES THE RENT BOUNDARY (Rent → Wanted takes 'VND', Wanted → Rent the
   * unit of its period), OR WHEN A RENT ROW'S `rentalPeriod` ATTRIBUTE ACTUALLY CHANGES — and then from
   * the period the row will have. A save that leaves the intent and the period alone never re-stamps,
   * so a stored 'VND/day' cannot drift to monthly. (listings.currency.test.ts holds the guard.)
   */
  rentalPeriod?: RentalPeriod | null
  /**
   * How a SERVICE is charged — the `priceBasis` facet, read through servicePriceBasisOf() (owner, 2026-10-14). 'hourly'
   * stamps 'VND/hour' on a service or a services Wanted (a budget per hour), and ONLY where the facet applies
   * (servicePriceBasisApplies): sanitizeAttributes keeps any key, so a stray 'hourly' on an e-Visa or eSIM row — or on
   * another category — must not make its price a rate. Anything else keeps the type's unit.
   */
  priceBasis?: ServicePriceBasis | null
}): ListingMoney {
  const t = input.listingType
  const hourly = input.priceBasis === 'hourly' && (t === 'service' || t === 'wanted') && servicePriceBasisApplies(input.categorySlug, input.subcategorySlug)
  return {
    currency: '₫',
    // A service price is the price OF that service, not a starting bid (owner, 2026-07-22:
    // "we dont need broad from, exact price"). "(from)" invited a haggle the seller never
    // offered and made every service card read as an estimate.
    // teacher: `price` stays 0; the expected monthly salary lives in salaryM (a range facet).
    priceUnit: t === 'rent' ? `VND/${RENT_UNIT[input.rentalPeriod ?? 'monthly']}`
      : t === 'job' || t === 'teacher' ? 'VND/month' : hourly ? 'VND/hour' : t === 'service' ? 'VND/service' : 'VND',
    isoCode: 'VND',
  }
}

// ── Pay: a JOB is paid a SALARY, it is not priced (owner, 2026-10-01) ───────────────────────
// "when posting a job we have price — if job selected it should be salary and urgent hire etc."
// The post wizard asked an employer for a price (×1,000 chips, Negotiable / Fixed price) next to
// the jobs Salary facet, and the price was what every card, map pin and PDP then printed.
//
// ⛔ THE SALARY FACET (`salaryM`, million ₫ / month) IS A JOB'S ONLY PAY INPUT, AND `price` IS
// DERIVED FROM IT ON THE SERVER — create AND edit, web wizard, /api/v1, MCP, bulk, sync. A client's
// `price` on a job is never stored as sent: when the call carries no `salaryM`, the price is READ AS
// THE MONTHLY SALARY in đồng (`salaryMFromPrice`: whole millions, rounded DOWN, clamped) — one rule on
// every path, the one the bulk CSV (which has no salary column) always needed — and the stored price
// is then derived from that salary like any other. `price` is kept (rather than zeroed) because that is
// exactly how a LINKED job that states one monthly figure is stored (job-listing.ts `parseJobPay`:
// price = the amount, salaryM = the amount in millions), so a user-posted job reads on every card,
// map popup, compact row and PDP headline the same way an imported one does — "45,000,000 đ /
// month" — through the code those surfaces already run. No salary → price 0 → <Price>'s "Salary:
// negotiable" (an employer's own job: `linked={false}`, the words the wizard's preview and the PDP use),
// while a LINKED job at 0 keeps "Salary: see details" (its pay is stated on the original posting).
// ⛔ AND A JOB TAKES NO OFFERS: `takesOffers()` below is false for one whatever the stored
// `negotiable` says — a salary is not haggled through the offer slider, and a job row written
// before this rule (negotiable defaulted to true) must not keep the Counter button.
// ⚠️ 'job' ONLY, NOT THE WHOLE JOBS CATEGORY: a `wanted` post there keeps its own flow (a budget,
// fixed, no urgency — see the wizard). Only the jobs category offers the 'job' intent.

/** True when a listing of this intent is paid a salary (`salaryM`) instead of carrying a price. */
export function paysSalary(listingType: string | null | undefined): boolean {
  return listingType === 'job'
}

/** The stored `price` of a salary-paid listing: salaryM × 1,000,000 ₫ (per month), 0 when unstated. */
export function salaryPriceFor(salaryM: number | null | undefined): number {
  return typeof salaryM === 'number' && Number.isFinite(salaryM) && salaryM > 0 ? Math.round(salaryM) * 1_000_000 : 0
}

/** The Salary facet's range for a category ({min 0, max 100, step 1} for jobs), or undefined. */
function salaryRangeFor(categorySlug: string): RangeMeta | undefined {
  return rangeFacetsFor(categorySlug).find((f) => f.range.column === 'salaryM')?.range
}

/**
 * A job's salary (`salaryM`, whole millions ₫ / month) read from a đồng AMOUNT — the `price` an API
 * client, a bulk/sync row or a pre-salary-rule job carries. null when it states no monthly salary
 * (not a number, or under 1,000,000 ₫).
 * ⚠️ ROUNDED DOWN, NEVER TO THE NEAREST: the facet holds whole millions, and a 12,500,000 ₫ job that
 * came out as 13 tr/tháng would advertise pay the employer never offered (review, 2026-10-01). The
 * imported jobs floor the same way (job-listing.ts parseJobPay).
 */
export function salaryMFromPrice(price: unknown, categorySlug = 'jobs'): number | null {
  const n = typeof price === 'number' ? price : typeof price === 'string' && price.trim() !== '' ? Number(price) : NaN
  if (!Number.isFinite(n) || n < 1_000_000) return null
  const r = salaryRangeFor(categorySlug)
  const m = Math.floor(n / 1_000_000)
  return r ? Math.min(Math.max(m, r.min), r.max) : m
}

/**
 * What an employer TYPED in the post wizard's Salary box ("million ₫ / month"), as whole millions —
 * or null for an empty box. UNCLAMPED (the box clamps on blur, like every range spec).
 *
 * ⛔ THE GENERIC SPEC BOX STRIPS EVERY NON-DIGIT, AND ON A SALARY THAT IS A WRONG PAY, NOT A TYPO:
 * "8.5" and "8,5" became 85 (85,000,000 đ / month), and the full amount "8.000.000" became 8000000,
 * clamped to 100 tr. People write pay all of those ways (review, 2026-10-01), so this reads them:
 *   · only the FIRST number counts — "10-15", "15tr", "8 000 000" give 10, 15, 8;
 *   · "." / "," followed by groups of exactly three digits is a thousands separator ("8.000.000",
 *     "8,000,000"); any other single "." or "," is a decimal point ("8.5", "8,5");
 *   · a figure past the box's scale is an amount, not millions: ≥ 1,000,000 is đồng ("8000000" → 8);
 *     1,000–999,999 is thousands of đồng when that lands in range ("8000", "8.000" → 8 — the "k" way
 *     of writing pay), else đồng (500000 → 0, never 100 tr);
 *   · fractions round DOWN to whole millions ("8.5" → 8), for the reason `salaryMFromPrice` gives.
 * The line under the box prints the result as it will be posted, so whatever this decides is seen.
 */
export function parseSalaryInput(raw: string, max = 100): number | null {
  const token = raw.match(/\d[\d.,]*/)?.[0]
  if (!token) return null
  const t = token.replace(/[.,]+$/, '')
  let n: number
  if (/^\d{1,3}([.,]\d{3})+$/.test(t)) n = Number(t.replace(/[.,]/g, ''))
  else {
    const seps = t.match(/[.,]/g) ?? []
    if (seps.length === 0) n = Number(t)
    else {
      // Several separators that are not clean thousands groups: the LAST is the decimal point.
      const i = Math.max(t.lastIndexOf('.'), t.lastIndexOf(','))
      n = Number(`${t.slice(0, i).replace(/[.,]/g, '')}.${t.slice(i + 1)}`)
    }
  }
  if (!Number.isFinite(n)) return null
  if (n >= 1_000_000) n = n / 1_000_000
  else if (n >= 1000) n = n / 1000 <= max ? n / 1000 : n / 1_000_000
  return Math.floor(n)
}

/** Whether a buyer may send an OFFER on this listing: its own `negotiable`, and never on a job or a Wanted ad. */
export function takesOffers(l: { negotiable: boolean; listingType?: string | null }): boolean {
  return l.negotiable && !offerlessType(l.listingType)
}

/**
 * An intent no offer is ever made on, whatever the stored `negotiable`: a job (its salary is not haggled) and a WANTED ad —
 * the poster is the one buying or looking, so there is no asking price to offer against, and the post form hides the
 * offers choice for it. Every Wanted ad was still stored negotiable=true (sweep 2026-10-22), so its page opened the offer
 * slider; createListingCore / updateListingCore store false for both, and takesOffers refuses both for rows stored before.
 */
export function offerlessType(listingType: string | null | undefined): boolean {
  return paysSalary(listingType) || listingType === 'wanted'
}

/**
 * The intent a NEW listing is stored with — the one rule createListingCore applies, exported so
 * a route can tell a salary-paid post (no price to validate) before it reaches the core.
 */
export function resolveListingType(categorySlug: string, requested: unknown): ListingType {
  const allowed = typesFor(categorySlug)
  const req = String(requested ?? '').trim()
  return (allowed as string[]).includes(req) ? (req as ListingType) : allowed[0]
}

/** The `rentalPeriod` facet values a rent price can be quoted per (taxonomy: rentals › Rental period).
 *  'long-term' is a chip, not a unit — a long-term rent is still quoted per month. */
export type RentalPeriod = 'hourly' | 'daily' | 'weekly' | 'monthly'
/** The <Price> suffix each period stores ('VND/day' renders "/ day", translated). */
const RENT_UNIT: Record<RentalPeriod, 'hour' | 'day' | 'week' | 'month'> = {
  hourly: 'hour', daily: 'day', weekly: 'week', monthly: 'month',
}

/**
 * The period a rent price is quoted per, read from a listing's `rentalPeriod` attribute (the JSON
 * string a row stores, or the object a client sends). The ONE normaliser both write paths use before
 * stamping a unit: 'long-term' is a chip, not a unit, so it reads as 'monthly'; anything else that is
 * not a RENT_UNIT key (absent, junk, a stale value) reads as null — never "VND/undefined".
 */
export function rentalPeriodOf(attributes: unknown): RentalPeriod | null {
  const v = attributeBag(attributes)?.rentalPeriod
  if (v === 'long-term') return 'monthly'
  return typeof v === 'string' && Object.hasOwn(RENT_UNIT, v) ? (v as RentalPeriod) : null
}

/**
 * The period a STORED rent unit says ('VND/day' → 'daily'), or null for a bare 'VND', a non-rent unit
 * or junk — the reverse of RENT_UNIT. The edit form reads it because the stored unit is what buyers
 * see: a row stamped 'VND/month' before the period chip counted must open saying "/ tháng", not the
 * "/ ngày" its forgotten chip would suggest (post-wizard.tsx initAttrsFromEdit).
 */
/** How a service is charged (the services › Pricing facet, 2026-10-14). */
export type ServicePriceBasis = 'hourly' | 'one-time'

/** The basis a listing's attributes state — the JSON string a row stores, or the object a client sends; null when absent
 *  or not one of the two (an absent basis is read as one-time by listingMoneyFor). */
export function servicePriceBasisOf(attributes: unknown): ServicePriceBasis | null {
  const v = attributeBag(attributes)?.priceBasis
  return v === 'hourly' || v === 'one-time' ? v : null
}

/** Whether this category/subcategory is charged by the `priceBasis` facet at all — services, but not e-Visa, eSIM or Internet & TV. */
export function servicePriceBasisApplies(categorySlug: string, subcategorySlug?: string | null): boolean {
  return facetsFor(categorySlug, subcategorySlug).some((f) => f.key === 'priceBasis')
}

/** The attributes JSON minus a `priceBasis` this category/subcategory does not ask (e-Visa, eSIM, any other category): a
 *  stale answer is never STORED where it stamps nothing, so it cannot surface later on a move (gate, 2026-10-14). The
 *  SAME string when nothing is dropped; null when nothing is left. */
export function withoutInapplicablePriceBasis(json: string | null, categorySlug: string, subcategorySlug?: string | null): string | null {
  const bag = attributeBag(json)
  if (!bag || !('priceBasis' in bag) || servicePriceBasisApplies(categorySlug, subcategorySlug)) return json
  delete bag.priceBasis
  return Object.keys(bag).length ? JSON.stringify(bag) : null
}

/** The attributes JSON with `priceBasis` set to `basis`, or removed when `basis` is null — the rest untouched. The SAME
 *  string when it already says so; null when nothing is left. */
export function withPriceBasis(json: unknown, basis: ServicePriceBasis | null): string | null {
  const bag = attributeBag(json) ?? {}
  const had = typeof json === 'string' ? json : json == null ? null : JSON.stringify(json)
  if ((bag.priceBasis ?? null) === basis) return had
  if (basis) bag.priceBasis = basis
  else delete bag.priceBasis
  return Object.keys(bag).length ? JSON.stringify(bag) : null
}

/** The basis a STORED unit says, for the wizard's edit seed: 'VND/hour' is hourly, any other service unit one-time
 *  (rows posted before the chip existed carry 'VND/service', a bare 'VND' or nothing). */
export function servicePriceBasisOfUnit(priceUnit: string | null | undefined): ServicePriceBasis {
  return priceUnit === 'VND/hour' ? 'hourly' : 'one-time'
}

export function rentalPeriodOfUnit(priceUnit: string | null | undefined): RentalPeriod | null {
  const unit = typeof priceUnit === 'string' ? priceUnit.replace(/^VND\//, '') : ''
  return (Object.keys(RENT_UNIT) as RentalPeriod[]).find((p) => RENT_UNIT[p] === unit) ?? null
}

/**
 * Display-only fields. Never facets — they have no option list — and never machine-translated on
 * the PDP: `author`/`publisher` are NAMES (translating a person is the bug this list exists for),
 * and `sizes` is the merchant's own size run verbatim ("S–XXL", "US 7–12", "5-6 YRS"), which is a
 * notation, not prose. The `size` / `shoeSize` CHIPS are the filterable version of the same fact;
 * this is the line that tells a shopper what is actually on the shelf, including the size systems
 * the chips decline to model.
 */
export const FREE_TEXT_ATTRIBUTES = ['author', 'publisher', 'sizes'] as const

/** The book shelves of books-stationery — where FREE_TEXT_ATTRIBUTES belong (freeTextAttributesFor). */
export const BOOK_SUBCATEGORIES: ReadonlySet<string> = new Set(['literature', 'self-help-business', 'childrens-books', 'textbooks-exam', 'languages-dictionaries', 'comics-manga', 'books-other'])

/**
 * The FREE_TEXT_ATTRIBUTES a placement carries: all of them on a book shelf, none anywhere else. The ONE
 * rule for "where do these keys belong" — listing-enrich writes them only there, and the post wizard
 * keeps one across a subcategory change only when the new shelf carries it (subcategoryChangeReset): a
 * hidden author left on a re-filed listing would still publish, invisibly to the seller who moved it.
 */
export function freeTextAttributesFor(categorySlug: string, subcategorySlug: string | null | undefined): readonly string[] {
  return categorySlug === 'books-stationery' && !!subcategorySlug && BOOK_SUBCATEGORIES.has(subcategorySlug) ? FREE_TEXT_ATTRIBUTES : []
}

/**
 * A job listing's text facts (scripts/import-jobs.ts writes them; the PDP Details renders them with
 * these labels, verbatim — machine translation would mangle a company name or a pay range).
 * ⚠️ A SEPARATE LIST FROM FREE_TEXT_ATTRIBUTES ON PURPOSE: that one also widens what listing-enrich may
 * write onto book listings, and none of these belongs on a book. And `salaryText`, never `salary`:
 * `salary` is the jobs RANGE facet's key (column salaryM), and a text value under it would collide.
 */
export const JOB_TEXT_ATTRIBUTES: Record<string, { label: string; labelVi: string }> = {
  employer: { label: 'Employer', labelVi: 'Nhà tuyển dụng' },
  salaryText: { label: 'Salary', labelVi: 'Mức lương' },
  postedOn: { label: 'Posted', labelVi: 'Ngày đăng' },
  applyBy: { label: 'Apply by', labelVi: 'Hạn nộp hồ sơ' },
  source: { label: 'Source', labelVi: 'Nguồn' },
}

/**
 * ⛔ THE LABEL THE LISTING PAGE'S DETAILS PRINTS FOR AN ATTRIBUTE KEY — ONE FUNCTION, read by the page itself
 * (listings/[id]/(pdp)/page.tsx) and by the job-text screen, which judges each attribute of a hiring post as the page prints
 * it, "label: value" (core/listings.ts jobTextFields; 2026-10-19): a job's text fact's own pair (JOB_TEXT_ATTRIBUTES, a
 * `job` intent only), else the facet's pair (any facet of the placement but a filter-only one), else the RAW KEY humanized
 * ("visaSponsorship" → "visa sponsorship"), which the page prints through <Tr> with its first letter raised. A key an API
 * client invented ({ visaSponsorship: 'yes' }) therefore reads "Visa sponsorship: yes" to the screen, exactly as the page
 * shows it. `en` is the English label as printed.
 */
export type DetailRowLabel = { jobText?: { label: string; labelVi: string }; facet?: FacetDef; rawKey: string; en: string }
export function detailRowLabel(key: string, place: { categorySlug: string; subcategorySlug?: string | null; listingType?: string | null }): DetailRowLabel {
  const jobText = place.listingType === 'job' && Object.hasOwn(JOB_TEXT_ATTRIBUTES, key) ? JOB_TEXT_ATTRIBUTES[key] : undefined
  const facet = !jobText ? facetsFor(place.categorySlug, place.subcategorySlug).filter((f) => !f.filterOnly).find((f) => f.key === key) : undefined
  const rawKey = key.replace(/([A-Z])/g, ' $1').toLowerCase()
  const label = jobText?.label ?? facet?.label ?? rawKey
  return { jobText, facet, rawKey, en: label.charAt(0).toUpperCase() + label.slice(1) }
}

/**
 * Subcategories that became a CATEGORY: `from` category + subcategory → `to` category, no subcategory.
 * ⚠️ A saved link or back-button URL still says `category=hobbies-sports&subcategory=books`, and the feed
 * filters on both together, so without this it would show an empty aisle rather than the books.
 */
const LEGACY_SUBCATEGORY_MOVES: { from: string; sub: string; to: string; dropParams: string[] }[] = [
  // `attr_bookLanguage` is dropped: that chip only exists under a BOOK subcategory, so on the bare aisle it
  // would keep filtering with no visible control to clear it.
  { from: 'hobbies-sports', sub: 'books', to: 'books-stationery', dropParams: ['attr_bookLanguage'] },
]

/** A copy of `params` with any moved subcategory rewritten; the same object when nothing matched. */
export function migrateLegacyCategoryParams(params: URLSearchParams): URLSearchParams {
  const move = LEGACY_SUBCATEGORY_MOVES.find((m) => params.get('category') === m.from && params.get('subcategory') === m.sub)
  if (!move) return params
  const next = new URLSearchParams(params)
  next.set('category', move.to)
  next.delete('subcategory')
  for (const p of move.dropParams) next.delete(p)
  return next
}

/**
 * THE SUBCATEGORY KEYWORD MATCH — whole words, marks kept, the longest phrase wins.
 *
 * ⛔ IT WAS `text.includes(keyword)` OVER THE SUBCATEGORIES IN ARRAY ORDER, FIRST HIT WINS (nav audit N11,
 * 2026-10-05). "Tủ lạnh Toshiba 180L" under Nhà cửa › Điện máy was offered "Gợi ý: Tủ kệ?": storage's 'tủ'
 * sits before white-goods' 'tủ lạnh'. The same shape sent "Ốp lưng iPhone" to Phones ('iphone' before 'ốp
 * lưng'), "Sạc dự phòng" to Cables ('sạc'), "Camera giám sát" to Cameras, and — by substring — "Taxi to the
 * airport" to Legal & permits ('tax'), "Shimano bike parts" to Motorbike ('sh'). Now:
 *  · WHOLE WORDS. The boundary is any character that is not a letter or a mark IN ANY SCRIPT (`\p{L}\p{M}`):
 *    JavaScript's `\b` is ASCII-only, so it sees a "boundary" inside "tủ" between t and ủ. ⚠️ A DIGIT IS A
 *    BOUNDARY (gate, 2026-10-05): model titles glue the number on — "iPhone13 128GB", "Honda SH150i",
 *    "Vision2022" — and with digits counted as letters those lost their keyword and their auto-filing.
 *    (English compounds stay a known miss: 'bike' is not found in "motorbike".) An English keyword of three letters or more also takes its plural ("toys", "watches"); a two-letter
 *    code does not — 'it' is not "its", 'pc' is not "pcs".
 *  · MARKS ARE PART OF THE WORD. Text and keyword are NFC-normalised (a decomposed "ủ", which some
 *    keyboards type, is the same letter as the precomposed one) and lower-cased, never folded: 'tủ' does not
 *    match "tự", "tư" or an unaccented "tu" — the folded forms collide on every short Vietnamese word.
 *  · THE LONGEST MATCHED KEYWORD WINS ('tủ lạnh' over 'tủ', 'máy tính bảng' over 'máy tính'), counted in
 *    characters; a tie keeps the taxonomy's array order, which is all the order decided before.
 * Pure and client-safe: the post wizard's chip runs it on every title keystroke, so each keyword's pattern
 * is compiled once (the keyword set is the taxonomy's, so the cache is bounded).
 */
const KEYWORD_WORD = String.raw`\p{L}\p{M}`
const KEYWORD_PATTERNS = new Map<string, { re: RegExp; length: number }>()

/** The text as the keyword match reads it: NFC, lower case, marks kept. */
function keywordText(text: string): string {
  return (text || '').normalize('NFC').toLowerCase()
}

function keywordPattern(keyword: string): { re: RegExp; length: number } {
  let p = KEYWORD_PATTERNS.get(keyword)
  if (!p) {
    const k = keywordText(keyword).trim()
    // Words of a phrase are separated by any run of whitespace ("tủ  lạnh", a line break in a description).
    const body = k.split(/\s+/).map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join(String.raw`\s+`)
    const plural = k.length >= 3 && /[a-z]$/.test(k) ? '(?:e?s)?' : ''
    p = { re: new RegExp(`(?:^|[^${KEYWORD_WORD}])${body}${plural}(?![${KEYWORD_WORD}])`, 'u'), length: k.length }
    KEYWORD_PATTERNS.set(keyword, p)
  }
  return p
}

/** The length of the longest of `keywords` that `text` (already keywordText) holds as whole words; 0 for none. */
function longestKeywordIn(keywords: readonly string[], text: string): number {
  let best = 0
  for (const k of keywords) {
    const p = keywordPattern(k)
    if (p.length > best && p.re.test(text)) best = p.length
  }
  return best
}

/**
 * The best subcategory slug for a free text, or undefined when no keyword matches: the post wizard's
 * "Gợi ý / Suggestion" chip (from the title) and createListingCore's fallback for a post that arrives with
 * no subcategory (title + description). The rule is the block above.
 */
export function suggestSubcategory(categorySlug: string, text: string): string | undefined {
  const hay = keywordText(text)
  if (!hay.trim()) return undefined
  let best: { slug: string; length: number } | undefined
  for (const s of subcategoriesFor(categorySlug)) {
    const length = longestKeywordIn(s.keywords, hay)
    if (length > (best?.length ?? 0)) best = { slug: s.slug, length }
  }
  return best?.slug
}

/**
 * The subcategory a NEW post is filed under: the one picked, else what its title reads as, else what the title and
 * description read as, else the category's catch-all, else its first. The create route files by it (core/listings.ts) and the
 * post form asks it for the photo minimum (publish-guard minPhotosFor), so both answer alike.
 * TITLE FIRST (gate, 2026-10-05): the longest keyword wins, and a description names the extras — "Honda Vision 2022" +
 * "kèm mũ bảo hiểm" must stay a motorbike. The description is read only when the title alone matches nothing.
 */
export function filedSubcategory(categorySlug: string, picked: string | null | undefined, title: string, description: string, marketplace: boolean): string | null {
  const subs = subcategoriesFor(categorySlug).filter((s) => isPostableSubcategory(categorySlug, s.slug, marketplace))
  if (picked && subs.some((s) => s.slug === picked)) return picked
  const suggested = suggestSubcategory(categorySlug, title) ?? suggestSubcategory(categorySlug, `${title} ${description}`)
  if (suggested && subs.some((s) => s.slug === suggested)) return suggested
  return subs.find((s) => s.slug === SUBCATEGORY_FALLBACK[categorySlug])?.slug ?? subs[0]?.slug ?? null
}

/**
 * Does one subcategory's OWN keyword list match the text (whole words, as above)? The post wizard offers no
 * suggestion while the subcategory the seller chose already matches the title (N11): "Tủ lạnh Toshiba" filed
 * under Điện máy is filed right, and a nudge elsewhere would only second-guess a correct pick.
 */
export function subcategoryMatchesText(categorySlug: string, subcategorySlug: string, text: string): boolean {
  const sub = subcategoriesFor(categorySlug).find((s) => s.slug === subcategorySlug)
  return !!sub && longestKeywordIn(sub.keywords, keywordText(text)) > 0
}

// Back-compat shape for the existing SUBCATEGORIES consumers (keyword-matched).
export type SubcatDefLegacy = { slug: string; name: string; nameVi: string; icon: string; keywords: string[] }
export const SUBCATEGORIES: Record<string, SubcatDefLegacy[]> = Object.fromEntries(
  TAXONOMY.map((c) => [c.slug, c.subcategories]),
)
