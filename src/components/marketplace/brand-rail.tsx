'use client'

import { Fragment, useEffect, useRef, useState } from 'react'
import { useLanguage } from '@/context/language-context'
import { cn } from '@/lib/utils'
import { WELL, WELL_ITEM, WELL_MENU_ITEM, WELL_PICK, WELL_SHEET_PICK } from '@/components/ui/chip-style'
import { Button } from '@/components/ui/button'
import { BrandLogo } from './brand-logo'
import { Skeleton } from '@/components/ui/skeleton'
import { CountChip, offeredKeys, optionCount, railDimension } from './count-chip'
import { MoreOverflow } from './more-overflow'
import { ModelCascade, hasCascade } from './model-cascade'
import { useScrollArrows, ScrollArrows } from '@/hooks/use-scroll-arrows'
import { IconButton } from '@/components/ui/icon-button'
import { ChevronRight } from '@/components/ui/icons'
import { STROKE_UI } from '@/lib/icon-tokens'
// Type only — erased at compile time, so the client bundle never reaches for the module's
// Prisma/`server-only` chain. Imported rather than restated so the rail's prop and the payload
// the route ships are literally the same type.
import type { FacetCounts } from '@/lib/facet-counts'
import { scrollBehavior } from '@/lib/reduced-motion'
import type { FilterHrefParam } from '@/lib/explorer-url'
import { filterLinkRel } from '@/lib/filter-link-rel'
import { isPlainClick } from '@/lib/plain-click'
import { DropdownMenuLinkItem } from '@/components/ui/dropdown-menu'

/** How many brands the rail asks for, and the most models /api/brands/[slug]/models answers with. */
const BRANDS_ASKED = 40
const MODELS_ANSWERED = 60

type BrandItem = { slug: string; name: string; count: number; iconPath: string | null }

/**
 * ⚠️ MODULE SCOPE, BECAUSE THE SKELETON NEEDS IT BEFORE THE COMPONENT DECLARES IT. This was a
 * `const` in the component body, below the early-return guards — so the loading rail, which has to
 * use the exact same tile width to hold the exact same space, referenced it from inside its
 * `Array.from` callback and would have thrown a temporal-dead-zone ReferenceError the first time it
 * rendered. `tsc` does not flag that (the reference is inside a callback, so it cannot prove the
 * order), which is precisely why moving it beats reordering the guards around it.
 */
/** No per-tile snap target — see the note in category-rail.tsx: a stop every 76px is what made
 *  these rails feel like they fight the swipe. */
const tileCls = 'group flex w-[4.75rem] shrink-0 flex-col items-center gap-1.5 py-1 text-center cursor-pointer select-none'

// Line 2 of the search header. Large, flat square brand tiles (logo in a square
// field + name + live count under, on the canvas — no fill) in one horizontally scrollable
// line. Tapping a brand filters by it and rolls its MODELS out to the right
// (pushing the brands after it); tapping again collapses. Matches the category
// rail's interaction + the home grid's flat look.
//
// ⚠️ TWO DIFFERENT COUNTS MEET IN THIS FILE AND THEY ANSWER DIFFERENT QUESTIONS. `/api/brands`
// returns a `count` per brand and per model scoped ONLY by category + subcategory — that is the
// directory figure this rail has always ORDERED itself by. `facets.brand` / `facets.model` are
// conditional: "how many results if I tap this, given the condition, price, district and
// everything else already chosen" (src/lib/facet-counts.ts). The conditional number is the one
// worth SHOWING; the directory number stays the one that ORDERS. See `sortedBrands` for why the
// order is deliberately not moved onto the conditional counts.
const NO_BRANDS_YET = new Set(['rentals', 'fashion-beauty', 'baby-kids', 'sports'])

export function BrandRail({
  category,
  subcategory = 'all',
  activeBrand,
  activeModel,
  activeLine = '',
  onPickLine,
  facets,
  sellerId,
  onPickBrand,
  onPickModel,
  hrefFor,
}: {
  category: string
  subcategory?: string
  activeBrand: string
  activeModel: string
  /** Current `?line=` prefix, for the cascade. Absent = the caller has not adopted it. */
  activeLine?: string
  /** `(line, model)` from the cascade — at most one set. Absent = keep the flat model grid. */
  onPickLine?: (line: string, model: string) => void
  /**
   * Live chip counts from the feed response's `facets` key (src/lib/facet-counts.ts).
   *
   * OMIT IT ENTIRELY and this rail is byte-for-byte the rail it was before counts existed: no
   * number on a brand tile, the `/api/brands` directory figure on the model chips. PASS `{}` and
   * it carries no numbers at all — because `{}` is a caller that knows about counts and has none
   * to give, which is a different statement from a caller that has never heard of them. See
   * `legacyModelCount`.
   *
   * ⚠️ AN ABSENT DIMENSION IS "NOT COMPUTED", NEVER ZERO — `facets` is `{}` for `offset > 0`, with
   * `?facets=0`, and whenever the computation is shed or fails (all whole-payload states, never
   * per-dimension). ⚠️ THE CALLER MUST NOT OVERWRITE A COMPUTED PAYLOAD WITH AN EMPTY ONE, AND
   * MUST REPLACE IT WHOLESALE RATHER THAN MERGING DIMENSIONS, AND MUST DROP IT WHEN THE FILTER
   * SIGNATURE CHANGES — that last one is the obligation no component can take over, because the
   * payload does not say which filters produced it. See the full note on <CategoryRail>.
   *
   * ⚠️ `facets.model` ONLY EXISTS ONCE A BRAND IS CHOSEN, which is also the only time this rail
   * renders a model grid, so the two appear together. It arrives because the explorer sends
   * `priorityCategory` (not `category`) once a brand is picked and `defaultDimensions()` reads
   * both — if that ever changes, tap four goes numberless first.
   */
  facets?: FacetCounts
  /** ⚠️ SET ONLY ON A SHOP'S STOREFRONT. The rail is derived from listings, so without it a shop's
   *  page offers brands the MARKETPLACE stocks and every tap returns nothing — the feed beside it
   *  is scoped and the rail would not be. */
  sellerId?: string
  onPickBrand: (slug: string) => void
  onPickModel: (model: string) => void
  /** Where a brand or model chip links (the explorer's `tileHref`). Absent = they stay toggle buttons. */
  hrefFor?: (param: FilterHrefParam | null) => string
}) {
  const { tr } = useLanguage()
  /**
   * ⛔ A CHIP IS A LINK WHEN THE PAGE CAN SAY WHERE IT GOES (owner, 2026-11-07: right-click "Open link in new tab", Cmd/Ctrl
   * and middle click on a brand or model). category-rail.tsx's `tile` rule: with `hrefFor` the chip is an <a href> to the
   * ladder it stands for (category, subcategory, brand, model); a plain primary click is prevented and applied in place
   * through the same handler the button called, any other click is the browser's. A link has no pressed state, so the
   * active chip says `aria-current`. draggable={false}: a mouse drag across the rail must not drag a URL out of it.
   */
  const chip = (props: { key: string; className: string; href: string | null; onSelect: () => void; data: Record<string, string>; pressed: boolean; iconSize?: false; children: React.ReactNode }) => {
    if (props.href == null) {
      return (
        <Button key={props.key} variant="bare" size="none" iconSize={props.iconSize} {...props.data} aria-pressed={props.pressed} onClick={props.onSelect} className={props.className}>
          {props.children}
        </Button>
      )
    }
    return (
      <Button key={props.key} asChild variant="bare" size="none" iconSize={props.iconSize} className={props.className}>
        <a href={props.href} rel={filterLinkRel(props.href)} draggable={false} {...props.data} aria-current={props.pressed ? 'true' : undefined} onClick={(e) => { if (!isPlainClick(e)) return; e.preventDefault(); props.onSelect() }}>
          {props.children}
        </a>
      </Button>
    )
  }
  const ladder = { category, subcategory }
  // Desktop ← / → arrows, same as the home rails (owner, 2026-07-22: "category brand reels
  // also need arrows like in home page"). The hook's ref IS the rail element, so it also
  // serves the auto-centre-the-active-brand effect below — one node, one ref.
  const [brands, setBrands] = useState<BrandItem[]>([])
  /**
   * ⛔ "HAVE WE ASKED YET" IS NOT "IS THE ANSWER EMPTY", AND CONFLATING THEM IS WHY THIS RAIL
   * POPPED IN. `brands.length === 0` was the whole render guard, so between a category tap and
   * /api/brands answering, the rail was ABSENT — then it appeared at full height and shoved
   * everything below it down the page. Owner, 2026-08-28: "revealing category subcateogory is
   * gittery … lets make sure everything is fetched beforehand with skeletons".
   * ⚠️ `true` INITIALLY, because the first fetch is already in flight by first paint; starting
   * `false` would show one frame of "no brands here" before the skeleton.
   */
  const [brandsLoading, setBrandsLoading] = useState(true)
  const { scrollerRef: railRef, canLeft, canRight, page, arrowTop } = useScrollArrows<HTMLDivElement>({ watch: brands.length })
  const [models, setModels] = useState<{ model: string; count: number }[]>([])
  const [modelsLoading, setModelsLoading] = useState(false)
  // Read through refs inside the fetch effects so validating the CURRENT pick
  // doesn't add it to the deps (which would refetch on every brand/model tap).
  const pick = useRef({ activeBrand, activeModel, onPickBrand, onPickModel })
  pick.current = { activeBrand, activeModel, onPickBrand, onPickModel }
  /**
   * ⛔ ONLY A PICK CARRIED FROM ONE SCOPE INTO ANOTHER IS HEALED — NEVER ONE THE ADDRESS NAMED (A01, 2026-12-15). Both healings below
   * ran on a cold link too, so `?brand=<one this rail does not list>` lost its filter a second after its results drew and showed
   * every phone instead. A link, Back or a reload keeps what it says, even when that is "no listings". The pick of the commit before
   * (null on the first) tells the two apart; a list cut at its limit proves nothing about a name it lacks.
   */
  const held = useRef<{ brand: string; model: string } | null>(null)

  // Slide the rail so the chosen brand sits at the left edge, models rolled out beside it.
  useEffect(() => {
    // Only scroll when OPENING a brand; on close/clear keep the scroll position.
    if (activeBrand === 'all') return
    const container = railRef.current
    const el = container?.querySelector(`[data-brand="${activeBrand}"]`) as HTMLElement | null
    if (!container || !el) return
    // Scroll ONLY this rail — NOT via el.scrollIntoView, which walks up and scrolls
    // every scrollable ancestor (incl. the document), shifting the whole results view
    // sideways and clipping the left edge. Move the container's own scrollLeft instead.
    const left = container.scrollLeft + (el.getBoundingClientRect().left - container.getBoundingClientRect().left)
    container.scrollTo({ left, behavior: scrollBehavior() })
  }, [activeBrand])

  useEffect(() => {
    let off = false
    /**
     * ⛔ CLEAR THE OLD SCOPE'S BRANDS, OR THE SKELETON NEVER RUNS ON THE CASE IT WAS BUILT FOR.
     * The guard below is `brandsLoading && brands.length === 0`, and this effect used to set only
     * the flag — so on the FIRST mount the list was empty and the skeleton showed, but on every
     * later category tap `brands` still held the previous scope's list, the guard was false, and
     * the rail kept rendering it. Measured on a throttled build: tapping Electronics → Vehicles
     * left Apple, Samsung and Zagg on screen for 750ms. A reviewer caught that the shipped
     * behaviour was unchanged for exactly the interaction the owner reported.
     * ⚠️ AND STALE IS WORSE THAN ABSENT HERE, which is why this is a clear rather than a swap:
     * those tiles are not merely old, they are wrong — Apple is not a Vehicles brand, and tapping
     * one filters the feed to nothing.
     */
    setBrands([])
    setBrandsLoading(true)
    const carried = held.current?.brand
    fetch(`/api/brands?category=${encodeURIComponent(category)}&subcategory=${encodeURIComponent(subcategory)}&limit=${BRANDS_ASKED}${sellerId ? `&seller=${encodeURIComponent(sellerId)}` : ''}`)
      .then((r) => r.json())
      .then((d) => {
        if (off) return
        const list: BrandItem[] = d.brands || []
        setBrands(list)
        // Hierarchy is category → subcategory → brand → model: a brand picked
        // under one scope may not exist in the next (Honda under Motorbike →
        // switch to Bicycle). Clear it instead of filtering the feed to zero.
        const { activeBrand: cur, onPickBrand: pb, onPickModel: pm } = pick.current
        if (cur !== 'all' && cur === carried && list.length < BRANDS_ASKED && !list.some((b) => b.slug === cur)) { pb('all'); pm('all') }
      })
      .catch(() => { if (!off) setBrands([]) })
      .finally(() => { if (!off) setBrandsLoading(false) })
    return () => { off = true }
    // ⚠️ `sellerId` IS A DEPENDENCY: without it the rail keeps a marketplace-wide brand list it
    // fetched before the shop was known, on the one page where that list is wrong.
  }, [category, subcategory, sellerId])

  useEffect(() => {
    if (activeBrand === 'all') { setModels([]); setModelsLoading(false); return }
    let off = false
    /**
     * ⛔ THE PREVIOUS BRAND'S MODELS ARE CLEARED, AND THE GRID KEEPS ITS HEIGHT ANYWAY. Emptying
     * this list is correct — showing Honda's models under Yamaha for a beat would be a lie — but
     * emptying it with nothing in its place collapsed the grid and then re-expanded it a moment
     * later, which is the second half of the jump the owner reported. `modelsLoading` puts
     * skeleton chips in the same shape while the answer is on its way.
     */
    setModels([])
    setModelsLoading(true)
    const carried = held.current?.model
    fetch(`/api/brands/${encodeURIComponent(activeBrand)}/models?category=${encodeURIComponent(category)}&subcategory=${encodeURIComponent(subcategory)}${sellerId ? `&seller=${encodeURIComponent(sellerId)}` : ''}`)
      .then((r) => r.json())
      .then((d) => {
        if (off) return
        const list: { model: string; count: number }[] = d.models || []
        setModels(list)
        // Same healing one level down: a model picked under one scope may not
        // exist for this (brand, category, subcategory) — drop the stale pick.
        const { activeModel: cur, onPickModel: pm } = pick.current
        if (cur !== 'all' && cur === carried && list.length < MODELS_ANSWERED && !list.some((m) => m.model === cur)) pm('all')
      })
      .catch(() => {})
      .finally(() => { if (!off) setModelsLoading(false) })
    return () => { off = true }
    // ⚠️ `sellerId` here too — the models list is as shop-scoped as the brands above it.
  }, [activeBrand, category, subcategory, sellerId])
  // After the two above, so each of them still reads the commit before.
  useEffect(() => { held.current = { brand: activeBrand, model: activeModel } })

  /**
   * ⛔ A SKELETON RAIL WHILE THE ANSWER IS IN FLIGHT, AND `null` ONLY ONCE THE ANSWER IS "NONE".
   * The single `brands.length === 0` guard meant both, so between a category tap and /api/brands
   * replying the rail was absent — and then appeared at full height, shoving the results below it
   * down the page under a thumb already moving. Owner, 2026-08-28: "lets make sure everything is
   * fetched beforehand with skeletons and lazyload so once user clicks ui is smooth".
   * ⚠️ SIX TILES AT THE REAL `tileCls` WIDTH, which is what makes this work at all: the placeholder
   * has to occupy the height and rhythm the real rail will, or it is just a different jump. Six is
   * roughly a phone's worth plus one, so the strip reads as scrollable before it has anything to
   * scroll.
   */
  // ⛔ NOT WHERE THE ANSWER IS ALREADY KNOWN TO BE NONE (2026-11-03). These are brand categories in the
  // taxonomy and /api/brands answers none for each, so the skeleton only ever appeared to vanish: every
  // result below it dropped 108px and came back, measured 0.27 of CLS on /?category=rentals at 1350x940 and
  // 0.16 on a phone. If one of them gains brands the rail arrives without a placeholder.
  if (brandsLoading && brands.length === 0 && NO_BRANDS_YET.has(category)) return null
  if (brandsLoading && brands.length === 0) {
    return (
      <div className="flex items-center gap-4 overflow-hidden py-1" aria-hidden="true">
        {Array.from({ length: 6 }, (_, i) => (
          <div key={i} className={cn(tileCls, 'pointer-events-none')}>
            <Skeleton className="h-11 w-11 rounded-xl" />
            {/* ⚠️ THE SAME `text-xs leading-tight min-h-[2lh]` BOX AS THE REAL LABEL — see nameCls
                for why the real one is pinned to two lines. Matching it here is what makes the
                skeleton exact rather than approximate, at any OS text size: the tile is the same
                height before and after the answer lands, so the rail does not move in EITHER
                direction. Two bars, the second shorter, so it reads as a wrapped name. */}
            <span className="label-2lh flex w-full flex-col items-center justify-start gap-[3px] pt-[2px] text-xs leading-tight">
              <Skeleton className="h-2.5 w-12 rounded-full" />
              <Skeleton className="h-2.5 w-8 rounded-full" />
            </span>
          </div>
        ))}
      </div>
    )
  }
  if (brands.length === 0) return null

  // The two rails' conditional counts. `brand` is present whenever the category has a brand rail;
  // `model` only once a brand is chosen, which is exactly when the model grid exists.
  //
  // ⚠️ BOTH GO THROUGH `railDimension`, AND ON THIS RAIL IT IS LOAD-BEARING RATHER THAN A NO-OP.
  // The tiles come from /api/brands — ONE round trip, refetched on every category/subcategory
  // change — while `facets` rides the feed response, which can lag it by seconds (semanticRank).
  // So after a category switch this component genuinely re-renders new brands against the PREVIOUS
  // category's `brand` dimension, whose keys are all misses, and a miss inside a present dimension
  // is a legitimate 0: every tile would read "0" over a full catalogue for that whole window.
  // Requiring one overlapping key turns that state back into "no numbers yet", which is what the
  // rail looked like before counts existed. Neither dimension is zero-seeded (their option lists
  // are data-driven), so nothing else here can tell a stale payload from a fresh one.
  const brandDim = railDimension(facets?.brand, brands.map((b) => b.slug))
  const modelDim = railDimension(facets?.model, models.map((m) => m.model))

  /**
   * The /api/brands directory count for a model chip, used ONLY by a caller that knows nothing
   * about facets.
   *
   * ⚠️ THE CONDITION IS "THE PROP WAS NEVER PASSED", NOT "THIS DIMENSION IS MISSING", AND THE
   * DIFFERENCE IS THE WHOLE POINT. Falling back whenever `modelDim` is absent puts an
   * UNCONDITIONAL number (scoped only by category+subcategory) in the same type, on the same row,
   * as the conditional ones — and the state that makes that indefensible is a brand filtered to
   * zero: `facets.model` comes back empty, is indistinguishable from a stale payload, gets
   * suppressed, and every chip would then advertise "Vision 30" over zero results while the "All"
   * chip beside it showed nothing. Keying on `facets === undefined` instead means exactly one
   * thing: this call site predates counts, so give it the rail it had. The moment a caller passes
   * anything — even `{}` — this rail speaks only in conditional counts or in silence.
   *
   * It exists at all so that wiring the explorer can be a SEPARATE commit from this one without a
   * window where the model chips silently lose the numbers they have had all along.
   */
  const legacyModelCount = (m: { count: number }) => (facets === undefined ? m.count : undefined)

  // Most-used first (by listing count). Full-width swipeable rail like the category row
  // (user decision 2026-07-06): every brand rides the horizontal scroll — no More dropdown.
  //
  // ⚠️ THE ORDER STAYS ON THE `/api/brands` DIRECTORY COUNT EVEN THOUGH THE NUMBER SHOWN IS THE
  // CONDITIONAL ONE, AND THAT IS A DELIBERATE, MEASURED TRADE. Ranking on the facet counts would
  // re-sort this strip every time the FEED response lands — and the feed response can lag the
  // brand list by seconds, because /api/listings awaits `semanticRank`, which is allowed up to
  // 2.5s on a Vertex call (src/app/api/listings/route.ts), while /api/brands answers in one round
  // trip. So the rail would paint in one order, sit still long enough to be reached for, and then
  // re-order under the finger: the exact failure a ranked rail must not have. The directory order
  // instead arrives with the tiles themselves, in one moment, and never moves afterwards — the
  // brand and model count bases both RELEASE brand+model, so even tapping a brand or a model does
  // not change these numbers.
  // The visible cost, stated rather than discovered: the numbers are then not monotonic down the
  // rail — under `?condition=new` a Honda showing 1 can sit ahead of a Yamaha showing 12, and on a
  // phone (about four tiles in view) the first screenful can read all zeros with the stocked brand
  // off to the right. That is the sharpest form of this trade and it is still the right one,
  // because NOTHING IS HIDDEN: every brand rides the same swipe the rail already invites, so the
  // answer is one gesture away and it never moves while being reached for. Contrast the model grid
  // below, which CUTS at seven — a cut is where an order stops being presentation and starts
  // deciding what exists, which is why that one ranks on the number it shows and this one does not.
  /**
   * ⛔ A BRAND OR MODEL WITH NOTHING IN VIEW IS NOT DRAWN (owner, 2026-09-25: "show only available
   * filter options"). /api/brands lists what the category/subcategory carries and ignores every other
   * filter, so under Used, a price band, a district or Good price the tiles stayed while the live
   * count behind them was 0 — measured that day: 40 of 40 Electronics brands under District 1, 33 of
   * 40 under Good price. `facets.brand` / `facets.model` are counted with those filters applied, so
   * an honest 0 there hides the tile; the active brand and model always stay. No count (a payload
   * about another rail, or none yet) means no evidence, and everything stays (offeredKeys).
   */
  const keptBrands = new Set(offeredKeys(brandDim, brands.map((b) => b.slug), activeBrand))
  const sortedBrands = [...brands].filter((b) => keptBrands.has(b.slug)).sort((a, b) => b.count - a.count)
  // Every brand in the list is empty under the current filters: no rail, like a category with none.
  if (sortedBrands.length === 0) return null

  /**
   * ⚠️ THE MODEL GRID RANKS ON THE NUMBER IT SHOWS, AND THE BRAND RAIL DOES NOT. That is not an
   * inconsistency, it is the rule: A RAIL THAT CUTS MUST CUT ON THE NUMBER IT DISPLAYS.
   *
   * Every brand rides the horizontal scroll — no "More", nothing hidden (user decision
   * 2026-07-06) — so ordering the tiles by the stable directory count costs a reader nothing and
   * buys a strip that never moves. The model grid is the opposite shape: 3×3, seven visible and
   * the rest folded into "+N". Cutting THAT on the directory count while showing conditional ones
   * hides options for a reason the numbers contradict — a reviewer's case, verified against this
   * code: Vehicles → Honda → condition=new, where the only in-stock model sits at directory rank
   * 9. The grid would read "All 3 / Vision 0 / Wave 0 / …" with the one tappable option buried in
   * More, and the brand would read as empty when it is not.
   *
   * The cost is the one the brand tiles refuse: this grid can re-order once, when the feed answers
   * after the models fetch. Accepted here and not there because the grid has only just rolled out
   * from a tap, everything in it stays reachable through "More", the ACTIVE model is promoted out
   * of the overflow whatever it ranks (see `visibleModels`), and the alternative is hiding the
   * answer. It falls back to the directory count per model, so an unwired caller keeps today's
   * exact order.
   *
   * ⚠️ THE DIRECTORY COUNT IS ALSO THE TIE-BREAK, AND WITHOUT IT THE ZEROES WOULD SCRAMBLE. Under
   * a narrow filter most models rank 0, and `Array.prototype.sort` is stable — so every tie would
   * simply keep the order /api/brands returned, which is its DEMAND ranking (views + 5×contacts,
   * see the models route), not size. Losing the size ordering inside "+N" is a real regression
   * against what this grid does today, and one extra comparison closes it: rank first, size
   * second, and the demand order still breaks the remaining ties underneath.
   */
  const modelRank = (m: { model: string; count: number }) => optionCount(modelDim, m.model) ?? m.count
  const keptModels = new Set(offeredKeys(modelDim, models.map((m) => m.model), activeModel))
  const sortedModels = models.filter((m) => keptModels.has(m.model)).sort((a, b) => modelRank(b) - modelRank(a) || b.count - a.count)
  // 3×3 grid (9 cells): "All" + up to 8 models fills it exactly, so only collapse into
  // a "More" cell when there are MORE than 8 — at ≤8 show them all.
  const modelsNeedMore = sortedModels.length > 8
  const visibleModels = modelsNeedMore ? sortedModels.filter((m, i) => i < 7 || m.model === activeModel) : sortedModels
  const overflowModels = modelsNeedMore ? sortedModels.filter((m, i) => i >= 7 && m.model !== activeModel) : []

  // ⚠️ w-full + break-words — same containment as category-rail. The span is a flex item
  // under `items-center`, so without w-full its width is fit-content and a long brand name
  // ("Mercedes-Benz", or anything once OS text scaling is on) spills outside the fixed
  // 4.75rem tile instead of wrapping into the line-clamp. break-words covers a single
  // unbreakable wordmark that is wider than the tile on its own.
  /**
   * ⛔ `min-h-[2lh]` IS THE ONLY ZERO-SHIFT ANSWER, AND TWO REVIEW ROUNDS GOT THERE. The label is
   * `line-clamp-2`, so a tile is one line tall or two depending on the NAME — and a flex row takes
   * its height from the tallest tile. That makes the rail's height a function of data the skeleton
   * does not have yet, so no fixed skeleton height can be right: reserve one line and the rail
   * GROWS when "Mercedes-Benz" wraps; reserve two and it COLLAPSES on a category whose brands all
   * fit one line. Both are CLS. Pinning the REAL label to two lines removes the variable: every
   * tile is the same height whatever the catalogue holds, and the skeleton can match it exactly.
   * ⚠️ `.label-2lh`, NOT `min-h-[30px]`. A reviewer measured the px version at 175% text scaling:
   * two lines become 52.5px and the rail grew 22.5px anyway. The class reserves 1.875rem — two
   * `text-xs leading-tight` line boxes — so it scales with the reader's text size the same way the
   * label does. It lives in globals.css rather than inline because getting there took a `2lh`
   * version that Safari 16.0–16.3 silently drops and a px fallback the minifier silently removed;
   * that whole story is in the CSS, and it is why this is not an arbitrary utility.
   * ⚠️ THE COST IS ONE LINE OF SPACE UNDER A SHORT NAME, and it is paid on purpose — it also
   * squares the tiles up, which is what a rail of mixed-length wordmarks wanted anyway.
   */
  const nameCls = (active: boolean) =>
    cn('line-clamp-2 label-2lh w-full break-words text-xs font-bold leading-tight transition-colors', active ? 'text-foreground' : 'text-body group-hover:text-foreground')
  // The model chips: the plate's flat pill on the grey well, the pick a white segment with an ink label (ui/chip-style WELL_* —
  // owner, 2026-11-17: "Grey everywhere"; it was a raised white card with a blue label on the brand tint).
  const modelChip = (active: boolean) =>
    cn('w-full shrink-0 whitespace-nowrap rounded-full px-2.5 py-1 text-left text-sm font-semibold transition-colors cursor-pointer', active ? WELL_PICK : WELL_ITEM)

  return (
    // `relative` anchors the arrows, which sit OUTSIDE the scroller's edges (-left-8).
    <div className="relative">
    <div
      ref={railRef}
      // overscroll-x-contain: a sideways flick that hits either end must not CHAIN out to an
      // ancestor scroller / the iOS WebView's swipe-back. It does not (and cannot) stop a swipe
      // that STARTS in the system edge gutter — see the note on RAIL_SCROLLER in shelf.tsx.
      // ⛔ NO EDGE-FADE MASK HERE. `railEdgeMask` used to spread a linear-gradient mask onto this
      // scroller so the tile at the cut edge dissolved instead of being sliced. Owner removed it
      // 2026-08-26: *"remove these effects on sides of category model rails the cloudy effect"*.
      // ⚠️ The trade is deliberate and known: the tile at the edge now HARD-CLIPS. Do not
      // reintroduce a mask (or a painted gradient overlay — the flat canon bans new fills) as a
      // "fix" for that clipping; it is the requested appearance.
      /* role+label, same reason as category-rail: an overflow-x div is an unnamed scrollable
         region, so a screen-reader user lands in a run of buttons with nothing naming it. */
      role="group"
      aria-label={tr('Brands', 'Thương hiệu')}
      className="flex items-center gap-4 overflow-x-auto overscroll-x-contain scrollbar-none snap-x py-1"
    >
      {sortedBrands.map((b) => {
        const isActive = activeBrand === b.slug
        return (
          <Fragment key={b.slug}>
            {/* whitespace-normal: the base is whitespace-nowrap and white-space INHERITS,
                which would turn the line-clamp-2 brand name into one unwrappable line. */}
            {chip({
              key: b.slug,
              // ⚠️ iconSize={false} is REQUIRED. ui/button's base carries `[:where(&)_svg]:size-4`,
              // which out-specificities the BrandLogo svg's width/height ATTRIBUTES (presentational
              // attrs = specificity 0) and silently shrank the mark to 16px — the CategoryIcon dodged
              // it only because it sets h-11/w-11 CLASSES. Turning the rule off lets `size={48}` land.
              iconSize: false,
              data: { 'data-brand': b.slug },
              pressed: isActive,
              // The active brand links where a tap on it goes: the same aisle with no brand.
              href: hrefFor ? hrefFor(isActive ? ladder : { ...ladder, brand: b.slug }) : null,
              onSelect: () => { onPickBrand(isActive ? 'all' : b.slug); onPickModel('all') },
              className: cn(tileCls, 'whitespace-normal'),
              children: (
              <>
              {/* Logo sits in the same h-11 box as the category icon, but at 48px (not 44) so a
                  brand MARK — which carries less internal ink than a full-bleed line icon, and is
                  short on wordmark brands (Samsung) — reads as visually the SAME size as the
                  category glyphs beside it. The 4px overflow is centered in the (un-clipped) box. */}
              {/* The picked brand's disc: the selected grey behind the logo, as the category tile's (owner, 2026-11-17: "Grey
                  everywhere" — the blue logo and label it replaces were the only cue), the name stepping body → ink with it. */}
              <span className={cn('flex h-11 w-full items-center justify-center rounded-2xl transition-colors duration-200', isActive && 'bg-line-strong')}>
                <BrandLogo
                  name={b.name}
                  iconPath={b.iconPath}
                  size={48}
                  flat
                  className={cn('transition-transform duration-200 group-hover:scale-110', isActive ? '!text-foreground' : '!text-body group-hover:!text-foreground')}
                />
              </span>
              {/* ⛔ NO COUNT UNDER THE BRAND NAME (owner, 2026-08-12: "remove counters under
                  categories and brands"). The paragraphs that stood here argued the cost of one:
                  the tiles arrive from /api/brands in one round trip while the counts ride the
                  feed response, so with a text query active the strip could grow a text line a
                  beat AFTER the rail appeared and push the grid down. That whole class of shift
                  is gone with the line. The category rail lost the same second line for the same
                  instruction; the two rails are meant to read identically.
                  ⚠️ THE MODEL CHIPS BELOW KEEP THEIR INLINE COUNTS, including their `b.count`
                  fallback — see their own note. The instruction is about the figure UNDER a tile
                  name, and a chip's count reads as part of the chip. */}
              <span className={nameCls(isActive)}>{b.name}</span>
              </>
              ),
            })}

            {/* Models roll out to the right of the active brand */}
            {/*
              ⛔ THE GRID HOLDS ITS SHAPE WHILE THE MODELS ARE FETCHED. Picking a brand cleared
              `models` and only refilled it a round trip later — correct (showing Honda's models
              under Yamaha would be a lie) but visibly wrong: the 3x3 grid vanished and re-expanded,
              which is the second half of the jitter the owner reported. Nine chips in the same
              grid, at the same radius and gaps, so the row's width and height are already what the
              answer will need.
              ⚠️ IT IS THE SAME GRID ELEMENT, not a separate loading block beside it — a different
              wrapper would reserve a different width and simply move the jump one step later.
            */}
            {isActive && modelsLoading && models.length === 0 && (
              <div className="flex shrink-0 items-stretch gap-2" aria-hidden="true">
                <span className="my-1 w-px shrink-0 self-stretch bg-border" />
                {/* Match the real model grid's BOX HEIGHT and CHIP height so the skeleton→models swap
                    doesn't jump vertically: same min-h/row-template/content-center box, h-7 (28px) chips
                    (the real chip height, not h-6). ⚠️ WIDTH can't be matched — the skeleton draws 9 cells
                    (3 columns); a brand that loads with ≤2 models collapses to 1 column, so sparse brands
                    still shift horizontally on load. The box HEIGHT — the owner's complaint — does not. */}
                <div className="grid min-h-[6.25rem] grid-flow-col auto-cols-max content-center gap-x-1.5 gap-y-0.5 rounded-2xl bg-muted p-1.5 [grid-template-rows:repeat(3,min-content)]">
                  {Array.from({ length: 9 }, (_, i) => (
                    // The placeholder base is the selected grey here: the skeleton's own #efefef on the well's #f3f3f3 is ~1.03:1 (gate, 2026-11-17).
                    <Skeleton key={i} className="h-7 w-20 rounded-full [--skeleton:var(--line-strong)]" />
                  ))}
                </div>
              </div>
            )}
            {/*
              ⚠️ THE CASCADE REPLACES THE GRID ONLY WHEN BOTH ARE TRUE: the caller passed
              `onPickLine` (so `?line=` is actually plumbed) AND this brand has a real hierarchy.
              Either missing and the flat grid below renders exactly as it always did — which is
              what keeps every other caller of this rail working untouched.
            */}
            {isActive && models.length > 0 && onPickLine && hasCascade(b.slug, models) && (
              <ModelCascade
                brandSlug={b.slug}
                rows={models}
                activeLine={activeLine}
                activeModel={activeModel}
                onPick={onPickLine}
                hrefFor={hrefFor ? (p) => hrefFor({ ...ladder, brand: b.slug, ...p }) : undefined}
              />
            )}
            {isActive && models.length > 0 && !(onPickLine && hasCascade(b.slug, models)) && (
              <div className="flex shrink-0 items-stretch gap-2 animate-in fade-in slide-in-from-left-2 duration-200">
                <span className="my-1 w-px shrink-0 self-stretch bg-border" />
                {/* ⛔ A CONSTANT-HEIGHT 3-ROW BOX (owner, 2026-10-16 — same fix as the subcategory plate).
                    `grid-rows-3` is `repeat(3,minmax(0,1fr))`, which in this auto-height flex child collapsed
                    to content: a 1–2-model brand drew a ~2-row box and an 8-model brand a 3-row one, so the
                    rail re-centred on every brand→brand tap. `[grid-template-rows:repeat(3,min-content)]` +
                    `min-h-[6.25rem]` (3×28 + 2×2 + p-1.5 ≈ 100px) + `content-center` reserve a stable 3-row
                    height and centre the chips, so every brand's model box is the same size; `items-stretch`
                    + the self-stretch divider match the plate. (column-fill: All first, 7 most-used, More last.) */}
                <div role="group" aria-label={tr('Models', 'Mẫu')} className={cn('grid min-h-[6.25rem] grid-flow-col auto-cols-max content-center gap-x-1.5 gap-y-0.5 rounded-2xl p-1.5 [grid-template-rows:repeat(3,min-content)]', WELL)}>
                  {/* justify-start: the base CENTRES, these chips are full-width text-left rows.
                      gap-0 for the same reason as the model chips below — the count's spacing is
                      its own ml-auto, and the base gap-2 would fight it.
                      "All" = the model rail released with the brand still applied, so it is the
                      chosen brand's total under the current filters — legitimately larger than
                      the model chips sum to, since a listing with no `model` set comes back when
                      the rail is cleared. Never rendered as a sum of what is on screen. */}
                  {chip({
                    key: 'model-all',
                    data: {},
                    pressed: activeModel === 'all',
                    href: hrefFor ? hrefFor({ ...ladder, brand: activeBrand }) : null,
                    onSelect: () => onPickModel('all'),
                    className: cn(modelChip(activeModel === 'all'), 'justify-start gap-0'),
                    children: (
                      <>
                        {tr('All', 'Tất cả')}
                        {/* ml-auto right-aligns the count to the chip's edge, so the model grid's counts line
                            up in a column — matching the subcategory plate and this rail's own "More" overflow. */}
                        <CountChip count={modelDim?.all} className="ml-auto pl-2" />
                      </>
                    ),
                  })}
                  {visibleModels.map((m) => {
                    const mActive = activeModel === m.model
                    // gap-0 too: the count is pushed right with ml-auto; the base gap-2 would fight it.
                    // ⚠️ The first-run tour anchors its guided drill-down on `data-model` and waits for a
                    // real click; an attribute survives translation where the label would not.
                    return chip({
                      key: m.model,
                      data: { 'data-model': m.model },
                      pressed: mActive,
                      href: hrefFor ? hrefFor(mActive ? { ...ladder, brand: activeBrand } : { ...ladder, brand: activeBrand, model: m.model }) : null,
                      onSelect: () => onPickModel(mActive ? 'all' : m.model),
                      className: cn(modelChip(mActive), 'justify-start gap-0'),
                      children: (
                      <>
                        {m.model}
                        {/* ⚠️ NO `?? m.count` FALLBACK, AND REMOVING IT WAS A CORRECTION. The first
                            version fell back to the /api/brands directory figure whenever the
                            conditional one was unavailable, on the reasoning that keeping today's
                            number is the gentlest degrade. Two reviewers showed where that lands:
                            filter a brand down to nothing and `facets.model` arrives empty, which
                            `railDimension` cannot distinguish from a stale payload, so it is
                            suppressed — and every chip would then advertise the UNFILTERED count
                            ("Vision 30" over zero results) while the "All" chip beside it, which
                            has no fallback, showed nothing. Two number semantics, identical
                            styling, one screen. One rail, one question: this chip carries the
                            conditional count or no count at all. `optionCount` already returns 0
                            rather than undefined for a real miss, so a genuine dead end still
                            reads "0". The one exception is a caller that has not been wired for
                            counts at all — see `legacyModelCount`. */}
                        <CountChip count={optionCount(modelDim, m.model) ?? legacyModelCount(m)} className="ml-auto pl-2" />
                      </>
                      ),
                    })
                  })}
                  {overflowModels.length > 0 && (
                    <MoreOverflow count={overflowModels.length}>
                      {overflowModels.map((m) => {
                        const mActive = activeModel === m.model
                        return (
                          // All four base-colliding classes ride the BUTTON: w-full (the base is
                          // inline-flex), justify-between (the base CENTRES), gap-3 (the base gap-2)
                          // and font-semibold (the base font-medium would inherit into the spans).
                          // A link on the desktop menu, the plain row in the phone sheet (DropdownMenuLinkItem); without
                          // `hrefFor` the button row MoreOverflow renders AS a menu item, as before.
                          hrefFor ? (
                            <DropdownMenuLinkItem
                              key={m.model}
                              data={{ 'data-model': m.model }}
                              href={hrefFor(mActive ? { ...ladder, brand: activeBrand } : { ...ladder, brand: activeBrand, model: m.model })}
                              onSelect={() => onPickModel(mActive ? 'all' : m.model)}
                              pressed={mActive}
                              className={cn('w-full justify-between gap-3 rounded-lg px-2.5 py-1.5 text-left text-sm font-semibold transition-colors active:scale-100', mActive ? cn(WELL_PICK, WELL_SHEET_PICK) : WELL_MENU_ITEM)}
                            >
                              <span className="truncate">{m.model}</span>
                              <CountChip count={optionCount(modelDim, m.model) ?? legacyModelCount(m)} className="shrink-0" />
                            </DropdownMenuLinkItem>
                          ) : chip({
                            key: m.model,
                            data: { 'data-model': m.model },
                            pressed: mActive,
                            href: null,
                            onSelect: () => onPickModel(mActive ? 'all' : m.model),
                            className: cn('w-full justify-between gap-3 rounded-lg px-2.5 py-1.5 text-left text-sm font-semibold transition-colors active:scale-100', mActive ? cn(WELL_PICK, WELL_SHEET_PICK) : WELL_MENU_ITEM),
                            children: (
                              <>
                                <span className="truncate">{m.model}</span>
                                <CountChip count={optionCount(modelDim, m.model) ?? legacyModelCount(m)} className="shrink-0" />
                              </>
                            ),
                          })
                        )
                      })}
                    </MoreOverflow>
                  )}
                </div>
              </div>
            )}
          </Fragment>
        )
      })}
    </div>
      <ScrollArrows canLeft={canLeft} canRight={canRight} page={page} arrowTop={arrowTop} tight />
      {/* The phone swipe affordance — the brand strip (with a model box extending it far right) overflows
          at every phone width, but <ScrollArrows> is pc-only (≥1024px + fine pointer). Same control the
          category rail carries (owner: "a pleasant arrow here on the right to indicate users can swipe");
          shows only while `canRight`, scrolls by the desktop arrows' own step. */}
      {canRight && (
        <IconButton
          size="sm"
          onClick={() => page(1)}
          // ⚠️ NOT "More" — this rail ALSO has a MoreOverflow whose button is tr('More','Thêm'); two
          // same-named buttons are ambiguous to a screen-reader / voice-control user. This one scrolls.
          aria-label={tr('Scroll right', 'Cuộn sang phải')}
          className="material absolute right-0 top-1/2 z-10 -translate-y-1/2 bg-card/70 text-body shadow-sm ring-1 ring-border/60 backdrop-blur-sm pc:hidden"
        >
          <ChevronRight className="h-5 w-5" strokeWidth={STROKE_UI} />
        </IconButton>
      )}
    </div>
  )
}
