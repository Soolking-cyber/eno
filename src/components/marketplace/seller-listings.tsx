'use client'

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ComponentType, type ReactNode, type RefObject } from 'react'
import { useRouter } from 'next/navigation'
import { Search, ArrowUp, ArrowDown, ArrowUpDown, AlertTriangle } from '@/components/ui/icons'
import { HELD_FROM_CARD, HELD_FROM_WIDE } from '@/lib/image-hold'
import type { SerializedListingCard } from '@/lib/types'
import { ListingCard } from './listing-card'
import { ListingCardSkeleton } from './listing-card-skeleton'
import { LISTING_GRID, LISTING_GRID_WIDE, WIDE_CARD_SIZES } from './listing-grid'
import { JOB_CARD_GRID, JobCardRowSkeleton } from './job-card-row-skeleton'
import { logoKey } from '@/lib/map-points'
import type { CompactListingRowProps } from './compact-listing-row'
import { sortTabClass } from './sort-tab-class'
import { CustomSelect } from './custom-select'
import { Chip } from '@/components/ui/chip'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Input } from '@/components/ui/input'
import { Button } from '@/components/ui/button'
import { PILL_BOX, PILL_ON, PILL_OPEN_ATTR, PILL_REST } from '@/components/ui/chip-style'
import { cn } from '@/lib/utils'
import { useHideOnScroll } from '@/hooks/use-hide-on-scroll'
import { useScrolledPast } from '@/hooks/use-scrolled-past'
import { useStuck } from '@/hooks/use-stuck'
import { MAP_FLOAT_HOST, mapFloatHost } from './map-float'
import { EmptyState } from '@/components/ui/empty-state'
import { fold } from '@/lib/fold'
import { hapticSelection } from '@/lib/haptics'
import { useLanguage } from '@/context/language-context'
import { hereVariant, localizedHref } from '@/lib/lang-pinned'
import { TEACHERS_CATEGORY_SLUG } from '@/lib/teachers/constants'
import { PHONE_COUNT_TYPE, groupedIn, headingCountText, phoneCountText, usePublishHeadingCount } from './heading-count'
import { MAX_CATEGORY_PAGE, categoryPageHref } from '@/lib/category-pages'
import { warmListing } from '@/lib/warm-listing'
import { JOB_PAY_PARAM } from '@/lib/job-pay-param'
import { ListPayFilterContext } from './list-pay-filter'

/**
 * ⚠️ ENGLISH PLURALISES, VIETNAMESE DOES NOT — and the count line read "1 listings." until an
 * external reviewer caught it. `page.tsx` a few lines away already gets this right; this is the
 * same rule, stated once here rather than inlined at each call.
 */
const plural = (n: number, one: string, many: string) => (n === 1 ? one : many)

// The four learned sorts. Without `serverScope` they are applied in memory to the rows handed in
// (a seller who owns every row); with it, each is a scoped /api/listings query. The server hands
// the first page over in the rankScore blend, which IS "relevance" — so that tab costs nothing, and
// the ISR pages that render this (/c/*, storefronts) stay static: sorting is a client fetch.
type SortKey = 'relevance' | 'recent' | 'popular' | 'price-low' | 'price-high'

/**
 * The filled pill on an IN-FLOW filled strip (SellerListings `strip="filled"` — a storefront's), below sm: globals.css's filled
 * rule ("THE GOODS STRIPS' PILLS ARE FILLED") keys on `#explorer-toolbar` / `[data-pinned-strip]`, which an in-flow strip is
 * not, so its values ride the pill itself. At rest the field grey with no edge (the 1px kept, transparent), the ⌄ `ink-3`,
 * pressed or hovered a step deeper (`--secondary`); open, the same step deeper (CustomSelect drops `activeClassName` while
 * open, so that half is on the trigger's own class). An applied order wears PILL_ON's selected grey (`line-strong`, ink label —
 * owner, 2026-11-17: "Grey everywhere"; it was the ink fill). Every value is the rule's,
 * and every variant here is emitted after the PILL_* one it overrides (checked against Tailwind's compiled order).
 */
const FILLED_PILL_REST = 'max-sm:border-transparent max-sm:bg-muted max-sm:hover:bg-secondary max-sm:active:bg-secondary max-sm:[&_svg]:text-ink-3'
const FILLED_PILL_OPEN = 'max-sm:data-popup-open:border-transparent max-sm:data-popup-open:bg-secondary'

/**
 * THE /c PAGES' PINNED SORT STRIP (`pinStrip`) — Home's pinned bar exactly (explorer-toolbar.tsx, where every one of these is
 * measured and explained): the frosted in-flow bar, `top` as the ONLY moving property (a sticky top is a no-op until it sticks;
 * -9rem clears a two-row strip with room), the visible pin at the safe-area inset + the 56px header, back at the inset when focus
 * is inside while the header is hidden, and the page-gutter bleed so the frosting covers the viewport while the strip's own
 * hairline stays on the content box. Its own component so only a pinned strip runs the scroll hook (storefronts never do).
 * ⛔ OPAQUE, NOT FROSTED (owner-approved 2026-11-14, cook r04 — the teachers, rentals, goods and jobs mocks alike; it reverses
 * "Home's pinned bar exactly … the frosted in-flow bar" for the /c strip): the page's white, no blur and no `material` — the
 * cards no longer show through the controls as they pass under them. Everything else above holds.
 * ⛔ `stayPinned` — THE ONE CONTROL ROW STAYS (owner-approved 2026-11-14, cook r06 rentals-a; /c/rentals below sm only, the
 * strip `phoneOneRow` draws). It reverses there "IT LEAVES WITH THE HEADER on scroll-down … (owner, 2026-08-12, Home's rule)":
 * while the header is hidden the row pins at the safe-area top instead of parking at -9rem, so Sort, Filters and Map stay one
 * tap away anywhere in a one-column list of 5,000 homes. `top` is still the only property that moves, the header's return
 * still brings it back under the header (+3.5rem), and from sm — and on every other page but a goods category's (`goods`,
 * owner-approved 2026-11-15 (build 8), below) — the 08-12 rule holds unchanged.
 * ⛔ `mapFloatAfter` — THE MAP FLOATS ONCE THE HEAD IS GONE (owner-approved 2026-11-15 (build 8), cook r08 rentals; /c/rentals,
 * map-float.ts has the whole rule): this strip is the Map link's host. Once the element it names (the list's own header, the
 * last of the page's head) is past the top of the screen, the strip says so (`data-map-float`, "shown" or "hidden" with the
 * header's own hide signal, above) and the link's MAP_FLOAT classes take it out of the row as the ink pill over the tab bar.
 * The strip itself does not move or change: its children are the page's server
 * markup, handed in, so this state re-renders the strip's div alone.
 * ⛔ A GOODS CATEGORY'S ROW STAYS PINNED like /c/rentals' (owner-approved 2026-11-15 (build 8), cook r08 goods — the caller passes
 * `stayPinned` for `look="goods"`; it reverses there the 08-12 "IT LEAVES WITH THE HEADER").
 * ⛔ EVERY PINNED ROW IS FILLED, ITS HAIRLINE ONLY WHILE STUCK (owner, 2026-11-16, hub Q15: "one chip look … filled strips on the
 * feeds"; cook r12 R2 — build 8 had done both for a goods category's row alone): `data-pills="filled"` (globals.css — it reverses
 * ui/chip-style's white + hairline in this strip below sm) on every /c and district page, and once the strip is pinned over the
 * grid it says so (`data-stuck`, `useStuck` — a colour, never a box): the strip's hairline, transparent while it sits in place
 * (SellerListings `sortStrip`), shows (`group/pin`).
 */
function PinnedStrip({ children, stayPinned = false, stayAll = false, className, mapFloatAfter }: {
  children: React.ReactNode
  stayPinned?: boolean
  stayAll?: boolean
  /** `max-sm:hidden` under `phoneHead`. */
  className?: string
  /** /c/rentals' list header: past it, the Map link in this strip floats (the note above). */
  mapFloatAfter?: RefObject<HTMLElement | null>
}) {
  const headerHidden = useHideOnScroll()
  const away = useScrolledPast(mapFloatAfter, !!mapFloatAfter)
  const rootRef = useRef<HTMLDivElement>(null)
  const stuck = useStuck(rootRef)
  return (
    <div
      ref={rootRef}
      data-pinned-strip=""
      data-stay-pinned={stayPinned || undefined}
      data-pills="filled"
      data-stuck={stuck || undefined}
      {...mapFloatHost(away, headerHidden)}
      className={cn(
        'sticky z-30 bg-background transition-[top] duration-[var(--duration-sticky,250ms)] ease-out motion-reduce:transition-none',
        headerHidden
          ? stayAll ? 'top-[max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))]' : cn('top-[-9rem] focus-within:top-[max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))]', stayPinned && 'max-sm:top-[max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))]')
          : 'top-[calc(max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))+3.5rem)]',
        '-mx-3 px-3 sm:-mx-6 sm:px-6 lg:-mx-8 lg:px-8',
        mapFloatAfter && MAP_FLOAT_HOST,
        'group/pin',
        className,
      )}
    >
      {children}
    </div>
  )
}

export function SellerListings({
  listings,
  searchable = false,
  sortable = false,
  serverScope,
  initialSort = 'relevance',
  stripEnd,
  priceLabel = 'price',
  homeVariant,
  pinStrip = false,
  phoneRow: PhoneRow,
  phoneOneRow,
  phoneWide = false,
  phoneHead,
  deskLead,
  stayStrip = false,
  employerLogos,
  countTeachers = false,
  phoneChips,
  look,
  quietCount = false,
  ownShop = false,
  strip,
  subcats,
}: {
  listings: SerializedListingCard[]
  searchable?: boolean
  sortable?: boolean
  /**
   * ⛔ MAKES SEARCH, SORT AND LOAD-MORE REAL DATABASE QUERIES OVER THE WHOLE SCOPE. Without it this
   * component searches and sorts the array it was handed — which is correct only when that array IS
   * the catalogue. A seller storefront rendered its 60 NEWEST listings under a heading announcing
   * 9,726, then filtered and re-sorted those 60: "Price ↑" could not reach the cheapest item and
   * typing "iphone" searched 0.6% of the shop. `params` are the /api/listings filters that DEFINE
   * the scope (`{ seller: id }`, `{ category, district }`); they are re-sent on every request, so
   * the scope cannot be lost by a sort, a page or a query the way a hand-built URL can.
   *
   * ⚠️ `total` IS THE SCOPE'S TRUE SIZE, and the first page still arrives server-rendered in
   * `listings` — so a crawler and a cold visitor see real cards, and nothing is fetched until
   * someone actually searches, sorts or asks for more.
   * ⛔ `paging` — A /c PAGE'S `?page=N` (2026-12-10, src/lib/category-pages.ts): `listings` is page `page` of the scope, the API's
   * own offset (page−1)×pageSize, so Show more continues from there (not from 0), shows only while rows remain past it, and is
   * an `<a href>` to the next page at `base` — a link an agent or a crawler follows, which a click still takes over in place.
   * Only in the page's own order: a sort or a search has no address, and there it stays the button.
   */
  serverScope?: { params: Record<string, string>; total: number; pageSize?: number; paging?: { page: number; base: string } }
  /**
   * PIN THE SORT STRIP UNDER THE HEADER, the way Home's toolbar is pinned (UI climb 2026-11-09, phone UX hunt): on /c pages the
   * strip scrolled away with the first cards, so re-sorting 1,130 Gò Vấp rentals or switching 181 teachers to Newest meant
   * scrolling back to the top. It leaves WITH the header on scroll-down and comes back under it on scroll-up (owner,
   * 2026-08-12, Home's rule) — one hook (useHideOnScroll), so header and strip move on the same frame. Opt-in: storefronts and
   * the vehicle hub keep their in-flow strip.
   * ⚠️ NOT BELOW sm UNDER `phoneHead` (owner-approved 2026-11-14, cook r06 jobs — /c/jobs): there the controls ride the heading
   * line and scroll away with it, and the strip is `max-sm:hidden`; from sm it is pinned as above.
   */
  pinStrip?: boolean
  /**
   * ON A PHONE THIS LIST IS ROWS, NOT CARDS (owner, 2026-11-10: "1-6 1 by one go", item 2 of the decision scorecard: Jobs).
   * A job has no photo to show: its card is a square poster of words the title repeats, two to a row, so a phone showed
   * four jobs a screen and loaded a poster for each. As rows (the explorer's list row, which b54 taught to read like a job
   * ad) it shows eight, each with employer, role, place, age and type. Blind A/B on the Jobs feed: codex 6.65 to 7.20,
   * Fable 6.19 to 6.91.
   * ⛔ THE ROW COMPONENT IS HANDED IN (seller-listings-phone-rows.tsx), NOT IMPORTED HERE, AND NOT `next/dynamic`.
   *   · Imported here, the row's code would ship on every category page and storefront for the one page that draws it.
   *   · As a dynamic import its rows hydrated late: a context update reached them first, React showed the import's
   *     fallback over the server's rows for 170 ms and the list jumped (measured, CLS 0.02 to 0.05 on /c/jobs).
   * A wrapper that only the Jobs page renders is an ordinary client component: loaded with the page, hydrated in place.
   * ⛔ AT EVERY WIDTH since 2026-12-23 (owner-approved, hub question 62; below sm only until then, over image tiles): one column on a
   * phone, two abreast from md, and no tile in the HTML. The name stays from when only a phone drew it.
   * ⛔ ITS ROWS ARE JOB CARDS, 8px APART (owner-approved 2026-11-14, cook r06 jobs — job-card-row.tsx; it reverses here batch 78's
   * "ITS ROWS ARE JOBS, SO THE LIST IS RULED", owner 2026-11-12): the list is JOB_CARD_GRID and its placeholder the card's
   * (JobCardRowSkeleton). A category other than Jobs that takes this prop must replace both.
   */
  phoneRow?: ComponentType<CompactListingRowProps>
  /**
   * ONE CONTROL ROW ON A PHONE (UI climb batch 93, owner decision 5, 2026-11-14 — /c/rentals only, (index)/page.tsx). Below sm
   * the strip is ONE horizontal swipe row: the sort pill, Filters (`stripEnd`), then `chips` (the page's Map and district
   * links, the browse chip's resting look), where the "By area" row used to stand on a line of its own.
   * · The strip scrolls on one axis (`overflow-y-hidden`, never touch-action: explorer-toolbar.tsx's trap), hard-clipped at
   *   the gutter (no fade, owner 2026-08-26), and keeps `py-1`, the pills' 44px hit area inside the clip.
   * · The short count leaves the strip for the heading line (heading-count.tsx): this publishes it to the page's
   *   HeadingCountProvider, and keeps the announced copy as an `sr-only` live region, the root's first child (at the end of
   *   a 30-chip row its 1px box would widen the page).
   * Without it, nothing changes: every other category, the district pages and the storefronts keep the wrapping row with
   * the count at its end.
   * (It also took a `listHead`, /c/rentals' free-check line under the row, until the renters' availability check was removed,
   * owner 2026-11-25; the empty `data-list-head` marker that line's box used to be still anchors the floating Map link.)
   */
  /**
   * `lead` (owner, 2026-12-23, hub question 57): what opens the phone's row, before the sort pill — /c/rentals' Filters and its price
   * buttons. It holds the phone's Filters, so `stripEnd` is then from sm only.
   */
  phoneOneRow?: { chips: ReactNode; lead?: ReactNode; /** Beside Filters from lg, never on a phone: /c/rentals' price buttons (owner, 2026-12-23, hub question 63). */ deskEnd?: ReactNode }
  /**
   * ⛔ ONE COLUMN OF LARGE SQUARE CARDS BELOW sm (owner-approved 2026-11-14, cook r06 rentals-a — /c/rentals only, (index)/page.tsx):
   * the grid is LISTING_GRID_WIDE, every card `wide` (its text block flush under a 366px photo, the trust slot at the price
   * line's end — listing-card.tsx) with the full-width `sizes`, the sort's placeholders the wide skeleton, and photos held from
   * the third card (HELD_FROM_WIDE). From sm the grid, the cards and their eager first four are exactly LISTING_GRID's.
   * Together with `phoneOneRow` the phone's one row also bleeds to the screen edges (its hairline with it), sets its glyphs at
   * 18px in ink, and stays pinned when the header leaves (PinnedStrip `stayPinned`).
   */
  phoneWide?: boolean
  /**
   * ⛔ THE PHONE'S HEADING LINE CARRIES THE LIST'S TWO CONTROLS (owner-approved 2026-11-14, cook r06 jobs — /c/jobs below sm only,
   * (index)/page.tsx; Airbnb's filter button beside the title). Below sm this component's FIRST visible block is the page's
   * heading (`heading`, an aria-hidden copy of the H1's words — the layout's H1 is `max-sm:sr-only` there) with the sort and
   * `end` (Filters) as 44px round ICON buttons at the end of its first line, then `subhead` (the city chips), then the rows.
   * It reverses, there, three rulings:
   *   · "THE PHONE SORTS WITH A PILL" (owner 2026-10-18) — partly: the same CustomSelect and the same bottom sheet, icon-only, its
   *     words visually hidden and still its name ("Sort by, Relevance"); PILL_ON's selected grey marks a sort other than the
   *     page's own (owner, 2026-11-17: "Grey everywhere" — it was the ink fill);
   *   · "THE COUNT RIDES THE PHONE'S SORT ROW" (owner 2026-10-18): the count is announced (the sr-only live copy, as under
   *     `phoneOneRow`) but not printed — the city row's "All 54" and Show more say it;
   *   · the pinned strip (UI climb 2026-11-09): the controls ride the heading and scroll away with it; the strip is
   *     `max-sm:hidden` and from sm it is pinned exactly as before.
   * DOM order = visual order: heading → sort → Filters → subhead → rows. With nothing to sort (0–1 results) the heading still
   * renders, without the controls. From sm none of it renders (`sm:hidden`) and everything is as it was.
   */
  phoneHead?: { heading: ReactNode; end?: ReactNode; subhead?: ReactNode }
  /**
   * ⛔ WHAT OPENS THE STRIP FROM sm, IN THE SORT TABS' PLACE (owner-approved 2026-12-24, hub question 70 — /c/jobs' city chips): the
   * order moves into the sort select, as under `subcats`, with `stripEnd` after it, so cities, order and Filters are one pinned row.
   * Below sm nothing changes (/c/jobs draws `phoneHead` there).
   */
  deskLead?: ReactNode
  /** The pinned strip stays on screen at EVERY width while the header is away (/c/rentals and /c/teachers, 25 Dec 2026). */
  stayStrip?: boolean
  /** /c/jobs: employers' reviewed logos by `logoKey` (schools/job-logos.ts), for the rows' tiles. */
  employerLogos?: Readonly<Record<string, string>>
  /** The strip's count says "205 teachers", not "listings" (/c/teachers). */
  countTeachers?: boolean
  /** A phone's quick choices after Filters, the row one swipe as a goods category's (/c/teachers, 25 Dec 2026). */
  phoneChips?: ReactNode
  /** The order `listings` is already in, so the strip opens on the truth. */
  initialSort?: SortKey
  /**
   * A control that rides the END of the sort strip, outside the tablist (a tablist may hold only
   * tabs) — /c/[category]'s "Filters" link into the explorer. The strip is its row, so the two share
   * one hairline instead of stacking a second bar above the grid.
   */
  stripEnd?: React.ReactNode
  /**
   * What the price sort is called. Jobs sort by the SALARY in their price column (price.tsx renders
   * it as pay), and a "Price" tab over job cards reads as a fee (K-ORANGE, 2026-09-29).
   */
  priceLabel?: 'price' | 'salary'
  /**
   * The page's language, for the card's "show on map" link into the home explorer: `vi` sends it to the
   * `/vi` twin instead of the English-pinned `/` (A1-LANG). DEFAULTS TO THE PAGE'S OWN LANGUAGE (the
   * language context, which starts at the variant the server rendered), so every grid — /c pages, district
   * hubs, the vehicle hubs, storefronts — gets it without passing anything; pass it only to override.
   * Safe on a storefront: the tap re-checks the HOST (hereVariant), and on a shop's own host — no pilot
   * there — it opens the plain `/?focus=`.
   */
  homeVariant?: string
  /**
   * ⛔ 'goods' — A GOODS CATEGORY ON A PHONE (owner-approved 2026-11-14, cook r06 goods; (index)/page.tsx `goods`,
   * src/lib/goods-surface.ts). Below sm only:
   *   · the strip is 12px over the grid, and since build 8 (owner-approved 2026-11-15, cook r08 goods) it STAYS PINNED. (Its
   *     filled pills, its hairline only while stuck and its sort pill naming the page's order with no glyph were this look's
   *     until 2026-11-16; owner, hub Q15, made them every pinned strip's — PinnedStrip and `sortPill`.)
   *   · the count at the strip's end is the meta role, muted (13/18);
   *   · the grid is the goods card (ListingCard `look` — title, info line, then the price, since build 8) in rows 40px apart
   *     (owner-approved 2026-11-15 (build 8), cook r08 goods — StockX's strict grid: every card ends on its price; 20 in build 7,
   *     32 in r06), its placeholders the goods skeleton in the same rows.
   * From sm, and without it, nothing changes.
   */
  look?: 'goods'
  /**
   * ⛔ THE COUNT SENTENCE IS ANNOUNCED, NOT PRINTED, BELOW sm (UI climb r12, cook store-r12c S7 — the storefronts' "More from other
   * sellers"): "Showing 24 of 9,841 listings." stood between that heading and its first cards, a figure nobody compares a
   * continuation by. It stays the same `aria-live` node, `sr-only` on a phone, so a screen reader still hears it and every
   * Show more updates it. From sm, and without the prop, it is printed as before. A sortable strip has its own phone count.
   * 'always': announced at every width — a model price page's line already prints "· N listings" (src/lib/model-pages.ts).
   */
  quietCount?: boolean | 'always'
  /**
   * The grid is the shop's own, on its storefront (seller-storefront.tsx): no partner shield on its cards or rows — the header
   * says "Official partner" once (owner, 2026-11-16 — hub Q21b; ListingCard / CompactListingRow `ownShop`).
   */
  ownShop?: boolean
  /**
   * ⛔ 'filled' — A STOREFRONT'S STRIP IS THE FILLED STRIP (owner, 2026-11-16 — hub Q15, "the strip in the filled grey look with
   * the sort pill naming its order"; review 2026-11-16: the path storefront, seller-storefront.tsx, still drew the white strip
   * while /s/[handle]'s explorer strip is filled — ListingsExplorer hands its toolbar `look="goods"` on a storefront). Below sm,
   * the goods strip's look and nothing else of `look`: the sort pill names the page's own order with no glyph, filled pills
   * (the field grey with no edge, a step deeper pressed, hovered or open; another order wears PILL_ON's selected grey — owner,
   * 2026-11-17: "Grey everywhere"; it was the ink fill), and no rule under
   * the strip. The cards stay the shop's own, not the goods card. From sm nothing changes.
   * ⚠️ The path storefront's own order IS the newest — seller-storefront.tsx orders its rows by `postedAt` desc, `id` desc, the
   * API's 'recent' (feed-query.ts buildFeedOrderBy) — so it names it "Newest" (`initialSort="recent"`); /s/[handle]'s explorer
   * order is the rank blend and says "Relevance". Each strip names the order it shows.
   * ⚠️ IN FLOW, SO THE GREY RIDES THE PILL (`FILLED_PILL_*`): globals.css paints a filled strip's pills only under
   * `#explorer-toolbar` and `[data-pinned-strip]`, and a storefront's strip is neither (it does not pin, `pinStrip`'s note).
   */
  strip?: 'filled'
  /**
   * ⛔ THE STRIP'S TABS PICK A SUBCATEGORY (owner, 2026-12-21, hub question 47: "yes"; src/lib/subcat-tabs.ts decides which).
   * From sm the tablist is All · Phones & tablets · Smartwatches · … where the four sort tabs were, and the order moves into the
   * sort select, drawn after the tabs (the phone's own select, at every width). Below sm the subcategories are chips after
   * Filters in the one swipe row, and the row's count is read to a screen reader only (Show more and the desktop line say it).
   * A tab is a scoped query in place, exactly like a sort (`serverScope` + `subcategory`): from offset 0 over the whole
   * subcategory, Show more continuing it; All returns to the page's own rows. Needs `serverScope`; under two entries, no tabs.
   */
  subcats?: { slug: string; name: string; nameVi: string }[]
}) {
  const goods = look === 'goods'
  /** The filled look: every pinned strip (hub Q15, 2026-11-16) and a storefront's in-flow one (`strip`). */
  const filledStrip = pinStrip || strip === 'filled'
  /** …in flow, where globals.css's filled rule does not reach the pills (`strip`'s note). */
  const filledInFlow = filledStrip && !pinStrip
  const router = useRouter()
  const { tr, lang } = useLanguage()
  // One identity per card handler: inline closures re-rendered every memoized card on each render here (typing in the
  // search, sort, Show more) — the explorer's `handleOpen` fix (Android scroll audit 2026-10-29, rank 4).
  const openCard = useCallback((l: SerializedListingCard) => router.push(`/listings/${l.id}`), [router])
  const locateCard = useCallback(
    (l: SerializedListingCard) => router.push(localizedHref(`/?focus=${l.id}`, hereVariant(homeVariant ?? lang))),
    [router, homeVariant, lang],
  )
  // The phone rows' handlers (`phoneRow`), in the explorer's handler shapes. ⚠️ Up here with the other hooks: the
  // component returns early for an empty shop further down, and a hook below that line is a hook called conditionally.
  const prefetchCard = useCallback((id: string) => warmListing(router, id), [router])
  /** The row's "Show on map" takes an id. It is a `sm:` control and these rows are phone-only, so it is never on screen here; it still goes where the card's does. */
  const locateRow = useCallback((id: string) => router.push(localizedHref(`/?focus=${id}`, hereVariant(homeVariant ?? lang))), [router, homeVariant, lang])
  const [q, setQ] = useState('')
  const [sort, setSort] = useState<SortKey>(initialSort)
  /** The subcategory tab: '' is All, the page's own scope (`subcats`). */
  const [subcat, setSubcat] = useState('')
  /** /c/jobs' "Shows pay" chip (list-pay-filter.ts, hub question 80): only the jobs that state their pay. */
  const [payOnly, setPayOnly] = useState(false)
  // Only over a scoped query: rows held in memory have nothing to filter by.
  const canPay = !!serverScope
  const payFilter = useMemo(() => (canPay ? { on: payOnly, set: setPayOnly } : null), [canPay, payOnly])

  /**
   * SERVER MODE — every search, sort and page is a scoped query, and the scope is in `params`.
   *
   * ⚠️ NOTHING IS FETCHED FOR THE VIEW THE PAGE ALREADY RENDERED. `remote` stays null while the
   * reader is looking at the server-rendered first page in its original order; the moment they
   * type or pick a sort it holds the answer to THAT question, from offset 0, over the whole scope.
   */
  const serverMode = !!serverScope
  const pageSize = serverScope?.pageSize ?? 48
  /** Where the server-rendered rows start in the scope: 0, or page N's (N−1)×pageSize (`paging`). */
  const baseOffset = serverScope?.paging ? (serverScope.paging.page - 1) * pageSize : 0
  /**
   * The page past what is on screen, for Show more's href (`paging`): rounded UP, so a page whose repeat was dropped in place still
   * names the next one, not one on screen. Null past the last page the proxy renders (MAX_CATEGORY_PAGE): there it is the button.
   */
  const nextPage = (shownCount: number) => {
    const n = serverScope?.paging ? serverScope.paging.page + Math.max(1, Math.ceil(shownCount / pageSize)) : null
    return n !== null && n <= MAX_CATEGORY_PAGE ? n : null
  }
  // /c/teachers and /c/teachers/<district>: every cell is a teacher card, so a sort's placeholders reserve its proof line
  // (listing-card-skeleton.tsx `teacher`, batch 80) and nothing jumps 18px when the answer lands.
  const teacherCells = serverScope?.params.category === TEACHERS_CATEGORY_SLUG
  const [debouncedQ, setDebouncedQ] = useState('')
  useEffect(() => {
    if (!serverMode) return
    const t = setTimeout(() => setDebouncedQ(q.trim()), 350)
    return () => clearTimeout(t)
  }, [q, serverMode])

  const [remote, setRemote] = useState<{ key: string; rows: SerializedListingCard[]; total: number } | null>(null)
  const [loading, setLoading] = useState(false)
  const [loadError, setLoadError] = useState(false)
  /**
   * ⛔ A FAILED "SHOW MORE" IS NOT A FAILED QUERY (Emil-skills audit, 2026-10-06). It used to raise
   * `loadError`, whose fault block covered the grid and whose Try again re-ran page 0 — or, in the untouched
   * view, fetched NOTHING and dropped every page loaded so far. Now the rows stay, the Show more row says so,
   * and its button retries THAT page (the same offset: the rows on screen). (Unchanged, and separate: anything
   * that re-runs the query effect in the untouched view — a language switch gives `requestUrl` a new identity —
   * still resets it to the server-rendered page.)
   */
  const [moreError, setMoreError] = useState(false)
  /** Bumped by "Try again" — the query is unchanged, so only this can re-run the effect. */
  const [refreshTick, setRefreshTick] = useState(0)
  /**
   * ⚠️ A READINESS FLAG, NOT DECORATION. This strip and its buttons are server-rendered, so they
   * are on screen and inert until React hydrates — a click in that window is swallowed silently.
   * The browser gate waits on `data-listings-ready` rather than on a timeout or on networkidle,
   * which is what made "Show more" flaky exactly once in five runs.
   */
  const [ready, setReady] = useState(false)
  useEffect(() => { setReady(true) }, [])
  const queryKey = `${debouncedQ}|${sort}|${subcat}|${payOnly ? 1 : ''}`
  const isInitialView = serverMode && debouncedQ === '' && sort === initialSort && subcat === '' && !payOnly

  const requestUrl = useCallback((offset: number) => {
    const p = new URLSearchParams(serverScope?.params ?? {})
    if (debouncedQ) p.set('q', debouncedQ)
    if (subcat) p.set('subcategory', subcat)
    if (payOnly) p.set(JOB_PAY_PARAM.key, JOB_PAY_PARAM.value)
    // 'relevance' is this component's word for the API's default blend; the other four are shared.
    p.set('sort', sort === 'relevance' ? 'newest' : sort)
    p.set('limit', String(pageSize))
    p.set('offset', String(offset))
    // No facet rails on a scoped surface — they are the explorer's furniture and cost a groupBy.
    p.set('facets', '0')
    if (lang !== 'en' && lang !== 'vi') p.set('lang', lang)
    return `/api/listings?${p.toString()}`
  }, [serverScope, debouncedQ, sort, subcat, payOnly, pageSize, lang])

  // The request whose answer may land — a token per REQUEST, not the query's key: with the key, sorting A → B → A
  // let A's first, slower answer land as if it were the second (codex + opus, plan review). 0 = none.
  const inFlight = useRef(0)
  const reqSeq = useRef(0)

  useEffect(() => {
    if (!serverMode) return
    // ⚠️ RETURNING TO THE UNTOUCHED VIEW CANCELS WHATEVER WAS IN FLIGHT. Without clearing the
    // marker and the flag, picking a sort and then going back to it left the grid dimmed and
    // "Show more" disabled until a request nobody wants settles — and its failure would print
    // "Couldn't load listings." over a grid that is correct (external review).
    if (isInitialView) { inFlight.current = 0; setRemote(null); setLoadError(false); setMoreError(false); setLoading(false); return }
    const key = queryKey
    const req = ++reqSeq.current
    inFlight.current = req
    setLoading(true)
    setLoadError(false)
    setMoreError(false)
    fetch(requestUrl(0))
      .then((r) => { if (!r.ok) throw new Error(`HTTP ${r.status}`); return r.json() })
      .then((d) => {
        if (inFlight.current !== req) return
        setRemote({ key, rows: d.listings || [], total: typeof d.total === 'number' ? d.total : (d.listings || []).length })
      })
      // ⛔ AN ERROR MUST NOT FALL BACK TO THE PAGE'S OWN 60 ROWS. That would answer "cheapest first"
      // with the newest 60 re-sorted — the exact wrong answer this mode exists to stop — and look
      // like a successful sort.
      .catch(() => { if (inFlight.current === req) { setRemote(null); setLoadError(true) } })
      .finally(() => { if (inFlight.current === req) setLoading(false) })
  }, [serverMode, isInitialView, queryKey, requestUrl, refreshTick])

  const loadMore = useCallback(() => {
    if (!serverMode || loading) return
    const key = queryKey
    const current = remote?.key === key ? remote.rows : listings
    const req = ++reqSeq.current
    inFlight.current = req
    setLoading(true)
    setMoreError(false)
    // The page's own order continues from where its server-rendered rows start (`paging`); a sort or a search began at 0.
    fetch(requestUrl((isInitialView ? baseOffset : 0) + current.length))
      .then((r) => { if (!r.ok) throw new Error(`HTTP ${r.status}`); return r.json() })
      .then((d) => {
        if (inFlight.current !== req) return
        const more: SerializedListingCard[] = d.listings || []
        // Dedupe on id: a listing posted between two pages shifts the offset window, and the same
        // row arriving twice would render two identical cards with the same React key.
        const seen = new Set(current.map((l) => l.id))
        setRemote({
          key,
          rows: [...current, ...more.filter((l) => !seen.has(l.id))],
          total: typeof d.total === 'number' ? d.total : current.length + more.length,
        })
      })
      .catch(() => { if (inFlight.current === req) setMoreError(true) })
      .finally(() => { if (inFlight.current === req) setLoading(false) })
  }, [serverMode, loading, queryKey, remote, listings, requestUrl, isInitialView, baseOffset])

  const shown = useMemo(() => {
    if (serverMode) {
      if (remote?.key === queryKey) return remote.rows
      // ⛔ ONLY THE UNTOUCHED VIEW MAY FALL BACK TO THE SERVER-RENDERED PAGE. Once a sort or a
      // search is asked for, showing those rows again would present the newest 60 as "cheapest
      // first" — a wrong answer wearing a right answer's clothes, and indistinguishable from a
      // working sort. While the query is in flight or has failed, the surface shows its own state.
      return isInitialView ? listings : []
    }
    let out = listings
    if (searchable && q.trim()) {
      const fq = fold(q.trim())
      out = out.filter((l) => fold(`${l.title} ${l.titleVi || ''} ${l.location} ${l.district || ''}`).includes(fq))
    }
    if (sortable && sort !== 'relevance') {
      // Copy before sorting — never mutate the prop array (relevance must stay the
      // server order to return to). ISO postedAt sorts lexically = chronologically.
      out = [...out].sort((a, b) => {
        switch (sort) {
          case 'recent': return b.postedAt.localeCompare(a.postedAt)
          case 'popular': return b.contactCount - a.contactCount // "Được quan tâm" = most contacted
          case 'price-low': return a.price - b.price
          case 'price-high': return b.price - a.price
          default: return 0
        }
      })
    }
    return out
  }, [serverMode, remote, queryKey, isInitialView, listings, searchable, q, sortable, sort])

  /** Server mode's own note: what is on screen, out of the scope's true size. */
  const resultTotal = serverMode ? (remote?.key === queryKey ? remote.total : serverScope!.total) : 0
  /**
   * ⛔ THE GRID IS EMPTY WHILE A NEW QUERY IS IN FLIGHT, AND THE NOTE MUST NOT REPORT THAT AS AN
   * ANSWER. `shown` is deliberately `[]` between asking for a sort and receiving it — showing the
   * previous rows would present the newest 60 as "cheapest first". But the count line then read
   * "Showing 0 of 9,726" over a blank grid, which on a slow connection is several seconds of a shop
   * that looks empty. Announcing a zero through `aria-live` is worse still. So while it is loading
   * the surface says it is loading, and skeletons stand in for the cards (external review).
   */
  const awaitingFirstRows = serverMode && loading && shown.length === 0
  const grouped = groupedIn(lang)
  /**
   * The phone's short count, or null where there is none to show: no scope, a failed query (the old in-strip count hid on
   * loadError too), or no strip. Up here, above the early returns, because `phoneOneRow` publishes it from an effect.
   */
  const countText = !serverMode || loadError || !sortable
    ? null
    : phoneCountText(tr, grouped, { awaiting: awaitingFirstRows, shown: shown.length, total: resultTotal })
  /**
   * `phoneOneRow` (batch 93): the heading line paints the count, so it is handed to the page's HeadingCountProvider —
   * a layout effect, so an answer with a new total reaches the heading in the same frame as the grid. Its first value equals
   * the server's seed (the same `headingCountText`, the same total), so hydration changes nothing; on unmount it hides.
   * Without `phoneOneRow` nothing is published, provider or not.
   * ⛔ The TOTAL since build 7 (owner-approved 2026-11-15, cook r07 rentals — heading-count.tsx `headingCountText`): "5,344
   * listings", never "48 of 5,344"; the announced copy below keeps the short count (`countText`).
   */
  const oneRow = !!phoneOneRow
  const headingText = countText === null ? null : headingCountText(tr, grouped, resultTotal)
  const publishCount = usePublishHeadingCount()
  useLayoutEffect(() => { if (oneRow) publishCount(headingText) }, [oneRow, publishCount, headingText])
  // `phoneHead` announces the count the same way (`phoneOneRow`'s sr-only live copy) and prints none (the prop's note).
  const liveCopy = oneRow || !!phoneHead
  useLayoutEffect(() => (oneRow ? () => publishCount(null) : undefined), [oneRow, publishCount])
  // /c/rentals' list-head marker (below): the pinned strip floats its Map link once it is past the top (build 8).
  const listHeadRef = useRef<HTMLDivElement>(null)

  // ⚠️ IN SERVER MODE AN EMPTY `listings` IS NOT AN EMPTY SHOP. The seller may simply have nothing
  // matching the first page's filters; the scope's own total decides whether this surface exists.
  if (listings.length === 0 && !(serverMode && serverScope!.total > 0)) return null

  const priceSortActive = sort === 'price-low' || sort === 'price-high'
  /** `subcats` (hub question 47): the tabs pick a subcategory and the order is the select's. */
  const subcatTabs = serverMode && subcats && subcats.length >= 2 ? subcats : null

  // The strip is a real ARIA tablist (ui/tabs → Base UI), but the SORT state is ours:
  // five sort keys collapse onto four tabs, because Price is one tab that CYCLES
  // asc → desc. So Tabs runs CONTROLLED: value is derived from `sort`, never stored.
  const tabValue = priceSortActive ? 'price' : sort
  const onTabValueChange = (next: string) => {
    // A sort strip is a selection, not a commit — the same rule ui/segmented follows.
    hapticSelection()
    // Base UI never fires onValueChange for a tab that is ALREADY active, so this
    // only ever runs on the first activation of Price (pointer or Enter/Space) —
    // the asc↔desc cycle lives in the Price tab's own onClick, which always fires.
    if (next === 'price') {
      if (!priceSortActive) setSort('price-low')
      return
    }
    setSort(next as SortKey)
  }

  const salary = priceLabel === 'salary'

  /**
   * ⛔ THE PHONE SORTS WITH A PILL, NOT THE TABS (owner, 2026-10-18: the home's sort/filter pattern on /c pages and
   * storefronts). Below sm the underline tabs were a scroller that cut "Most contacted" at the Filters link; the
   * row is now the explorer's phone row — the sort pill (the same five orders through the same Base UI select),
   * then `stripEnd` (/c's Filters, a chip there), then the count. From sm the tablist is unchanged.
   * The pill rests (PILL_REST) while the page's own order is on, and wears PILL_ON's selected grey for any other (owner,
   * 2026-11-17: "Grey everywhere" — the ink fill from 2026-11-14, the brand tint before).
   * ⚠️ EXCEPT UNDER `phoneHead` (owner-approved 2026-11-14, cook r06 jobs — /c/jobs below sm): the same select, as an icon-only
   * round button on the heading line (`headSortPill`); the strip, with this pill in it, is not drawn below sm there.
   */
  const sortOptions: { value: SortKey; label: string }[] = [
    { value: 'relevance', label: tr('Relevance', 'Liên quan') },
    { value: 'recent', label: tr('Newest', 'Mới nhất') },
    { value: 'popular', label: tr('Most contacted', 'Được quan tâm') },
    { value: 'price-low', label: salary ? tr('Salary: low to high', 'Lương: thấp đến cao') : tr('Price: low to high', 'Giá: thấp đến cao') },
    { value: 'price-high', label: salary ? tr('Salary: high to low', 'Lương: cao đến thấp') : tr('Price: high to low', 'Giá: cao đến thấp') },
  ]
  // The tab's own words, so the pill stays as narrow as a tab ("Price" + its arrow, not the menu's long label).
  const sortPillLabel = priceSortActive
    ? (salary ? tr('Salary', 'Lương') : tr('Price', 'Giá'))
    : (sortOptions.find((o) => o.value === sort)?.label ?? tr('Sort by', 'Sắp xếp'))
  const SortGlyph = sort === 'price-low' ? ArrowUp : sort === 'price-high' ? ArrowDown : ArrowUpDown
  const sortPill = (
    <CustomSelect
      value={sort}
      onChange={(v) => { hapticSelection(); setSort(v as SortKey) }}
      options={sortOptions}
      label={tr('Sort by', 'Sắp xếp theo')}
      triggerLabel={sortPillLabel}
      // The rentals phone row's glyphs are 18px ink (owner-approved 2026-11-14, cook r06 rentals-a: "one accent — never an icon",
      // one glyph size on the row); every other strip keeps its 14px, muted while the page's own order is on.
      // ⛔ AT THE PAGE'S OWN ORDER, THE WORDS ALONE ON EVERY FILLED STRIP (owner, 2026-11-16, hub Q15: "the sort pill names its
      // order"; build 8 had it for a goods category's strip only): "Relevance ⌄" / "Newest ⌄", no ⇅ — every pinned strip (the /c
      // category and district pages) and a storefront's in-flow one (`strip="filled"`). Any other order keeps its glyph; a strip
      // that is neither (the vehicle hubs) keeps its muted ⇅ at its own order.
      icon={filledStrip && sort === initialSort ? undefined : <SortGlyph className={cn(phoneWide && phoneOneRow ? 'size-4.5' : 'size-3.5', 'shrink-0', !(phoneWide && phoneOneRow) && sort === initialSort && 'text-ink-4')} />}
      indicator="down"
      searchable={false}
      className={cn(PILL_BOX, PILL_OPEN_ATTR, filledInFlow && FILLED_PILL_OPEN)}
      // CustomSelect paints every value but 'all' / 'newest' as applied; here "applied" means "not the page's own order".
      activeClassName={sort === initialSort ? cn(PILL_REST, filledInFlow && FILLED_PILL_REST) : PILL_ON}
      wrapperClassName="w-auto shrink-0 sm:hidden"
    />
  )
  // `subcats` (hub question 47) and `deskLead` (question 70): from sm the same select after the tabs or chips — the order's only
  // control there.
  const deskSortPill = subcatTabs || deskLead != null ? (
    <CustomSelect
      value={sort}
      onChange={(v) => { hapticSelection(); setSort(v as SortKey) }}
      options={sortOptions}
      label={tr('Sort by', 'Sắp xếp theo')}
      triggerLabel={sortPillLabel}
      icon={sort === initialSort ? undefined : <SortGlyph className="size-3.5 shrink-0" />}
      indicator="down"
      searchable={false}
      className={cn(PILL_BOX, PILL_OPEN_ATTR)}
      activeClassName={sort === initialSort ? PILL_REST : PILL_ON}
      wrapperClassName="w-auto shrink-0 max-sm:hidden"
    />
  ) : null
  // `phoneHead`: the same select as a 44px round icon button on the heading line — its glyph 20px in ink (the arrows say a
  // price sort's direction), its words its name only, no ⌄. PILL_ON's selected grey is a sort other than the page's own (owner,
  // 2026-11-17: "Grey everywhere" — it was the ink fill).
  const headSortPill = phoneHead ? (
    <CustomSelect
      value={sort}
      onChange={(v) => { hapticSelection(); setSort(v as SortKey) }}
      options={sortOptions}
      label={tr('Sort by', 'Sắp xếp theo')}
      triggerLabel={sortPillLabel}
      labelClassName="sr-only"
      icon={<SortGlyph aria-hidden className="size-5 shrink-0" />}
      indicator="none"
      searchable={false}
      className={cn(PILL_BOX, PILL_OPEN_ATTR, 'size-11 justify-center rounded-full px-0')}
      activeClassName={sort === initialSort ? PILL_REST : PILL_ON}
      wrapperClassName="w-auto shrink-0"
    />
  ) : null
  /** The heading block (`phoneHead`), phones only; `controls` false where there is nothing to sort. */
  const headBlock = (controls: boolean) => phoneHead ? (
    <div className="sm:hidden">
      <div className="flex items-start gap-2">
        {/* The heading's 34px line centred on the 44px controls; a second line (Vietnamese) wraps under the first, the controls
            stay on the first. No truncate: a stacked Vietnamese mark is never clipped. */}
        <div className="flex min-h-11 min-w-0 flex-1 items-center">{phoneHead.heading}</div>
        {controls && headSortPill}
        {controls && phoneHead.end}
      </div>
    </div>
  ) : null
  /** Its chips, pinned like every other list's (blind test of 26 Dec 2026): 40 jobs down, the city and the pay are still at hand. */
  const headChips = phoneHead?.subhead ? <PinnedStrip stayAll className="mb-1! border-b border-transparent pb-2 data-stuck:border-border sm:hidden">{phoneHead.subhead}</PinnedStrip> : null
  /**
   * ⛔ THE COUNT RIDES THE PHONE'S SORT ROW (owner, 2026-10-18: "Showing N of M" into the toolbar line) — in short
   * form, "48 of 736" / "736 listings", so the row holds it; from sm the sentence below the strip is unchanged.
   * Exactly one of the two is displayed at any width (`sm:hidden` / `max-sm:hidden` on its twin), so a screen reader
   * hears one live count. It truncates last, and drops to its own line before it would cut the pill or Filters.
   * ⚠️ EXCEPT UNDER `phoneOneRow` (owner-approved 2026-11-14, decision 5 — /c/rentals below sm): there the strip is one swipe
   * row of controls and the count moves to the end of the heading line (heading-count.tsx), the announced copy an `sr-only`
   * live region at the top of this component. Every other surface keeps it here. The words are `phoneCountText`'s.
   * ⚠️ AND UNDER `phoneHead` (owner-approved 2026-11-14, cook r06 jobs — /c/jobs below sm): announced by the same sr-only live
   * copy, printed nowhere ("All 54" in the city row and Show more say it).
   */
  // `subcats` (hub question 47): the row is controls only, so the count is read to a screen reader there, not printed.
  const phoneNote = serverMode && !loadError && (
    <p className={cn('ml-auto min-w-0 truncate sm:hidden', goods ? 'text-t-meta text-muted-foreground' : PHONE_COUNT_TYPE, (subcatTabs || phoneChips != null) && 'max-sm:sr-only')} aria-live="polite">
      {phoneCountText(tr, grouped, { awaiting: awaitingFirstRows, shown: shown.length, total: resultTotal })}
    </p>
  )

  // Same tab visuals as the explorer's results strip (kept in sync deliberately); the sticky/header-hide coupling is opt-in
  // (`pinStrip`, the /c pages — a category is anything but short: 4,706 rentals).

  // ⛔ A PINNED PHONE STRIP PAINTS IT TRANSPARENT until it is stuck, its 1px kept (owner, 2026-11-16, hub Q15; a goods category's
  // alone from owner-approved 2026-11-14, cook r06 goods).
  // ⚠️ THE HAIRLINE SITS ON THE CONTENT BOX, like the home toolbar's and the canon's (§4: no doubled
  // frame). It used to bleed to the page frame with `-mx-3 px-3 sm:-mx-6 …`, 32px wider than the grid
  // under it at 1440 (C1-HAIRLINE). Tab label x positions are unchanged: the bleed's padding undid it.
  // ⛔ EXCEPT /c/rentals' PHONE ROW (owner-approved 2026-11-14, cook r06 rentals-a — `phoneWide` with `phoneOneRow`): there the
  // swipe row and its hairline reach the screen edges, below sm only.
  // `data-horizontal:flex-row` restates the base's `data-horizontal:flex-col` with its own modifier so
  // tailwind-merge drops it; the base's gap-2 is what separates `stripEnd` from the last tab.
  // `max-sm:py-1`: the phone pills' air above the hairline and the room their 44px hit area needs (ui/chip-style PILL_BOX).
  // `phoneOneRow` (batch 93): below sm the root itself is the one-axis scroller instead of a wrapping row — the hairline stays
  // on its content box, `py-1` keeps the 44px hit areas inside its clip, and nothing sets touch-action.
  /** From xl the count stands in the strip and the sentence under it is announced only — while a query runs too, so the grid never moves. */
  const stripCounts = pinStrip && sortable && !!deskSortPill && !PhoneRow && serverMode
  const countInStrip = !stripCounts || loadError ? null
    : awaitingFirstRows ? tr('Searching…', 'Đang tìm…')
    : (countTeachers ? plural(resultTotal, tr('{total} teacher', '{total} giáo viên'), tr('{total} teachers', '{total} giáo viên')) : plural(resultTotal, tr('{total} listing', '{total} tin đăng'), tr('{total} listings', '{total} tin đăng'))).replace('{total}', grouped(resultTotal))
  const sortStrip = (
    <Tabs
      value={subcatTabs ? (subcat || 'all') : tabValue}
      onValueChange={(v) => {
        if (!subcatTabs) return onTabValueChange(String(v))
        hapticSelection()
        setSubcat(v === 'all' ? '' : String(v))
      }}
      className={cn(
        'flex items-center border-b border-border data-horizontal:flex-row max-sm:py-1',
        // `subcats`: one swipe row on a phone too (the chips after Filters), bled to the screen edges as the rentals row is.
        (subcatTabs || phoneChips != null) && 'max-sm:-mx-3 max-sm:px-3 max-sm:gap-x-2',
        phoneOneRow || subcatTabs || phoneChips != null ? 'scrollbar-none max-sm:overflow-x-auto max-sm:overflow-y-hidden max-sm:overscroll-x-contain' : 'max-sm:flex-wrap max-sm:gap-y-1',
        // ⛔ THE RENTALS ROW BLEEDS TO THE SCREEN EDGES, ITS HAIRLINE WITH IT (owner-approved 2026-11-14, cook r06 rentals-a — it
        // reverses, there, "THE HAIRLINE SITS ON THE CONTENT BOX" below): the chips slide out under the screen's edge like the
        // header's full-bleed hairline, not under an invisible gutter, and 8px above and below give the 36px chips air and their
        // 44px hit area inside the scroller's clip. The first chip still starts on the 12px gutter (`px-3`).
        phoneWide && phoneOneRow && 'max-sm:-mx-3 max-sm:px-3 max-sm:py-2',
        // Every filled phone strip (owner, 2026-11-16, hub Q15; a goods category's alone since build 8): no rule under it —
        // transparent, the 1px kept — until a pinned one is pinned over the grid (PinnedStrip marks `data-stuck`): then the
        // border's own colour again. A storefront's is in flow and never sticks: no rule under it on a phone. A strip that is
        // neither keeps its line.
        filledStrip && 'max-sm:border-b-transparent max-sm:group-data-[stuck]/pin:border-b-border',
      )}
    >
      {phoneOneRow?.lead != null && <div className="flex shrink-0 items-center gap-2 sm:hidden">{phoneOneRow.lead}</div>}
      {!phoneHead && sortPill}
      {/* activateOnFocus=false = MANUAL activation: arrows move focus, Enter/Space commits.
          Auto-activation would double-fire Price — focus activates it (asc), then the same
          click's onClick sees it active and cycles straight on to desc.
          `min-w-0 flex-1`, not `w-full`: the list is the scroller and must leave `stripEnd` its
          width, or a phone pushes the Filters link off the row.
          ⚠️ `variant="line"` + `-mb-px overflow-y-hidden` ON THE LIST, the explorer strip's own shape
          (sortTabClass is shared, E-SORT): the -1px that lays the underline over the root's hairline
          used to sit on every TAB, which made this scroller 1px taller inside than out — a live
          vertical scroller under the thumb (explorer-toolbar.tsx measured that trap). */}
      {deskLead != null ? <div className="flex min-w-0 flex-1 items-center py-1.5 max-sm:hidden">{deskLead}</div> : <TabsList
        variant="line"
        activateOnFocus={false}
        // `max-sm:hidden`: a phone sorts with the pill above (2026-10-18).
        className="scrollbar-none -mb-px flex min-w-0 flex-1 flex-nowrap items-center justify-start gap-1 overflow-x-auto overflow-y-hidden overscroll-x-contain rounded-none bg-transparent p-0 group-data-horizontal/tabs:h-auto max-sm:hidden"
      >
        {subcatTabs ? (
          <>
            <TabsTrigger value="all" className={sortTabClass(subcat === '')}>{tr('All', 'Tất cả')}</TabsTrigger>
            {subcatTabs.map((t) => (
              <TabsTrigger key={t.slug} value={t.slug} className={sortTabClass(subcat === t.slug)}>{tr(t.name, t.nameVi)}</TabsTrigger>
            ))}
          </>
        ) : (<>
        <TabsTrigger value="relevance" className={sortTabClass(sort === 'relevance')}>
          {tr('Relevance', 'Liên quan')}
        </TabsTrigger>
        <TabsTrigger value="recent" className={sortTabClass(sort === 'recent')}>
          {tr('Newest', 'Mới nhất')}
        </TabsTrigger>
        <TabsTrigger value="popular" className={sortTabClass(sort === 'popular')}>
          {tr('Most contacted', 'Được quan tâm')}
        </TabsTrigger>
        <TabsTrigger
          value="price"
          onClick={() => {
            // The asc/desc cycle never reaches onValueChange (Base UI skips an already-active
            // tab), so the tick has to be fired here or the second Price press feels dead.
            if (priceSortActive) { hapticSelection(); setSort(sort === 'price-low' ? 'price-high' : 'price-low') }
          }}
          // The spoken form of the visible label, from the phone menu's own options (`sortOptions`), as on the explorer's strip.
          aria-label={sortOptions.find((o) => o.value === (sort === 'price-high' ? 'price-high' : 'price-low'))?.label}
          className={sortTabClass(priceSortActive)}
        >
          {/* 2026-11-06 audit: the tab names the order a tap gives, in words — "Price low → high", and after the re-tap flip
              "Price high → low" — as the explorer's strip has since UX3 NAV-13 (explorer-toolbar.tsx). "Price ⇅" left the
              direction to a 14px glyph, and the two strips said one thing two ways. The phone keeps its sort pill. */}
          {sort === 'price-high'
            ? (salary ? tr('Salary high → low', 'Lương cao → thấp') : tr('Price high → low', 'Giá cao → thấp'))
            : (salary ? tr('Salary low → high', 'Lương thấp → cao') : tr('Price low → high', 'Giá thấp → cao'))}
        </TabsTrigger>
        </>)}
      </TabsList>}
      {/* The count beside the order it is in (lap 3, 26 Dec 2026): it took a line of its own over the grid. The sentence below stays the
          announced copy. */}
      {countInStrip && <span aria-hidden data-strip-count="" className="shrink-0 whitespace-nowrap pr-3 text-t-meta text-muted-foreground tabular-nums max-xl:hidden">{countInStrip}</span>}
      {deskSortPill}
      {phoneOneRow?.deskEnd != null && <div className="flex shrink-0 items-center gap-2 max-lg:hidden">{phoneOneRow.deskEnd}</div>}
      {/* At the far end from sm (the tablist takes the rest); right after the pill on a phone. The short rule
          that stood before it on a phone — an edge for the tabs scrolling under the link — went with the tabs. */}
      {stripEnd && <div className={cn('flex shrink-0 items-center', phoneOneRow?.lead != null && 'max-sm:hidden')}>{stripEnd}</div>}
      {/* `phoneOneRow`: the page's Map and district chips after Filters, phones only (from sm the page's own "By area" row
          carries them). DOM order = visual order: pill → (tabs, sm up) → Filters → Map → districts. */}
      {phoneOneRow?.chips != null && <div className="flex shrink-0 items-center gap-2 sm:hidden">{phoneOneRow.chips}</div>}
      {phoneChips != null && <div className="flex shrink-0 items-center gap-2 sm:hidden">{phoneChips}</div>}
      {/* `subcats` (hub question 47): the subcategories after Filters, phones only (from sm they are the tabs). A pressed chip
          is the one shown; pressing it again is All. `pill-rest` takes the pinned strip's filled grey at rest (globals.css). */}
      {subcatTabs && (
        <div className="flex shrink-0 items-center gap-2 sm:hidden">
          {subcatTabs.map((t) => (
            <Chip
              key={t.slug}
              size="md"
              tone="neutral"
              pressed={subcat === t.slug}
              onPressedChange={(on) => { hapticSelection(); setSubcat(on ? t.slug : '') }}
              className="pill-rest relative tap-44"
            >
              {tr(t.name, t.nameVi)}
            </Chip>
          ))}
        </div>
      )}
      {!phoneOneRow && !phoneHead && phoneNote}
    </Tabs>
  )

  // Not over a failed query either: "Showing 0 of 63,652" above "Couldn't load listings." reported
  // the failure as an empty answer.
  // `max-sm:hidden` beside a strip: there the phone reads the short twin on the sort row (`phoneNote`), or under
  // `phoneOneRow` on the heading line.
  // 2026-11-06 audit: 14px in body ink, the readable secondary step. At 12px muted it was the faintest line between the strip
  // and the grid on a desktop, for the one figure a reader compares the page by. The phone twin keeps 12px (the sort row's
  // budget) in the same ink.
  // ⛔ Said, not drawn, on /c/jobs and /c/rentals (owner-approved 2026-12-23, hub questions 62 and 63): the list starts a line higher.
  const serverNote = serverMode && !loadError && (
    <p className={cn('text-sm text-body', (PhoneRow || (phoneWide && oneRow)) && 'sm:sr-only', stripCounts && 'xl:sr-only', sortable ? 'max-sm:hidden' : quietCount === 'always' ? 'sr-only' : quietCount && 'max-sm:sr-only')} aria-live="polite">
      {awaitingFirstRows
        ? tr('Searching all listings…', 'Đang tìm trong tất cả tin đăng…')
        : (shown.length >= resultTotal
            ? plural(resultTotal, tr('{total} listing.', '{total} tin đăng.'), tr('{total} listings.', '{total} tin đăng.'))
            : tr('Showing {shown} of {total} listings.', 'Đang hiển thị {shown} trong {total} tin đăng.'))
            .replace('{shown}', grouped(shown.length))
            .replace('{total}', grouped(resultTotal))}
    </p>
  )

  // ⛔ ROWS AT EVERY WIDTH (owner-approved 2026-12-23, hub question 62: "Jobs: rows instead of coloured tiles"). `phoneRow` drew only
  // below sm, over image tiles that repeated each job's words; from md the rows are two abreast and no tile is drawn at all.
  // `first-screen-end` (c/[category]/(index)/layout.tsx) sits on the eighth row, a desktop's first screen.
  const grid = PhoneRow ? (
    <div data-phone-rows="" className={JOB_CARD_GRID}>
      {shown.map((l, i) => (
        <div key={l.id} id={i === Math.min(7, shown.length - 1) ? 'first-screen-end' : undefined} data-sid={l.sellerId}>
          <PhoneRow listing={l} index={i} onOpen={openCard} onPrefetch={prefetchCard} onLocate={locateRow} clockInHtml lazyThumb ownShop={ownShop} employerLogo={l.jobEmployer ? employerLogos?.[logoKey(l.jobEmployer, l.city)] : undefined} />
        </div>
      ))}
    </div>
  ) : (
    <>
    {/* /c/teachers on a phone: 24px between a card's last line and the next photo (owner-approved 2026-11-14, cook r04 teachers —
        the name-first body read crowded at 12). The placeholders below keep the same rows. */}
    <div className={cn(phoneWide ? LISTING_GRID_WIDE : LISTING_GRID, teacherCells && 'max-sm:gap-y-6', goods && 'max-sm:gap-y-6')}>
      {shown.map((l, i) => (
        // `first-screen-end`: what a category page's first paint waits for (c/[category]/(index)/layout.tsx).
        // `phoneWide`: the wide card and its full-width `sizes`. `priority` does NOT change with it: the first four stay eager at
        // every width (a desktop's first row is four), so a one-column phone also loads cards 3–4 with the page, below its first
        // screen — the trade the part plan accepted for desktop parity (seller-listings.test.tsx pins the desktop half).
        <div key={l.id} id={i === Math.min(3, shown.length - 1) ? 'first-screen-end' : undefined} data-sid={l.sellerId} onMouseEnter={() => warmListing(router, l.id)} onFocus={() => warmListing(router, l.id)}>
          <ListingCard listing={l} onOpen={openCard} onLocate={locateCard} priority={i < 4} lcp={i === 0 && !remote} holdPhoto={i >= (phoneWide ? HELD_FROM_WIDE : HELD_FROM_CARD)} wide={phoneWide} sizes={phoneWide ? WIDE_CARD_SIZES : undefined} look={look} ownShop={ownShop} />
        </div>
      ))}
    </div>
    </>
  )

  /**
   * ⚠️ A BARE GRID ONLY WHEN THERE IS NOTHING MORE TO FETCH. This shortcut used to fire on "no search, no
   * sort" alone, which also dropped the count line and Show-more — so a server-paged grid that opts out of
   * the controls (the "More on eno.vn" continuation under a storefront) was silently capped at its first
   * page: measured 24 cards of 76,000 and no way to reach the rest. District pages pass serverScope with
   * sorting off when they hold ≤1 listing; they have nothing further to load and keep the bare grid.
   */
  if (!searchable && !sortable && !(serverMode && serverScope!.total > baseOffset + listings.length)) {
    return phoneHead ? <><div className="mb-4 sm:hidden">{headBlock(false)}{phoneHead.subhead}</div>{grid}</> : grid
  }

  return (
    <ListPayFilterContext value={payFilter}>
    <div className={cn('space-y-4', goods && 'max-sm:space-y-3')} data-listings-ready={ready ? 'true' : undefined}>
      {/* `phoneOneRow` (batch 93): the phone's announced count, in no strip — the heading line paints it (aria-hidden there), so
          a screen reader hears this one. FIRST, where its 1px absolute box sits at x≈0: at the end of the strip's 30 chips
          it would widen the page. Tailwind v4's space-y spaces with margin-block-END, so the strip below keeps its spacing. */}
      {liveCopy && sortable && <p className="sr-only sm:hidden" aria-live="polite">{countText}</p>}
      {headBlock(sortable)}
      {headChips}
      {/* `mapFloatAfter` (build 8, PinnedStrip's note): /c/rentals' phone row floats its Map link once the list header below has
          scrolled past the top — only with that header, and only on the wide one-row page that draws it. */}
      {/* A goods category's row stays pinned too (build 8); every pinned row is filled (PinnedStrip, 2026-11-16). */}
      {sortable && (pinStrip ? <PinnedStrip stayAll={stayStrip} stayPinned={(phoneWide && oneRow) || goods} mapFloatAfter={phoneWide && oneRow ? listHeadRef : undefined} className={phoneHead ? 'max-sm:hidden' : undefined}>{sortStrip}</PinnedStrip> : phoneHead ? <div className="max-sm:hidden">{sortStrip}</div> : sortStrip)}
      {/* The list-head MARKER on the wide one-row page (build 8): an empty box right under the row on a phone, which the pinned
          strip watches to float its Map link once the page's head is past the top. It held /c/rentals' free-check line until the
          renters' availability check was removed (2026-11-25); empty, its margins collapse into the strip's 16px, so the grid
          sits where it would with no marker at all. */}
      {sortable && phoneWide && oneRow && <div ref={listHeadRef} data-list-head="" aria-hidden className="sm:hidden" />}
      {serverNote}
      {searchable && (
        /* Just a search within this seller's catalog — no category/type filters. */
        <div className="flex items-center gap-2 rounded-xl bg-tint px-3 py-2">
          <Search className="h-4 w-4 shrink-0 text-ink-4" aria-hidden />
          <Input
            variant="unstyled"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            aria-label={tr('Search this seller', 'Tìm trong tin của người bán')}
            placeholder={tr('Search this seller', 'Tìm trong tin của người bán')}
            className="min-w-0 flex-1 text-sm"
          />
        </div>
      )}

      {/* ⛔ A FAILED QUERY SAYS SO. Falling back to the page's own rows would present the newest 60
          as though they were the cheapest in the shop — a wrong answer that looks like a right one.
          ⚠️ THE FAULT COIN, NOT A HAND-ROLLED ROW (D-STATES): the row it replaces painted `bg-surface`,
          a colour no token defines, so it drew nothing, and it was the one failure in the app not on
          EmptyState's 'fault' variant. A whole block is right here: on error `shown` is [] (see
          `shown`), so it hides no cards. `tone="bare"` is explicit — the flat canon (§3b), not the
          primitive's dashed default. The alert role rides the title so the message is announced. */}
      {loadError ? (
        <EmptyState
          tone="bare"
          variant="fault"
          icon={AlertTriangle}
          title={<span role="alert">{tr("Couldn't load listings.", 'Không tải được tin đăng.')}</span>}
          action={
            <Button variant="cta" onClick={() => { setLoadError(false); setRemote(null); setRefreshTick((t) => t + 1) }}>
              {tr('Try again', 'Thử lại')}
            </Button>
          }
        />
      ) : null}

      {awaitingFirstRows ? (
        // Placeholders at the page size, so the grid keeps its height and nothing jumps when the
        // real cards land.
        PhoneRow ? (
          <div className={JOB_CARD_GRID} aria-hidden="true">
            {Array.from({ length: Math.min(pageSize, 8) }).map((_, i) => <JobCardRowSkeleton key={i} />)}
          </div>
        ) : (
          <div className={cn(phoneWide ? LISTING_GRID_WIDE : LISTING_GRID, teacherCells && 'max-sm:gap-y-6', goods && 'max-sm:gap-y-6')} aria-hidden="true">
            {Array.from({ length: Math.min(pageSize, 8) }).map((_, i) => <ListingCardSkeleton key={i} teacher={teacherCells} wide={phoneWide} look={look} />)}
          </div>
        )
      ) : shown.length === 0 && !loading && !loadError ? (
        // A search that matched nothing names the way out: the one control that caused it.
        <EmptyState
          tone="bare"
          title={tr('No listings match', 'Không có tin nào khớp')}
          action={q ? <Button variant="outline" onClick={() => setQ('')}>{tr('Clear search', 'Xóa tìm kiếm')}</Button> : undefined}
        />
      ) : (
        <div className={loading ? 'opacity-60 transition-opacity' : 'transition-opacity'} aria-busy={loading || undefined}>
          {grid}
        </div>
      )}

      {/* Load more, only when the scope genuinely holds more than is on screen (past where it starts, on a `paging` page N). */}
      {serverMode && !loadError && shown.length > 0 && (isInitialView ? baseOffset : 0) + shown.length < resultTotal && (
        <div className="flex flex-col items-center gap-2 pt-2">
          {/* A failed page says so HERE, under the rows it kept — and the button retries that page. */}
          {moreError && <p role="alert" className="text-sm text-ink-3">{tr("Couldn't load more listings.", 'Không tải thêm được tin đăng.')}</p>}
          {/* ⛔ ON A /c PAGE IN ITS OWN ORDER IT IS A LINK TO THE NEXT PAGE (`paging`, 2026-12-10): the same box and words, an
              `<a href="…?page=N">` an agent or a crawler follows and a reader without script lands on. A plain click is taken over
              (preventDefault) and loads in place exactly as the button does; a modified click opens the page where asked. The
              href names the first page past what is on screen, so it follows the rows loaded in place; past the last page the
              proxy renders it is the button. */}
          {serverScope?.paging && isInitialView && nextPage(shown.length) !== null ? (
            <Button asChild variant="outline" size="none" className="rounded-xl border-line-strong min-h-10 px-5 text-sm font-bold hover:bg-muted hover:text-foreground aria-disabled:opacity-50">
              <a
                href={categoryPageHref(serverScope.paging.base, nextPage(shown.length)!)}
                aria-disabled={loading || undefined}
                onClick={(e) => {
                  if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
                  e.preventDefault()
                  loadMore()
                }}
              >
                {loading ? tr('Loading…', 'Đang tải…') : moreError ? tr('Try again', 'Thử lại') : tr('Show more', 'Xem thêm')}
              </a>
            </Button>
          ) : (
            <Button variant="outline" size="none" onClick={loadMore} disabled={loading} className="rounded-xl border-line-strong min-h-10 px-5 text-sm font-bold hover:bg-muted hover:text-foreground">
              {loading ? tr('Loading…', 'Đang tải…') : moreError ? tr('Try again', 'Thử lại') : tr('Show more', 'Xem thêm')}
            </Button>
          )}
        </div>
      )}
    </div>
    </ListPayFilterContext>
  )
}
