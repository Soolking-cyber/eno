'use client'

import { useHeaderPinned } from '@/hooks/use-header-pin'
import { useIsPhone } from '@/hooks/use-is-phone'
import { useLayoutEffect, useRef } from 'react'
import { Rows3, LayoutGrid, Map, Play, ArrowUp, ArrowDown, ArrowUpDown, ChevronRight } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Tooltip } from '@/components/ui/tooltip'
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { Toggle } from '@/components/ui/toggle'
import { PILL_BOX, PILL_ON, PILL_OPEN_ATTR, PILL_REST } from '@/components/ui/chip-style'
import { useLanguage } from '@/context/language-context'
import { cn } from '@/lib/utils'
import { sortTabClass } from './sort-tab-class'
import { CustomSelect } from './custom-select'
import { useScrollArrows } from '@/hooks/use-scroll-arrows'
import { useHideOnScroll } from '@/hooks/use-hide-on-scroll'
import { useStuck } from '@/hooks/use-stuck'
import { STROKE_UI } from '@/lib/icon-tokens'
import { MAP_FLOAT, MAP_FLOAT_LABEL } from './map-float'

// Presentational toolbar pieces extracted from ListingsExplorer. Pure: they read a value +
// call a passed handler, own no state — except SortStrip's hide-on-scroll hook (see SortStrip).
export type SortKey = 'newest' | 'recent' | 'price-low' | 'price-high' | 'popular'
export type ViewMode = 'compact' | 'grid' | 'map' | 'video'
/** The sort strip's TAB space, which is deliberately not SortKey: `price` is ONE tab that carries
 *  a direction (asc/desc), so price-low and price-high both select it. Internal to SortStrip. */
type SortTab = 'newest' | 'recent' | 'popular' | 'price'

/** List / Grid / Map / Video view-mode toggle icons. `showVideo` gates the ▷ tab — with a
 *  catalog that has zero videos the Video view is a guaranteed dead end, so the parent hides
 *  the tab until at least one video listing exists (deep links via ?view=video still work).
 *  ⛔ `showMap` gates the Map tab, and unlike Video a deep link does NOT get round it: the teachers feed has no map
 *  at all (gate review, 2026-10-09). Every row there is a teacher and a teacher is never a pin (map-pin-rows.ts), so
 *  the tab could only open a map without one pin and nothing saying why. The explorer also lands `?view=map` on that
 *  feed in the default view (listings-explorer.tsx, `mapOffered`) — this prop only takes the button away.
 *  Default true: every other feed keeps all four.
 *  ⛔ `floatMap` — THE FEED'S MAP FLOATS ON A PHONE (owner-approved 2026-11-15 (build 8), cook r08 rentals; map-float.ts): the
 *  rentals feed's grid shows these four from sm only, as everywhere, EXCEPT that below sm the Map toggle is the floating ink pill
 *  once the head is gone (the host — listings-explorer.tsx ViewChoices — says when), its name in words beside its glyph. The
 *  other three stay `max-sm:hidden` (the phone's view pick has all four). Same button, same handler, same name. */
export function ViewToggles({ viewMode, onViewMode, showVideo = true, videoUnknown = false, showMap = true, floatMap = false }: {
  viewMode: ViewMode
  onViewMode: (m: ViewMode) => void
  showVideo?: boolean
  /** The probe has not answered: its place is held, so the row does not move when it does. */
  videoUnknown?: boolean
  showMap?: boolean
  /** The rentals feed's phone (the note above): its host renders these with `max-sm:contents`, so every toggle but the floated Map steps down. */
  floatMap?: boolean
}) {
  const { tr } = useLanguage()
  const phoneOff = floatMap ? 'max-sm:hidden' : undefined
  // p-2.5 + 20px icon = a 40px box (h-5 is the §4 ladder step for action-row icons — the old
  // h-[18px] was an off-ladder arbitrary size).
  // ⚠️ `tap-44` FITS HERE EXACTLY, AND THIS COMMENT USED TO SAY THE OPPOSITE. The four toggles sit
  // a `gap-1` (4px) apart, i.e. at a 44px PITCH. A centred 44px hit area on a 40px box reaches 2px
  // each side — half of each gap — so neighbouring extenders ABUT and cannot overlap. Measured
  // without it: 40px targets with a 4px dead strip between every pair. The overlap failure the old
  // note feared (the video-feed rail) needs a pitch under 44px; re-check this if the gap or the
  // padding ever shrinks. `relative` is the tap-44 contract: ui/button is not positioned.
  const tab = (mode: ViewMode) =>
    // The current view: the selected grey under an ink glyph (owner, 2026-11-17: "Grey everywhere"; it was the accent glyph).
    cn('relative rounded-lg p-2.5 transition-colors duration-200 cursor-pointer tap-44', viewMode === mode ? 'bg-line-strong text-foreground icon-own-ink' : 'text-body hover:bg-muted')
  /**
   * ⛔ THE PER-GLYPH `wash()` IS GONE BECAUSE IT NEVER RENDERED. It carried a careful comment about
   * §5 duotone — "the glyph's ONE closed region gains the brand wash" — and named a child selector
   * per icon: `[&>rect]` for Rows3, `[&>rect:first-of-type]` for LayoutGrid, `[&>path:first-of-type]`
   * for Map, `[&>polygon]` for Play. Those children do not exist in this app's DOM. The icons are
   * `<use href="…#glyph">` references into an external sprite, and the repo already has this written
   * down elsewhere: a class cannot style inside a `<use>` shadow tree — only inherited properties
   * and custom properties cross that boundary. So the fill was never applied and the only thing
   * marking the active view was the ink colour from `tab()`.
   * ⚠️ IT LOOKED FINE THE WHOLE TIME, which is why nobody caught it: `text-accent-foreground` alone
   * reads as selected, so the missing half was invisible.
   * ⚠️ THE REAL MECHANISM IS ALREADY WIRED: `aria-pressed` on each button drives the app's
   * `.i-rest`→`.i-on` swap in globals.css (Solar Bold weight + accent colour). If the duotone back
   * plate is genuinely wanted here, it has to go through scripts/gen-icons.mjs's DUOTONE list and
   * be driven by `--i-back-color` / `--i-back-opacity`, because a custom property is the only thing
   * that crosses into the sprite.
   */
  return (
    <>
      <Tooltip content={tr('List view', 'Danh sách')} side="bottom">
        <Button variant="bare" size="none" onClick={() => onViewMode('compact')} aria-label={tr('List view', 'Danh sách')} aria-pressed={viewMode === 'compact'} className={cn(tab('compact'), phoneOff)}>
          <Rows3 className="h-5 w-5" />
        </Button>
      </Tooltip>
      <Tooltip content={tr('Grid view', 'Lưới')} side="bottom">
        <Button variant="bare" size="none" onClick={() => onViewMode('grid')} aria-label={tr('Grid view', 'Lưới')} aria-pressed={viewMode === 'grid'} className={cn(tab('grid'), phoneOff)}>
          <LayoutGrid className="h-5 w-5" />
        </Button>
      </Tooltip>
      {showMap && (
        <Tooltip content={tr('Map view', 'Xem Bản đồ')} side="bottom">
          <Button variant="bare" size="none" onClick={() => onViewMode('map')} aria-label={tr('Map view', 'Bản đồ')} aria-pressed={viewMode === 'map'} className={floatMap ? cn(tab('map'), phoneOff, MAP_FLOAT) : tab('map')}>
            <Map className="h-5 w-5" />
            {/* Floated, its name is in words too — the aria-label's own, so the visible label is the accessible name. */}
            {floatMap && <span className={MAP_FLOAT_LABEL}>{tr('Map view', 'Bản đồ')}</span>}
          </Button>
        </Tooltip>
      )}
      {!showVideo && videoUnknown && <span aria-hidden className={cn(tab('video'), 'invisible', phoneOff)}><Play className="h-5 w-5" /></span>}
      {showVideo && (
        <Tooltip content={tr('Video view', 'Xem Video')} side="bottom">
          <Button variant="bare" size="none" onClick={() => onViewMode('video')} aria-label={tr('Video view', 'Video')} aria-pressed={viewMode === 'video'} className={cn(tab('video'), phoneOff)}>
            <Play className="h-5 w-5" />
          </Button>
        </Tooltip>
      )}
    </>
  )
}

/**
 * THE PHONE'S ONE VIEW SWITCH (owner, 2026-10-18: fold the phone's results row into one compact line). The four
 * view icons were what made that row two lines — "Recommended" over its count, with 172px of icons centred across
 * both (44px). One pill now offers the same views, behind the same gates as ViewToggles (`showMap`, `showVideo`),
 * so every view is still one tap and a pick away, and the row is a single 36px line. From sm the four icons stay.
 * A <CustomSelect>, so it is the same Base UI select as the sort and facet pills beside it, and goes wherever they
 * go on a phone.
 * ⚠️ ICON-ONLY ON SCREEN, NAMED IN FULL: the pill shows the current view's glyph and ⌄, and the view's name rides
 * the trigger as sr-only text, so a screen reader hears "View, Grid view" — and a voice user can say what it is.
 * ⚠️ A view is never "applied" the way a filter is, so the pill keeps the resting tint whichever is picked
 * (CustomSelect would otherwise paint any value but 'all' / 'newest' as active).
 */
export function ViewSwitch({ viewMode, onViewMode, showVideo = true, showMap = true, className, variant = 'pill' }: {
  viewMode: ViewMode
  onViewMode: (m: ViewMode) => void
  showVideo?: boolean
  showMap?: boolean
  className?: string
  /**
   * ⛔ 'circle' — THE GOODS SEARCH'S VIEW PICK (owner-approved 2026-11-14, cook r06 goods): the same select as a 36px round chip
   * (white, the 1px line-strong edge) holding the current view's 20px glyph and no chevron — the circle is the control. Same
   * name ("View, Grid view"), same options, same gates; `tap-44` from PILL_BOX. Since build 7 (owner-approved 2026-11-15, cook
   * r07 goods) it is the FIRST CHIP OF THE CONTROL ROW (SortStrip `phoneView`), no longer on the title line.
   */
  variant?: 'pill' | 'circle'
}) {
  const { tr } = useLanguage()
  // The order and the words of ViewToggles' own labels.
  const options: { value: ViewMode; label: string }[] = [
    { value: 'compact', label: tr('List view', 'Danh sách') },
    { value: 'grid', label: tr('Grid view', 'Lưới') },
    ...(showMap ? [{ value: 'map' as const, label: tr('Map view', 'Bản đồ') }] : []),
    ...(showVideo ? [{ value: 'video' as const, label: tr('Video view', 'Video') }] : []),
  ]
  const Glyph = viewMode === 'compact' ? Rows3 : viewMode === 'map' ? Map : viewMode === 'video' ? Play : LayoutGrid
  const circle = variant === 'circle'
  return (
    <CustomSelect
      value={viewMode}
      onChange={(v) => onViewMode(v as ViewMode)}
      options={options}
      label={tr('View', 'Chế độ xem')}
      triggerLabel={options.find((o) => o.value === viewMode)?.label}
      labelClassName="sr-only"
      icon={<Glyph className={circle ? 'size-5 shrink-0' : 'size-4 shrink-0'} />}
      indicator={circle ? 'none' : 'down'}
      searchable={false}
      className={circle ? cn(PILL_BOX, PILL_OPEN_ATTR, 'size-9 justify-center p-0') : cn(PILL_BOX, PILL_OPEN_ATTR)}
      activeClassName={PILL_REST}
      wrapperClassName={cn('w-auto shrink-0', className)}
    />
  )
}

/**
 * The view circle's place on a COLD search link's first frame (build 7, owner-approved 2026-11-15, cook r07 goods): the strip's
 * row opens on the view pick there now (SortStrip `phoneView`), and the ISR home painted under the pre-paint mask has none.
 * `.view-pick-reserve` is display:none, except where `.scope-chip-reserve` shows (globals.css, the goods cold-link rules: a
 * phone whose pre-paint script folds a link with no category) — there it holds the circle's 36px, invisible, ahead of the
 * scope chip's reserve, so when the fold draws the real circle and chip the pills after them do not move. 36 × 36 is the
 * circle trigger's box (PILL_BOX `min-h-9` + `size-9`, border inside), and CustomSelect's wrapper adds nothing around it.
 * Decorative: aria-hidden, a span, never focusable.
 */
export function ViewPickReserve() {
  return <span aria-hidden className="view-pick-reserve size-9 shrink-0" />
}

/**
 * SortStrip's hide-on-scroll value, for the explorer's desktop map (`--map-top`), which must follow the same flip without
 * the explorer re-rendering. A plain store read with useSyncExternalStore: the map split mounts with the CURRENT value.
 * ⛔ NOT A SECOND useHideOnScroll() IN THE MAP SPLIT. Every instance starts "shown" when it mounts, and the map mounts in
 * the middle of a visit (the Map toggle in the results row, reached by scrolling down, so the header is already hidden):
 * a hook of its own would pin the map 105px low and short under a header that is gone, until the next scroll.
 */
export type HeaderHiddenSignal = {
  get: () => boolean
  set: (hidden: boolean) => void
  subscribe: (onChange: () => void) => () => void
}
export function createHeaderHiddenSignal(): HeaderHiddenSignal {
  let hidden = false
  const listeners = new Set<() => void>()
  return {
    get: () => hidden,
    set: (next) => {
      if (next === hidden) return
      hidden = next
      listeners.forEach((onChange) => onChange())
    },
    subscribe: (onChange) => {
      listeners.add(onChange)
      return () => { listeners.delete(onChange) }
    },
  }
}

/** One-row sort strip (Shopee's learned pattern: Liên quan | Mới nhất | Được quan tâm | Giá) —
 *  one-tap tabs on all sizes. Sticky below the header's slot; the offset follows the header
 *  when it auto-hides on scroll-down. The price tab carries its direction arrow (asc → re-tap
 *  flips). onPickSort wraps the parent's startFilterTransition(setSort). */
export function SortStrip({
  sort,
  onPickSort,
  goodPrice,
  onGoodPrice,
  goodPriceOffered = true,
  goodPriceMayCome = false,
  onHeaderHidden,
  leading,
  phoneLead,
  phoneView,
  phoneScope,
  phonePrices,
  deskScope,
  deskTail,
  look,
  priceLabel = 'price',
  stayPinned = false,
}: {
  sort: SortKey
  onPickSort: (s: SortKey) => void
  /**
   * What the price tab is called. Over jobs it sorts by the SALARY in the price column, and a "Price"
   * tab over job cards reads as a fee (K-ORANGE, 2026-09-29) — same prop as SellerListings'.
   */
  priceLabel?: 'price' | 'salary'
  /**
   * The "Good price" filter (owner, 2026-09-15: "add good price sorting here … tap good price will show
   * prices that are good in that subcategory model"; "good price button should be green when tapped").
   * It lives in this strip because that is where the owner asked for it, but it is a FILTER, not a
   * fifth sort: it narrows the rows and combines with whichever tab is selected, so Good price + Price ↑
   * lists the cheapest good deals. Hence a Toggle beside the tablist, never a tab inside it.
   */
  goodPrice: boolean
  onGoodPrice: (on: boolean) => void
  /**
   * False when "Good price" would narrow nothing — no listing in view is priced below its market
   * band, or every one is (the feed's `facets.deal`). Measured on production 2026-09-25: it returned
   * 0 in 71 of 83 category and subcategory views, because only Electronics carries market bands. The
   * toggle is then not drawn (owner: "show only available filter options") — unless it is ON, which
   * must stay visible so it can be switched off. Defaults to true: no counts, no evidence. The explorer
   * passes false for a server-rendered view outside Electronics (2026-11-03): drawn and then taken away
   * when the counts came, it moved the sort tabs 111px sideways about a second into every load.
   */
  goodPriceOffered?: boolean
  /**
   * A SEARCH WITH NO CATEGORY ON A COMPUTER (blind test of 25 Dec 2026, three of three judges): the "All categories" chip opens this row,
   * the filters follow and the order is the phone's own select at its end, so the row of fourteen category chips above it goes —
   * they are what the chip opens (listings-explorer.tsx `deskRow`).
   */
  deskScope?: React.ReactNode
  /** After the order on that same row: the map's count and its views. */
  deskTail?: React.ReactNode
  /**
   * The view can carry good prices at all, so the toggle may still come (it is held a place from 1200px until it does: the
   * reserve at its render). The explorer says so for the views that can hold Electronics — the home, a search and the
   * category itself — the only listings with market bands (production, 2026-12-07: 892 banded, every other category 0).
   * Elsewhere nothing is held and the strip keeps its own width. Default false.
   */
  goodPriceMayCome?: boolean
  /**
   * Told every hide/reveal flip of the header, in the same commit (a layout effect), for a reader outside this strip:
   * the explorer hands `createHeaderHiddenSignal().set` here for its desktop map. Must be a stable function.
   */
  onHeaderHidden?: (hidden: boolean) => void
  /**
   * The filter controls, rendered on the LEFT of this same row.
   *
   * ⚠️ A SLOT RATHER THAN A SIBLING ROW, AND THE STICKY IS THE WHOLE REASON. The wireframe puts
   * filters and sort on ONE line (owner, 2026-08-12: "clean 2 lines fit all"). The obvious way to
   * get that is to wrap both in a flex row in the caller — but this component IS the sticky bar
   * under the header, and its `top` offsets carry behaviour that took real incidents to get
   * right: the safe-area inset so the tabs do not sit under the Dynamic Island once the header
   * slides away, the dual env()/custom-property path for older Android WebViews, and the negative
   * margins that bleed its background to the page gutter. Moving the sticky up to a wrapper would
   * have re-derived all of it blind. Passing the filters IN keeps every one of those properties
   * untouched and still produces one line.
   *
   * ⚠️ IT WRAPS BELOW sm ON PURPOSE. The tab strip is a snap scroller on a phone (see the
   * touch-action note on the list below), and a filter bar beside it would leave both too narrow to scroll
   * sensibly. `basis-full sm:basis-auto` gives the filters their own line on mobile and shares
   * the row from sm up, which is where the wireframe's layout applies.
   *
   * ⛔ LOCAL TRY, 2026-09-30 — THE OWNER ASKED TO TRY ONE ROW ON PHONES, reversing the paragraph
   * above for widths below sm (the "clean 2 lines fit all" arrangement of 2026-08-12 is kept above
   * as the history). Below sm the filters no longer take their own line: the whole strip is ONE
   * horizontal scroller — a compact sort pill FIRST (the current sort, opening the choices through
   * CustomSelect, the same Base UI select the facet pills are), then the facet pills, then Good price.
   * The tab list is not drawn below sm; from sm up nothing changes. The two nested-scroller traps the
   * notes below describe are avoided the same way: below sm the facet row and the tab/toggle row stop
   * scrolling (`max-sm:overflow-visible`) and the ONE scroller is the row that holds them all.
   * Measured at 390×844: first card 447 → see listings-explorer.tsx at the SortStrip call site.
   */
  leading?: React.ReactNode
  /** First in the PHONE row, before the sort pill: the applied chips and Clear all (result-line.tsx PhoneFilterChips). */
  phoneLead?: React.ReactNode
  /**
   * ⛔ FIRST OF ALL IN THE PHONE ROW, before `phoneScope` (owner-approved 2026-11-15 (build 7), cook r07 goods — it reverses r06's
   * view circle at the title line's end): the goods search's view pick, a 36px white circle (ViewSwitch `variant="circle"`),
   * so the row reads view · All categories · Sort · Price … — every control on one quiet line, in the DOM where it shows. The
   * caller passes it on a phone only (listings-explorer.tsx `oneRow`), or a cold link's invisible place (ViewPickReserve).
   */
  phoneView?: React.ReactNode
  /**
   * ⛔ FIRST IN THE PHONE ROW after `phoneView`, before `phoneLead` (owner-approved 2026-11-14, cook r06 goods): the goods search's
   * scope chip, "All categories ⌄" (ladder-compact-row.tsx ScopeChip) — the category ladder's way in joins the filter row, so a
   * search with no category picked has ONE control row. The caller passes it on a phone only (listings-explorer.tsx `oneRow`).
   */
  phoneScope?: React.ReactNode
  /**
   * The rentals list's price buttons (owner, 2026-12-23, hub question 57; rental-price-chips.tsx RentalPriceToggles), right after
   * `phoneScope` and before the applied chips, so the price picked is on screen without a swipe. A phone only.
   */
  phonePrices?: React.ReactNode
  /**
   * ⛔ 'goods' — THE GOODS SEARCH'S STRIP ON A PHONE (owner-approved 2026-11-14, cook r06 goods; src/lib/goods-surface.ts). Below
   * `sm` only it is OPAQUE: the page's white, no blur (it reverses, there, the frosted in-flow bar) — a grid passing under it
   * must not show through; and IT STAYS PINNED (owner-approved 2026-11-15 (build 8), cook r08 goods — the explorer passes
   * `stayPinned` with it; the note there). From `sm`, and on every other feed, the strip is exactly as below.
   * ⛔ A SHOP'S STRIP (/s/[handle], the explorer with `sellerId`) passes it too (owner, 2026-11-16, hub Q15 "filled strips on
   * feeds and shops" — the storefront batch, cook store-r12c S3): opaque on a phone, WITHOUT `stayPinned` — it leaves with the
   * header as below.
   * ⛔ WHAT WAS THE GOODS STRIP'S ALONE IS EVERY PHONE STRIP'S NOW (owner, 2026-11-16, hub Q15: "one chip look … filled strips on
   * the feeds"; cook r12 R2, rentals +0.34/+0.37 with R1). It reverses, below `sm` on every feed, r05's white + hairline pills
   * (2026-11-14) and the UI climb 2026-11-05 "AT THE DEFAULT ORDER THE PILL SAYS 'Sort'"; build 8 (2026-11-15) had done it for
   * the goods search alone:
   *   · ⛔ FILLED PILLS: `data-pills="filled"` on every strip — every resting pill in the row is the field grey with no edge,
   *     pressed or open a step deeper, applied PILL_ON's selected grey (`line-strong`, ink label — owner, 2026-11-17: "Grey
   *     everywhere"; it was the ink fill) (globals.css, the filled strips — one rule for every pill the
   *     row holds, its own or handed in). Server-rendered, so a cold link's first frame is already filled;
   *   · THE SORT PILL NAMES ITS ORDER: at the default order "Relevance" / "Liên quan" — the label the pill always carried for a
   *     screen reader, shown — with no ⇅ and no "Sort" word; any other order keeps its glyph (a price order's ↑/↓ is its only
   *     sign of direction);
   *   · THE HAIRLINE ONLY WHILE STUCK: transparent (its 1px kept, so the height never moves) while the strip sits in place, the
   *     border's own colour once it is pinned over the grid (`useStuck` — a colour, never a box).
   */
  look?: 'goods'
  /**
   * ⛔ THE RENTALS FEED'S PHONE ROW STAYS PINNED (owner-approved 2026-11-14, cook r06 rentals-a — the explorer passes it for the
   * one-column rentals grid, listings-explorer.tsx `rentalsWide`) — ⛔ AND SO DOES THE GOODS SEARCH'S (owner-approved 2026-11-15
   * (build 8), cook r08 goods: StockX's pinned controls — the explorer passes it with `look="goods"`, `goodsLook`, so the view
   * pick, All categories, Relevance and the filter pills stay one tap away down a grid of 48 cards). Below `sm` only, it reverses "THIS BAR LEAVES WITH THE
   * HEADER" (owner, 2026-08-12, below): while the header is hidden the bar pins at the safe-area top instead of parking at
   * -9rem, so Sort, Filter, Price and Area stay one tap away down a list of homes a screen each. It is OPAQUE there (the page's
   * white, no blur): a card passing under a bar that never leaves must not show through it. `top` is still the only property
   * that moves; the `material` and `material-bar` markers stay (the prefers-contrast rules read them). From `sm`, and on
   * every other feed, the bar is exactly as below.
   */
  stayPinned?: boolean
}) {
  const { tr } = useLanguage()
  // ⛔ THE STRIP RUNS THE SCROLL HOOK ITSELF; THE EXPLORER DOES NOT (smooth-01, 2026-11-10). It used to be called in
  // ListingsExplorer and passed down, so every hide/reveal flip re-rendered the whole explorer: measured at phone 4x,
  // 395 components and an ~83 ms task on `/`, as the header and this strip start to move. Here a flip re-renders this
  // strip and the map split (`onHeaderHidden`). Same hook, same per-visit rule; the strip mounts with the explorer,
  // so its instance starts at the same moment the explorer's did.
  // The home page pins the header (build 8, use-header-pin.ts): it is on screen however the page scrolls, so this strip must
  // sit under it, never jump to the top edge on focus where the pinned header would cover it (WCAG 2.4.11, review).
  // Phones only: the header's pin is `max-sm:` (header.tsx); from `sm` it still slides, so the strip keeps following it (review).
  const isPhone = useIsPhone()
  const headerPinned = useHeaderPinned() && isPhone
  const headerHidden = useHideOnScroll() && !headerPinned
  useLayoutEffect(() => { onHeaderHidden?.(headerHidden) }, [headerHidden, onHeaderHidden])
  const goods = look === 'goods'
  // Every phone strip's hairline shows once it is pinned (`look`'s note, 2026-11-16): the strip's own sticky box, read on a phone.
  const rootRef = useRef<HTMLDivElement>(null)
  const stuck = useStuck(rootRef, isPhone)
  const priceSortActive = sort === 'price-low' || sort === 'price-high'
  // The strip is a real ARIA tablist (ui/tabs → Base UI Tabs), driven by the URL/parent state, so
  // it uses the CONTROLLED api: value + onValueChange. The two price directions collapse onto ONE
  // tab — `price` — because they are one tab that carries a direction, not two tabs.
  // Re-tests inline rather than reusing priceSortActive: TS narrows `sort` through the literal
  // comparison, not through a boolean const, so the else branch is provably not a price key.
  const activeTab: SortTab = sort === 'price-low' || sort === 'price-high' ? 'price' : sort
  // Re-tap on the ALREADY-active price tab flips asc↔desc. That is not a value change, so
  // onValueChange never fires for it — it has to stay an onClick (see the tab below).
  const flipPrice = () => onPickSort(sort === 'price-low' ? 'price-high' : 'price-low')
  // THE PHONE ROW (see `leading`'s 2026-09-30 note). The same five orders the tabs reach, with the
  // price tab's two directions spelled out as two options — a menu has no "re-tap flips".
  const salary = priceLabel === 'salary'
  const sortOptions: { value: SortKey; label: string }[] = [
    { value: 'newest', label: tr('Relevance', 'Liên quan') },
    { value: 'recent', label: tr('Newest', 'Mới nhất') },
    { value: 'popular', label: tr('Most contacted', 'Được quan tâm') },
    { value: 'price-low', label: salary ? tr('Salary: low to high', 'Lương: thấp đến cao') : tr('Price: low to high', 'Giá: thấp đến cao') },
    { value: 'price-high', label: salary ? tr('Salary: high to low', 'Lương: cao đến thấp') : tr('Price: high to low', 'Giá: cao đến thấp') },
  ]
  // The pill says the CURRENT order in the tab's own words ("Price" + its arrow), not the menu's
  // long option label, so it stays as narrow as a tab.
  const sortPillLabel = priceSortActive
    ? (salary ? tr('Salary', 'Lương') : tr('Price', 'Giá'))
    : (sortOptions.find((o) => o.value === sort)?.label ?? tr('Sort by', 'Sắp xếp'))
  const SortGlyph = sort === 'price-low' ? ArrowUp : sort === 'price-high' ? ArrowDown : ArrowUpDown
  // Every phone strip's sort pill at the default order: the order's name alone, no ⇅ (`look`'s note, 2026-11-16).
  const sortGlyphShown = sort !== 'newest'
  // The phone row's scroller, for the edge "›" (category-rail.tsx's pattern — see below). `page` is the
  // desktop arrows' own step (85% of the row), so the phone button scrolls exactly as "Scroll right" does.
  const { scrollerRef: phoneRowRef, canRight: phoneRowCanRight, page: pagePhoneRow } = useScrollArrows<HTMLDivElement>({ watch: sort })
  // The tabs' commit (the plain list's click and the root's onValueChange): the price tab's two directions collapse onto `price`.
  const pickTab = (value: unknown) => {
    const next = value as SortTab
    onPickSort(next === 'price' ? (sort === 'price-low' ? 'price-high' : 'price-low') : next)
  }

  // One select, in the reading order of its row: first on a phone, last beside `deskScope` (a CSS `order` would send the keyboard back).
  const sortSelect = (
    <CustomSelect
      value={sort}
      onChange={(v) => onPickSort(v as SortKey)}
      options={sortOptions}
      label={tr('Sort by', 'Sắp xếp theo')}
      triggerLabel={sortPillLabel}
      // ⛔ THE PILL NAMES ITS ORDER ON EVERY STRIP (owner, 2026-11-16, hub Q15 — `look`'s note): "Relevance" at the default
      // order, with no ⇅ and no "Sort" word. It reverses the UI climb 2026-11-05 "AT THE DEFAULT ORDER THE PILL SAYS 'Sort'"
      // everywhere (build 8 had for the goods strip). Any other order keeps its glyph in front of its name.
      icon={sortGlyphShown ? <SortGlyph className="size-4 shrink-0" /> : undefined}
      indicator="down"
      searchable={false}
      className={cn(PILL_BOX, sort === 'newest' && PILL_REST, PILL_OPEN_ATTR)}
      activeClassName={PILL_ON}
      wrapperClassName={deskScope ? 'ml-auto w-auto shrink-0' : 'w-auto shrink-0 sm:hidden'}
    />
  )

  return (
    <Tabs
      /**
       * ⚠️ THE ID IS A STYLING HOOK, NOT A LABEL — the home page's wash reaches this bar through it.
       * Owner, 2026-09-18, pointing at the filter strip: "add background blue here too". This bar is
       * chrome that pins directly under the header, and the header already takes the wash's strongest
       * stop (`.home-wash #app-header` in globals.css), so a white bar landing under a blue one broke
       * the band in half. The rule is scoped to `.home-wash`, so /listings and every other explorer
       * keeps the neutral bar; only the home page tints it.
       * ⛔ IT CANNOT BE A CLASS HERE. `bg-background/95` below is a single class, and any tint added
       * beside it would be a same-weight rule decided by stylesheet order rather than by intent — the
       * trap CLAUDE.md records for `render`-prop children. An id selector outranks it outright.
       */
      id="explorer-toolbar"
      ref={rootRef}
      data-stay-pinned={stayPinned || undefined}
      // Every strip's filled pills (`look`'s note, owner 2026-11-16; globals.css, below 40rem only). In the server HTML, so a
      // cold link's first frame is filled too.
      data-pills="filled"
      value={activeTab}
      // MANUAL activation, and keep it that way. Base UI's TabsList defaults
      // activateOnFocus={false}: ←/→ move roving focus, Enter/Space commits, and only the commit
      // reaches this handler. Do NOT "fix" arrows-don't-sort by turning activateOnFocus on — each
      // arrow keypress would then commit a sort and fire a fresh product query (four of them just
      // to arrow across the strip), and on Price it would auto-flip asc→desc mid-traverse. (The
      // plain list's arrows only move focus too.)
      onValueChange={pickTab}
      className={cn(
        // `block` drops the Tabs root's base `flex` (there are no panels here — the results grid
        // is the de-facto panel and lives outside this component), so the sticky bar stays the
        // exact block box it was.
        'block',
        // Swapping `top` (vs transform) is a no-op while still in normal flow, so it never
        // jolts the layout above — it only glides once actually stuck.
        // ⚠️ NO `border-b` HERE — IT MOVED TO THE INNER ROW, AND THE TWO ARE NOT THE SAME WIDTH.
        // This element deliberately bleeds past the page gutter (`-mx-3 sm:-mx-6 lg:-mx-8` below)
        // so its frosted background covers the full viewport once stuck. The hairline was riding on
        // that same box, so it ran one gutter wider than the content on each side — 12px at phone
        // sizes, 32px at lg — and read as a rule that missed the banner and cards it was supposed to
        // sit under (owner, 2026-08-13: "shorten this hairline to match the banner length").
        // The BACKGROUND still bleeds; only the line is inset. Keep them separate.
        // `material-bar`: an in-flow bar — no high-contrast outline round it (globals.css, the prefers-contrast block).
        'sticky z-30 bg-background/95 material material-bar backdrop-blur transition-[top] duration-[var(--duration-sticky,250ms)] ease-out motion-reduce:transition-none',
        (stayPinned || goods) && 'max-sm:bg-background max-sm:backdrop-blur-none',
        // ⛔ EXCEPT THE RENTALS FEED'S PHONE ROW (owner-approved 2026-11-14, cook r06 rentals-a — `stayPinned`, above): there it pins
        // at the safe-area top while the header is hidden. ⛔ …AND THE GOODS SEARCH'S (owner-approved 2026-11-15 (build 8), cook r08
        // goods — `stayPinned` again, passed with `look="goods"`). Everything below still holds everywhere else.
        // ⚠️ THIS BAR LEAVES WITH THE HEADER NOW, IT DOES NOT TAKE ITS PLACE (owner, 2026-08-12:
        // "on mobile and desktop when scroll up make these disappear and appear together with top
        // navbar" … "otherwise it should be there on home screen"). It used to swap `top` between
        // the header's height and 0 — so scrolling down replaced one pinned bar with another and the sort strip
        // followed you down the whole page. Both are chrome; both go.
        //
        // ⛔ IT IS DONE WITH `top` ALONE. NOT opacity, NOT transform — BOTH WERE TRIED AND BOTH ARE
        // WRONG, and the reason is the whole subtlety of this element. **A sticky element's `top`
        // is a no-op until it actually sticks**, which is exactly the property needed here:
        // `headerHidden` flips after ~80px of scroll, but this bar does not pin until the rails
        // above it have scrolled past — around 570px on the home page. `opacity-0` in that window
        // does not hide a pinned bar, it blanks a bar sitting IN FLOW halfway down the page.
        // Measured on the built preview at 1440×900: at scrollY 150 the strip was at viewport
        // y=372 with opacity 0 — a 49px hole between the rails and the grid, flickering back on
        // every change of direction. All three reviewers caught the class of bug; opus named this
        // instance. A negative `top` cannot do it: while unstuck it changes nothing at all, and
        // once stuck it parks the bar above the viewport.
        //
        // ⚠️ AND `top` IS THE ONLY PROPERTY IN THE TRANSITION FOR A SECOND REASON. The first draft
        // animated `top`, `transform` and `opacity` off one class flip and a comment claiming the
        // `top` change happened "while the bar is already translated out of sight". One flip is
        // one duration: they interpolate CONCURRENTLY, so mid-animation the bar was ~2rem down,
        // ~24px up and half-opaque — crossing the returning header in plain sight (agy, opus).
        // With one property there is no sequencing claim left to be wrong about.
        //
        // ⚠️ -9rem IS A MEASURED CLEARANCE, NOT A ROUND NUMBER. The bar is 49px tall on desktop
        // and 90px on a phone — and 90px is also what it measures at 320px wide with a category,
        // subcategory, brand, condition and type all applied, i.e. the widest this bar gets is
        // two rows, not three. 144px is a ~60% margin over that worst case. It was -6rem for one
        // round, which cleared 90px by six pixels; opus was right that a bar one wrapped row
        // taller would have peeked back into view. If this bar ever grows a third row, re-measure
        // rather than assuming this still clears.
        // It does NOT need the safe-area inset — that inset exists to keep a bar out from under
        // the Dynamic Island, and this position is off-screen. The VISIBLE pin still carries it:
        // max(env(), var()) is the dual-path inset from `html.native #app-header`, env() on iOS
        // and Android WebView ≥ 140, Capacitor's injected custom property on older Android. Both
        // are 0 on the web, so it is a no-op in a browser.
        //
        // ⚠️ `focus-within:` PUTS IT BACK, AND IT PINS AT THE INSET — **NOT** at inset+3.5rem. That
        // is the branch where the header is HIDDEN, so 3.5rem would reserve a 56px void for a bar
        // that is not on screen and show page content sliding through it (agy, opus). It is not
        // only a keyboard path either: clicking a sort tab focuses it, so a pointer user who
        // clicks and then scrolls down lands in exactly this state. Tabbing into a bar parked
        // 9rem above the viewport would otherwise move focus somewhere the user cannot see.
        // ⛔ +3.5rem IS THE HEADER'S 56px (h-14 since 2026-10-18 — owner: "slimmer + calm"; 4rem before).
        headerHidden
          ? cn('top-[-9rem] focus-within:top-[max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))]', stayPinned && 'max-sm:top-[max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))]')
          : 'top-[calc(max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))+3.5rem)]',
        // Edge bleed coupled to the page gutter (max-w-7xl px-3 sm:px-6 lg:px-8).
        '-mx-3 px-3 sm:-mx-6 sm:px-6 lg:-mx-8 lg:px-8',
      )}
    >
      {/* The hairline lives on THIS row, not on the bled wrapper — see the note above. It lands at
          the content's own left/right edges, so it lines up with the promo banner and the card grid
          beneath it instead of overshooting into the gutter. */}
      {/* ⛔ PHONE: ONE SCROLLER (owner's one-row try, 2026-09-30 — see `leading`). The hairline stays on
          the outer box at the content's width; the scroller inside bleeds to the screen edges
          (`-mx-3 px-3`, the facet row's own bleed) so pills slide out under the edge rather than being
          sliced at the gutter. From sm the scroller classes are inert and the row is the old one. */}
      {/* Every phone strip (`look`'s note, owner 2026-11-16): no rule under it while it sits in place — transparent, never
          removed, so the strip keeps its 1px — and the line back once it is pinned over the grid (`stuck`). */}
      <div className={cn('relative border-b border-border', !stuck && 'max-sm:border-b-transparent')}>
      {/* ⚠️ `max-sm:py-1` IS THE PILLS' HIT AREA AND THEIR AIR. Since the one chip style (owner, 2026-10-18) the
          phone pills are 36px chips (filled grey since 2026-11-16) with a 44px `tap-44` hit area; this row is their scroller, and a
          scroller clips both axes, so without 4px above and below them the hit area is cut back to 36. It also
          keeps the tinted pills off the hairline. 36 + 8 = the 44px row the old flush pills drew — the strip,
          the reservation around FacetBar (listings-explorer.tsx) and FacetBarFallback did not move. */}
      <div
        ref={phoneRowRef}
        className={cn('flex flex-wrap items-center justify-between gap-x-4 min-[1200px]:flex-nowrap max-sm:-mx-3 max-sm:flex-nowrap max-sm:justify-start max-sm:gap-x-2 max-sm:overflow-x-auto max-sm:overflow-y-hidden max-sm:overscroll-x-contain max-sm:px-3 max-sm:py-1 scrollbar-none', deskScope && 'sm:py-1.5')}
      >
      {/* ⛔ The goods search's view pick opens the row (owner-approved 2026-11-15 (build 7), cook r07 goods — `phoneView`)… */}
      {phoneView}
      {/* ⛔ …then its scope chip (owner-approved 2026-11-14, cook r06 goods — `phoneScope`). */}
      {phoneScope}
      {phonePrices}
      {/* ⛔ THE APPLIED CHIPS LEAD THE PHONE ROW, Clear all first (owner, 2026-11-10: "2 yes"; result-line.tsx PhoneFilterChips). */}
      {phoneLead}
      {/* THE PHONE SORT PILL — first in the row (after any applied chips, owner 2026-11-10) so the order is visible without a swipe. A facet pill
          (ui/chip-style PILL_*, ⌄). Filled grey at rest like every pill on the row (2026-11-16); PILL_ON's selected grey once
          an order other than Relevance is picked (owner, 2026-11-17: "Grey everywhere" — the ink fill, owner-approved
          2026-11-14, until then). */}
      {!deskScope && sortSelect}
      {deskScope && <div className="flex shrink-0 items-center">{deskScope}</div>}
      {/* ⛔ ON A TABLET THE STRIP IS ALWAYS TWO LINES — the facet pills on one, the sort tabs under them (UI climb 2026-11-10).
          From sm the row used to wrap only when it had to, and the undirected home's four pills always had to below
          1000px, while a category's shorter set fit beside the tabs (measured on production: electronics one line from
          744px, rentals from 820, jobs from 834). A cold category link paints the home's ISR seed first, so its strip
          dropped from two lines to one under every result when its own answer landed: CLS 0.16 on /?category=electronics
          and 0.18 on /?category=rentals at 820px. One shape at every tablet width moves nothing and hides no pill (a
          one-line strip was tried: the pills had to scroll, and a search lost "Any condition" to fix a jump it never had).
          ⛔ AND SO IT IS UP TO 1200px (2026-12-07). The pills and the sort row with Good price (or its reserve, below) side
          by side need ~1112px on the home, a search and Electronics (+~15px while the web font is still the fallback), a
          category ≤1002px — so between lg and ~1112 the same seed swap took the strip from two lines to one (cold
          /?category=rentals, jobs, teachers: CLS 0.27 at 1060px; furniture 0.21–0.62), and Good price arriving took the home
          from one to two (0.25–0.28 at 1024–1100). From 1200px every view fits on one line in English and Vietnamese, so it
          may share one line there, and only there.
          ⛔ AND THERE IT NEVER WRAPS (2026-12-23). The page comes in English and swaps to the reader's language after it has painted;
          longer words took the bar to a second line under every result (Russian: CLS 0.36 at 1440px; Polish, German, Spanish, Tamil,
          Filipino… at 1200–1366). The pills keep their width and the sort row, already a scroller, gives way. */}
      {/* Beside `deskScope` the pills share the chip's line at every width (they wrap inside their own box): never a line for one chip. */}
      {leading ? <div className={cn('min-w-0 max-sm:shrink-0 max-sm:basis-auto min-[1200px]:shrink-0 min-[1200px]:grow min-[1200px]:basis-auto', deskScope ? cn('grow basis-auto', deskTail ? 'max-w-[calc(100%-32rem)]' : 'max-w-[calc(100%-11rem)]') : 'basis-full')}>{leading}</div> : null}
      {/* ⚠️ THE TABLIST AND THE GOOD-PRICE TOGGLE SHARE ONE FLEX ROW, AND THE WRAPPER IS WHAT KEEPS THEM
          ON ONE LINE. The TabsList is `w-full` on a phone (its own line, see `leading`); as a direct child
          of the wrapping row above, anything after it would wrap onto a third line. Inside this row the
          list takes the rest (`min-w-0 flex-1` — it is the scroller) and the toggle keeps its own width
          at the end, always visible without scrolling the strip. */}
      {/*
        * ⛔ THE SCROLLER IS THIS ROW, NOT THE TabsList — owner, 2026-09-21: "so all is on one swipe
        * reel". "Good price" is a FILTER, not a fifth sort, so it must stay a Toggle OUTSIDE the
        * `role="tablist"` (a tablist may only contain tabs; an aria-pressed button in one is an
        * a11y violation, and the note on `goodPrice` above says exactly that). Making the shared
        * parent the scroller puts both on one rail without moving the button into the tablist.
        * ⚠️ THE touch-action RULES MOVE WITH THE OVERFLOW. Everything the TabsList comment below
        * says about `overflow-y-hidden`, and about NEVER declaring `touch-action`, now applies HERE
        * — this is the element that owns the horizontal overflow, and it sits inside the STICKY
        * bar, parked under the reader's thumb. A `touch-pan-x` here would re-break "cant scroll app
        * on mobile" exactly as it did on the list.
        */}
      {/* ⚠️ Below sm (2026-09-30 try) this row is NOT a scroller and holds only Good price — the tab list
          is hidden and the row it sits in scrolls instead (`max-sm:overflow-visible`, `max-sm:shrink-0`). */}
      <div className="flex w-full min-w-0 items-center gap-2 sm:w-auto -mb-px scrollbar-none flex-nowrap snap-x snap-proximity overflow-x-auto overflow-y-hidden overscroll-x-contain max-sm:mb-0 max-sm:w-auto max-sm:shrink-0 max-sm:overflow-visible">
      <TabsList
        // variant=line: the default variant paints a bg-muted pill behind the strip.
        variant="line"
        // ⛔ NOT BASE UI'S LIST: its tab registration is a Sync update inside the hydration commit, which pulled every passive
        // effect of the phone home into its longest task (measured 2026-11-25; ui/tabs `plain` has the reason and why a
        // later swap to Base UI was dropped). Same markup, keyboard and click.
        plain={{ value: activeTab, onValueChange: pickTab }}
        className={cn(
          // Same-modifier kills of the list base: inline-flex → flex, w-fit → full width,
          // justify-center → start (it would CENTRE the tabs in the scroller), p-[3px] → none,
          // and the horizontal list's fixed h-8, which would squash the 40px tabs and clip the
          // underline. group-data-horizontal/tabs:h-auto matches the base's modifier verbatim so
          // tailwind-merge removes h-8 rather than racing it on specificity.
          // w-full/justify-start on mobile (own line); from sm it shrinks and sits at the
          // row's right edge beside the filters — the wireframe's arrangement.
          // ⚠️ `w-auto flex-none shrink-0` at EVERY width now, not only from sm. Inside a
          // horizontal scroller a `w-full flex-1` child collapses to the container's width and the
          // tabs compress instead of overflowing — leaving nothing to swipe.
          'flex w-auto min-w-0 flex-none shrink-0 justify-start p-0 group-data-horizontal/tabs:h-auto sm:justify-end',
          // HORIZONTAL RAIL, NOT A DRAGGABLE OBJECT. Three things are load-bearing here:
          //
          //   ⛔ THE FIX FOR "cant scroll app on mobile" (owner, 2026-08-26) IS THE DELETED
          //                 `touch-pan-x`, NOT THE ADDED `overflow-y-hidden` — said plainly because
          //                 a reviewer caught the first version of this comment crediting the wrong
          //                 line, which is exactly how the bad line gets restored later. Measured:
          //                 `scrollHeight - clientHeight === 0` on this element BOTH before and
          //                 after, so there was never any vertical overflow; the only thing eating
          //                 vertical drags was the touch-action declaration.
          //   overflow-y-hidden  Belt and braces, and it retires the ORIGINAL justification rather
          //                 than the symptom: `overflow-x-auto` alone forces overflow-y to COMPUTE
          //                 to `auto` (CSS: once one axis is non-visible the other cannot stay
          //                 `visible`), which is what made "this strip is a two-axis scroller"
          //                 look true and sent the previous author to touch-action. Naming `hidden`
          //                 makes it false by declaration.
          //                 ⚠️ It does NOT newly clip anything: the computed `auto` it replaces
          //                 clips at the same box edge. The tab is exactly the list's height (42 of
          //                 42) and carries a 2px outline at 2px offset, so the focus ring has zero
          //                 headroom and is cut — pre-existing, unchanged here, and worth fixing
          //                 separately by giving the list vertical padding.
          //
          //   ⛔ NO touch-action AT ALL, AND THE ABSENCE IS THE POINT. This carried `touch-pan-x`,
          //                 justified by a comment claiming pan-x "hands every vertical gesture
          //                 back to the page". It does the opposite: `touch-action` names the ONLY
          //                 permitted directions, so a vertical drag BEGINNING here was discarded,
          //                 not forwarded — and this strip is 388px wide on a 393px phone inside a
          //                 STICKY container, i.e. parked under the reader's thumb for the whole
          //                 page. The app looked frozen.
          //                 ⚠️ `pan-x pan-y` was the obvious replacement and is ALSO wrong: any
          //                 touch-action but `auto` drops `pinch-zoom` and double-tap zoom, so it
          //                 would trade "cannot scroll" for "cannot zoom" over the same band, on a
          //                 marketplace where zooming a photo is ordinary behaviour. All three
          //                 reviewers caught that independently.
          //                 ✅ With the vertical axis gone above, `auto` is correct AND minimal —
          //                 there is nothing left for the strip to capture. Verified on the built
          //                 page, one gesture each: vertical swipe starting ON the strip scrolls the
          //                 page 399px (it was 0), horizontal swipe still pans the strip, and a
          //                 pinch over it zooms 1.0 → 2.0.
          //                 ⛔ Do NOT reintroduce a touch-action value here to "be explicit".
          //
          //   -mb-px        Moved here off the tabs (see sortTab): on the tab it left a permanent
          //                 1px scrollHeight > clientHeight, i.e. a live vertical scroller. On the
          //                 list the same pixel overlaps the root's border with zero overflow.
          //   snap-*        With px-3 restored the strip DOES overflow (~24px at 393px, far more
          //                 under OS text scaling). Mandatory snap means it lands on a tab edge
          //                 rather than resting mid-label.
          //
          // overscroll-x-contain stops a sideways flick chaining out to the page/back-gesture.
          // ⚠️ THE OVERFLOW/SNAP/-mb-px SET MOVED UP TO THE ROW (see its comment). Two nested
          // scrollers would trap the gesture in whichever one the thumb landed on, so the tabs
          // would pan while "Good price" stayed put — the opposite of one reel.
          'flex-nowrap items-center gap-1',
          // ⛔ Not drawn below sm (2026-09-30 one-row try): the phone sort pill at the head of the row
          // reaches the same five orders.
          deskScope ? 'hidden' : 'max-sm:hidden',
        )}
      >
        <TabsTrigger value="newest" type="button" className={sortTabClass(sort === 'newest')}>
          {tr('Relevance', 'Liên quan')}
        </TabsTrigger>
        <TabsTrigger value="recent" type="button" className={sortTabClass(sort === 'recent')}>
          {tr('Newest', 'Mới nhất')}
        </TabsTrigger>
        {/* What "most contacted" counts, on hover and keyboard focus (UI climb 2026-11-09: judges could not tell whether it ranks
            chats, buyers or a recent window). feed-query.ts buildFeedOrderBy: contactCount, then views, all time — and
            contactCount is the number of DIFFERENT buyers who asked for the seller's number (one ContactReveal row per buyer,
            api/listings/[id]/contact), not chats: say exactly that (commit review, 2026-11-09). */}
        <Tooltip content={tr("Ranked by how many buyers asked for the seller's number", 'Xếp theo số người mua đã lấy số điện thoại của người bán')} side="bottom">
          <TabsTrigger value="popular" type="button" className={sortTabClass(sort === 'popular')}>
            {tr('Most contacted', 'Được quan tâm')}
          </TabsTrigger>
        </Tooltip>
        <TabsTrigger
          value="price"
          type="button"
          // Fires for BOTH pointer and Enter/Space. Guarded on priceSortActive so it only ever
          // handles the re-tap flip: when the tab is not yet active the click changes the value
          // and onValueChange already selects price-low, so the guard keeps that from double-firing.
          onClick={() => {
            if (priceSortActive) flipPrice()
          }}
          // The spoken form of the visible label, from the phone menu's own options (`sortOptions`): a screen
          // reader says "Price: low to high" rather than "Price low right arrow high".
          aria-label={sortOptions.find((o) => o.value === (sort === 'price-high' ? 'price-high' : 'price-low'))?.label}
          className={sortTabClass(priceSortActive)}
        >
          {/* ⛔ THE TAB SAYS WHICH WAY IT SORTS (UX3 NAV-13, nav audit N15). It read "Price ⇅" one pill away
              from the "Price ▾" FILTER, so the desktop row had two "Price" controls that did different
              things. It now names the order a tap gives — "Price low → high", and after the re-tap flip
              "Price high → low" — and the arrow glyph went with it: the words carry the direction.
              The phone keeps its sort pill (`sortPillLabel`), which has no filter twin beside it. */}
          {sort === 'price-high'
            ? (salary ? tr('Salary high → low', 'Lương cao → thấp') : tr('Price high → low', 'Giá cao → thấp'))
            : (salary ? tr('Salary low → high', 'Lương thấp → cao') : tr('Price low → high', 'Giá thấp → cao'))}
        </TabsTrigger>
      </TabsList>
      {(goodPrice || goodPriceOffered) ? (
      <Toggle
        pressed={goodPrice}
        onPressedChange={onGoodPrice}
        title={tr('Show only listings priced below the market for the same item', 'Chỉ hiện tin có giá thấp hơn thị trường cho cùng sản phẩm')}
        className={cn(
          // ⚠️ IT WEARS THE FACET PILLS' CLOTHES, NOT ITS OWN (owner, 2026-09-16: "match the good price
          // style to other dropdowns so it wont pop out just on press turns green"). It sat in this row
          // as a bordered chip, which read as a fifth, louder control beside Any type / Price / Area /
          // Any condition. Since 2026-10-18 (owner: one chip style) those pills are ui/chip-style's PILL_* —
          // a 36px tinted pill with a 44px hit area — and so is this, minus their chevron, because this
          // one opens nothing. Keep the two in step if facet-bar.tsx moves.
          // ⚠️ From sm it sits beside the 42px tabs instead: a 36px pill centred in their row, which the
          // tabs keep at 42 (the old note here grew this toggle to the tabs' height to stop a 48px pill
          // overhanging their baseline — a pill shorter than the tabs cannot).
          // `snap-start` so it is a stop on the same reel as the tabs, not a straggler after them.
          PILL_BOX,
          'flex w-auto shrink-0 snap-start items-center transition-[background-color,color,scale] duration-100 active:scale-[0.96]',
          PILL_REST,
          // GREEN ONLY WHEN PRESSED (owner, 2026-09-15: "good price button should be green when tapped") —
          // the one pill on the row whose ON look is not PILL_ON's selected grey (owner, 2026-11-17: "Grey everywhere" — it
          // was the ink fill), kept on purpose; its edge goes green with it.
          // `--success` is green-800 in light and green-400 in dark, so the ink flips with it: the page
          // background colour reads on both (white on green-800, near-black on green-400) where a fixed
          // white would fail contrast on the dark theme's light green.
          'data-pressed:border-success data-pressed:bg-success data-pressed:text-background data-pressed:hover:bg-success data-pressed:hover:text-background',
        )}
      >
        {tr('Good price', 'Giá tốt')}
      </Toggle>
      ) : goodPriceMayCome ? (
        // ITS PLACE IS HELD UNTIL IT COMES, where the strip shares one line (from 1200px: the `leading` note). The toggle is
        // drawn only once facets.deal says it narrows the feed, which the server cannot know, ~1.7 s in; on one shared line it
        // would push the right-aligned tabs 113px left. This invisible copy, in the toggle's own pill and words (so any language
        // measures the same — 104.95px both, measured), stands in its exact slot, so nothing moves when the toggle replaces it.
        // Below 1200px the sort row has a line of its own and the toggle only extends it.
        <span aria-hidden="true" className={cn(PILL_BOX, PILL_REST, 'invisible hidden shrink-0 items-center min-[1200px]:flex')}>
          {tr('Good price', 'Giá tốt')}
        </span>
      ) : null}
      </div>
      {deskScope && sortSelect}
      {deskTail && <div className="flex shrink-0 items-center gap-3">{deskTail}</div>}
      </div>
      {/**
        * THE PHONE ROW'S EDGE "›" — category-rail.tsx's, class for class: the static plated chevron at the
        * right edge while there IS more to the right (`canRight`), gone at the end of the row. NOT the rail
        * beam: shelf.tsx reserves the beam for rails of PRODUCTS and names the facet bar as a row that
        * deliberately goes without. `sm:hidden` — from sm this row does not scroll.
        * ⛔ A REAL BUTTON NOW, NOT A `pointer-events-none` SIGNPOST (UX3 NAV-4, nav audit N5). It looks like a
        * control, so people tap it — and the tap fell THROUGH to the pill underneath: measured, it opened the
        * Price sheet (t1-vi-07-tap-arrow). It now does what it looks like: scrolls the row by the desktop
        * arrows' own step (`page(1)`, 85% of the row). IconButton's `tap-44` gives the 32px disc a 44px hit
        * area; the look is unchanged. The trade, stated: a swipe that STARTS on the 32px disc no longer pans
        * the row (the rest of the row still does) — a control cannot also be a pass-through.
        */}
      {phoneRowCanRight && (
        <IconButton
          size="sm"
          onClick={() => pagePhoneRow(1)}
          aria-label={tr('More', 'Xem thêm')}
          // ⛔ NOT ON A TOUCH SCREEN (UI climb, 2026-11-05): there the row swipes, and a 32px disc over the third pill's label read
          // as a layout bug. A mouse in a narrow window has no swipe, so it keeps this button.
          // The hard-clipped pill at the edge says there is more (2026-11-05). A whole-chip fit was tried on 2026-11-14 and
          // dropped in commit review: every round found a new edge case (holes mid-swipe, late rows, stale marks).
          className="material absolute right-0 top-1/2 z-10 -translate-y-1/2 bg-card/70 text-body shadow-sm ring-1 ring-border/60 backdrop-blur-sm pointer-coarse:hidden sm:hidden"
        >
          <ChevronRight className="h-5 w-5" strokeWidth={STROKE_UI} />
        </IconButton>
      )}
      </div>
    </Tabs>
  )
}
