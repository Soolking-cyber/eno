'use client'

import { Fragment, startTransition, useEffect, useRef, useState, type CSSProperties, type MouseEvent } from 'react'
import Link from 'next/link'
import { useLanguage } from '@/context/language-context'
import { Bilingual } from './bilingual'
import { detectContentLang } from '@/lib/detect-lang'
import { CategoryIcon } from './category-icons'
import { ArrowRight, ChevronRight, Plus, UserRound } from '@/components/ui/icons'
import { CategoryTileGlyph } from './category-art'
import { CountChip, offeredCategories, offeredIntents, offeredSubcategories, subcategoryCountFor } from './count-chip'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { STROKE_UI } from '@/lib/icon-tokens'
import { categoryEntryLabel } from '@/lib/category-entry-label'
import { useScrollArrows, ScrollArrows } from '@/hooks/use-scroll-arrows'
import { cn } from '@/lib/utils'
import { WELL, WELL_ITEM, WELL_PICK } from '@/components/ui/chip-style'
import { TEACHER_DOOR_CATEGORIES } from '@/lib/teachers/constants'
import { teacherJoinUrl } from '@/lib/teachers/host'
import { localizedHref } from '@/lib/lang-pinned'
import type { FilterHrefParam } from '@/lib/explorer-url'
import { filterLinkRel } from '@/lib/filter-link-rel'
import { keepTeacherJoinInApp } from '@/components/teachers/teacher-join-click'
import type { SerializedCategory } from '@/lib/types'
// Type only — erased at compile time, so the client bundle never reaches for the module's
// Prisma/`server-only` chain. It is imported rather than restated so the rail's prop and the
// payload the route ships are literally the same type.
import type { FacetCounts } from '@/lib/facet-counts'
import { scrollBehavior } from '@/lib/reduced-motion'

/**
 * A TILE LABEL, WHICH IS `Tr` PLUS ONE SUBSTITUTION: ASCII hyphens become NON-BREAKING ones.
 *
 * ⚠️ A HYPHEN IS A LINE-BREAK OPPORTUNITY, AND IN A 4.75rem COLUMN IT IS USUALLY THE WRONG ONE.
 * Owner, 2026-08-17, on the "Vietnam e-Visa" tile: "move e below vietnam on top and e-Visa below".
 * It broke as "Vietnam e-" / "Visa", because the browser takes the LAST opportunity that fits and
 * the hyphen sits further along the line than the space. U+2011 is not an opportunity at all, so
 * the space becomes the only place to wrap — the reading the owner asked for, and the right one for
 * any hyphenated label rather than for this one string.
 *
 * ⛔ THE SUBSTITUTION HAPPENS AFTER TRANSLATION, NOT BEFORE, AND THE ORDER IS THE WHOLE POINT.
 * `Tr` looks the string up in the machine-translation dictionary BY ITS TEXT. Feeding it a label
 * that already contains U+2011 would miss every prewarmed entry, so every hyphenated category name
 * would silently lose its translation in the nine languages that are not en/vi — trading a wrap
 * nobody dies from for a content regression. Translate first, then adjust the glyph.
 *
 * ⚠️ THE TAXONOMY KEEPS A PLAIN ASCII HYPHEN. The data still matches what anyone would type or
 * search for, and a U+2011 — invisible in a diff, easy to "correct" back — never has to survive in
 * a source file someone edits. This is presentation, so it lives at the render site.
 *
 * ⚠️ IT DOES NOT TOUCH `break-words` on the label, which stays for the case it was added for: a
 * single token longer than the tile. The two coexist. Wrapping each word in `whitespace-nowrap`
 * would have been the obvious alternative and it suppresses that fallback entirely.
 *
 * The `lang` wrapper mirrors `Tr` (WCAG 3.1.2) — an untranslated Vietnamese label on an English
 * page still gets voiced correctly.
 *
 * ⛔ BOTH NAMES, THROUGH tr(en, vi) — as <Bilingual> renders them (./bilingual.tsx). This took ONE
 * string, `lang === 'vi' ? nameVi : name`, and ran the Vietnamese through useTr, whose dictionary is
 * keyed by ENGLISH: so "Cho thuê" and "Sách" were posted to /api/translate on every vi home view, to
 * come back unchanged (2026-09-29). The row's own Vietnamese is the answer for a Vietnamese reader;
 * the other nine languages still get the cached translation of the English.
 */
function TileLabel({ en, vi }: { en: string; vi?: string | null }) {
  const { lang, tr } = useLanguage()
  const out = tr(en, vi || en).replace(/-/g, '\u2011')
  const cl = detectContentLang(out)
  return cl && cl !== lang ? <span lang={cl}>{out}</span> : <>{out}</>
}

/**
 * THE PHONE ROW'S SWIPE CUE IS A CLIPPED TILE (batch 72 review, codex + opus, 2026-11-12). Below 640px the tiles are a
 * fixed 84px and the More arrow is hidden, so the only cue that more categories exist is a tile cut by the scroller's
 * right edge. With no gap that fails where the scroller (100vw − 24px) is a multiple of 84: at 360px it is 336px,
 * exactly four whole tiles, and at 440px the fifth shows 80 of its 84px. A 4px gap moves the cut there but loses it at
 * 375 (the edge lands in a gap). No ONE width+gap cuts a tile at every common phone width (searched 76-92px × 0-12px
 * gaps × gutter/bleed), so the gap is set by range — three EXCLUSIVE ranges, never two at once, so no cascade decides:
 *   < 372px → 4px gap (360: 72 of the 4th tile shows, 12 cut; 320: 32 shown)
 *   372-431px → no gap — the measured A/B layout (375: 15px of the 5th; 390: 30; 393: 33; 412: 52; 414: 54; 430: 70)
 *   432-639px → 4px gap (440: 64 shown, 20 cut)
 * ⛔ NOT AN EDGE FADE: the owner removed the fade from THIS rail on 2026-08-26 ("remove these effects on sides of category
 *   model rails the cloudy effect" — the note on the scroller below). The edge hard-clips; the clip IS the cue.
 * ⛔ …EXCEPT THE HOME PAGE'S PILL ROW (`pills`), WHOSE CUE IS THE MORE DISC (owner-approved build 8, 2026-11-15; PILL_ROW).
 */
const PHONE_GAP = 'max-[23.25rem]:gap-x-1 min-[23.25rem]:max-[27rem]:gap-x-0 min-[27rem]:max-sm:gap-x-1'

/**
 * ⛔ THE HOME'S PILL ROW IS ONE FLEX LINE (owner, 2026-11-15: "the pills stick together on wider phones weird experience").
 * It reverses build 8's pages of whole pills, which bunched the pills between pages mid-swipe; the More disc stays.
 * Below 640px the pills sit 8px apart (`gap-x-2`) in a 52px row, from the 12px text edge to 8px before the disc
 * (`mr-15` = the 12px edge + the 40px disc + 8). The row scrolls freely, and its edge hard-clips (no fade: note above).
 */
const PILL_ROW = 'max-sm:flex max-sm:h-13 max-sm:overflow-y-hidden max-sm:py-1.5 max-sm:pl-3 max-sm:mr-15'

/**
 * Does the scroller's VISIBLE right edge, where the row is now, cut a child — a tile, or the subcategory box — with at
 * least 12px of it shown and 12px hidden? Judged where the person is looking (review round 5): after a swipe, or after a
 * picked category slid to the left edge with its box beside it, the edge can land between tiles even at a width
 * PHONE_GAP covers at rest. `null` when there is no layout to read (every child 0px wide): the caller keeps what it had.
 * Where it reads false — those positions, and widths PHONE_GAP does not cover (round 4: 280, 464, 552px) — the phone
 * row's More arrow comes back. (Not asked on the home's pill row: there the disc is always the cue — PILL_ROW.)
 */
export function edgeClipsChild(el: HTMLElement): boolean | null {
  const edge = el.clientWidth
  const box = el.getBoundingClientRect()
  let laidOut = false
  for (const child of Array.from(el.children)) {
    const r = child.getBoundingClientRect()
    if (r.width <= 0) continue
    laidOut = true
    const left = r.left - box.left - el.clientLeft
    if (left < edge && left + r.width > edge) {
      const shown = edge - left
      return shown >= 12 && r.width - shown >= 12
    }
  }
  return laidOut && edge > 0 ? false : null
}

// Line 1 of the search header. Large, flat category tiles (icon + name + live count, on the
// canvas — no background fill, matching the home grid) in one horizontally
// scrollable line. Tapping a category rolls its subcategories OUT to the right
// (pushing the categories after it further along); tapping it again collapses.
//
// The counts answer "how many results if I tap this, GIVEN everything else I have already
// chosen" — they are conditional, not global (src/lib/facet-counts.ts). Every one of them is
// optional: with no `facets` prop this renders exactly the countless strip it was before.
export function CategoryRail({
  categories: allCategories,
  activeCategory,
  activeSubcategory,
  subcategoryCounts,
  facets,
  countsPending = false,
  onCategory,
  onSubcategory,
  intents: allIntents,
  activeType,
  onIntent,
  shortcuts,
  onShortcut,
  hrefFor,
  teacherProfile = false,
  teacherDraft = false,
  noTeacherDoor = false,
  pills = false,
  oneRow = false,
}: {
  categories: SerializedCategory[]
  activeCategory: string
  activeSubcategory: string
  subcategoryCounts: Record<string, number>
  /**
   * ⚠️ IS A NUMBER ON ITS WAY? Passed straight to every `CountChip` below so a chip whose count has
   * not landed reserves the width instead of rendering bare and growing when it does — the reflow
   * the owner reported as "revealing category subcateogory is gittery". The rail cannot work this
   * out for itself: an absent dimension looks identical whether the feed is mid-flight or the
   * payload simply has nothing to say, and only the explorer holds the query's fetching state.
   */
  countsPending?: boolean
  /**
   * Live chip counts from the feed response's `facets` key (src/lib/facet-counts.ts). Omit — or
   * pass `{}` — and the rail renders exactly as it did before counts existed.
   *
   * ⚠️ AN ABSENT DIMENSION IS "NOT COMPUTED", NEVER ZERO. `facets` is `{}` on a load-more page
   * (`offset > 0`), with `?facets=0`, and when the whole computation is shed under load or fails
   * — all three are all-or-nothing, whole-payload states (`return {}` in computeFacetCounts), not
   * per-dimension ones. Every count below flows through `optionCount`, which returns `undefined`
   * for a missing DIMENSION and `0` for a missing KEY inside a present one.
   *
   * ⚠️ THE CALLER MUST NOT OVERWRITE A COMPUTED PAYLOAD WITH AN EMPTY ONE. Keep the last
   * response that CARRIED facets (`if (Object.keys(d.facets ?? {}).length) setFacets(d.facets)`).
   * That is safe rather than stale because filters only ever change on a page-1 request, and
   * page 1 always computes facets — the only `offset > 0` fetch is load-more, which changes no
   * filter. Clobbering instead would blank every number the moment someone scrolls.
   *
   * ⚠️ REPLACE THE OBJECT WHOLESALE; NEVER MERGE IT DIMENSION BY DIMENSION. Which dimensions a
   * payload carries is a statement about the current filters (no `brand` outside a brand
   * category, no `model` before a brand is picked). Merging would keep a dimension the new
   * filters say should not exist and hand this rail a confident answer to a question nobody asked.
   *
   * ⚠️ AND DROP IT WHEN THE FILTERS CHANGE — THIS IS THE ONE OBLIGATION THE COMPONENT CANNOT TAKE
   * OVER. The payload carries no record of the filters that produced it, and this rail sees only
   * the category axes, so it cannot tell "counted under your current condition + price + district"
   * from "counted under the previous ones". The owner of the filters can: listings-explorer
   * already computes a `filterSig` and resets paging from it, and clearing `facets` on that same
   * signature change is the whole fix. `railDimension` below catches the gross case (a payload
   * keyed by another category's slugs) so a missed invalidation degrades to no numbers rather
   * than to wrong ones — but it cannot catch a scope change that keeps some of the same keys.
   */
  facets?: FacetCounts
  onCategory: (slug: string) => void
  onSubcategory: (slug: string) => void
  // Intent shortcuts (Free / Wanted) — appended after the categories so the results
  // rail matches the home grid, which shows these tiles alongside the categories.
  // They filter the listingType axis (not the category), highlighting when active.
  /**
   * eno's OWN products, pinned immediately after "All".
   *
   * ⚠️ THIS SLOT EXISTS SO THE RAIL CAN REPLACE THE TILE GRID WITHOUT SILENTLY DELETING A
   * MERCHANDISING BET. The grid pinned two tiles ahead of the demand order after a measurement
   * on 2026-07-28: `/` took 570 page views in a week and `/vietnam-evisa` took ZERO — they were
   * never unreachable, just unnamed. The grid's own comment warned that swapping it for this
   * rail "would have deleted the bet silently", which is exactly what a rail with no such slot
   * would have done. Position is preserved: ahead of the categories, not appended at the tail.
   */
  // ⚠️ `art` is the optional 3D tile artwork, supplied only by the aliased services module — see
  // ServicesTile in src/lib/edition-services-copy.ts for why the path lives on the tile.
  shortcuts?: { key: string; href: string; kind?: string; name: string; nameVi: string; icon: string; art?: string }[]
  onShortcut?: (s: { key: string; href: string; kind?: string }) => void
  intents?: { type: string; name: string; nameVi: string; icon: string }[]
  activeType?: string
  onIntent?: (type: string) => void
  /**
   * The URL a category or intent tile LINKS to — `null` = the unfiltered feed (tapping the active tile
   * clears it). Given, the tiles are real `<a href>`s (E-TILES): a ctrl/cmd/middle-click opens the
   * category in a new tab and a crawler can follow it, while a plain click still filters in place
   * through `onCategory`/`onIntent` with no navigation. Omitted, they stay buttons.
   * The explorer builds it from the CURRENT path, so a storefront's tiles stay on the storefront.
   */
  hrefFor?: (param: FilterHrefParam | null) => string
  /** The viewer already has a teacher profile: the teachers plate's last chip opens it instead of the sign-up form. */
  teacherProfile?: boolean
  /** An unfinished teacher profile is saved to this account (dash.teacherDraft): the chip continues it. */
  teacherDraft?: boolean
  /**
   * The plate draws no teacher door: the phone's control row already carries it (listings-explorer.tsx `stripTeacherDoor`, owner
   * 2026-11-17 — one door on screen). The plate still opens for Teachers and Jobs ("All").
   */
  noTeacherDoor?: boolean
  /**
   * The undirected home page's phone row: below 640px each tile is a pill, the art beside the word (PILL_*, owner-approved
   * 2026-11-15 (build 7)). listings-explorer.tsx passes `showHomeLanes`. Without it — a storefront, a directed feed's folded
   * panel — the phone row is the tiles; from 640px it changes nothing.
   */
  pills?: boolean
  /** One row from 1200px (hub question 65; globals.css `.rail-one-row`). Not on a shop's page, whose few tiles would spread across it. */
  oneRow?: boolean
}) {
  const { lang, tr } = useLanguage()
  /**
   * ⛔ A CATEGORY WITH NOTHING IN IT IS NOT A TILE (owner, 2026-09-25: "show only available filter
   * options"). Measured on production that day: Property, Moving Sale, Jobs and Community had 0
   * public listings and were still drawn, each tap an empty feed. The count is the `category` rail
   * (every other filter applied, the category's cascade released — exactly what the tap clears), so
   * under a district or a condition the rail also narrows to the categories that have one; on a
   * shop's storefront it narrows to that shop's categories. Before the first counts arrive (the ISR
   * HTML) the category's own live total, `verifiedCount`, decides — the same "has public rows" test,
   * so the server-rendered strip already omits the empty ones and nothing shifts on hydration.
   * ⚠️ THE ACTIVE CATEGORY ALWAYS STAYS, so a deep link into an empty one can still be read and left.
   */
  // (The rule lives in count-chip.tsx since E-TILES, shared with the phone's compact ladder row.)
  const categories = offeredCategories(allCategories, facets, activeCategory)
  /**
   * The intent tiles (Free & Giveaways, Wanted, Wholesale) are listing-type filters, read off the
   * `type` rail the same way: measured 2026-09-25, Free and Wanted returned 0 on every browse state.
   * The active one stays; with no counts every tile stays.
   */
  const intents = offeredIntents(allIntents, facets, activeType)
  // Desktop ← / → arrows, same pair the home rails use (owner, 2026-07-22: "similar to
  // homepage category arrows"). This strip carries ~18 categories plus an expanded
  // subcategory grid, so it overflows at every desktop width — a mouse wheel only scrolls
  // vertically and the scrollbar is hidden, which left pointer users with no way to page it.
  // The hook's ref IS the rail element, so it also serves the scroll-active-into-view effect
  // below — one node, one ref.
  /**
   * ⚠️ `watch` ON THE RAIL ITSELF NOW, because its `scrollWidth` depends on the subcategory box:
   * opening a category adds a column over a thousand pixels wide and closing it takes that away,
   * without the scroller's own box ever resizing — so the arrows would answer for the previous
   * state (a reviewer's catch, and the same failure mode the hook's note describes for async rails).
   */
  const { scrollerRef: railRef, canLeft, canRight, page, arrowTop } = useScrollArrows<HTMLDivElement>({
    watch: `${activeCategory}:${activeSubcategory}:${countsPending}:${lang}`,
  })
  /**
   * Does the visible right edge CLIP something (edgeClipsChild, PHONE_GAP — above)? The phone row's More arrow stays
   * hidden only while it does. Starts true (the server and first paint match the common widths, where it does). Judged
   * where the row COMES TO REST — 120ms after the last scroll event, so a moving swipe, whose edge crosses a tile or a
   * gap every few pixels, never blinks the arrow — and again on a resize, when the subcategory box's slide-in ends (it
   * moves while it animates), and when the row's content changes (counts arriving widen the chips without resizing the
   * scroller). Left alone where there is no layout (jsdom, display:none).
   * Not on the home's pill row (`pills`): the disc is always the cue there (PILL_ROW).
   */
  const [edgeClip, setEdgeClip] = useState(true)
  useEffect(() => {
    const el = railRef.current
    if (!el || pills) return
    let timer: ReturnType<typeof setTimeout> | undefined
    const measure = () => {
      const clipped = edgeClipsChild(el)
      if (clipped !== null) setEdgeClip(clipped)
    }
    const settle = () => {
      clearTimeout(timer)
      timer = setTimeout(measure, 120)
    }
    measure()
    el.addEventListener('scroll', settle, { passive: true })
    el.addEventListener('animationend', measure)
    const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(settle)
    ro?.observe(el)
    const mo = typeof MutationObserver === 'undefined' ? null : new MutationObserver(settle)
    mo?.observe(el, { childList: true, subtree: true, characterData: true })
    return () => {
      clearTimeout(timer)
      el.removeEventListener('scroll', settle)
      el.removeEventListener('animationend', measure)
      ro?.disconnect()
      mo?.disconnect()
    }
  }, [railRef, canRight, activeCategory, allCategories.length, lang, pills])
  /**
   * The home's pill row draws its More disc from the server's HTML on (PILL_ROW: the scroller ends 8px before it), so
   * it is there in the first frame instead of arriving with the first measurement; from then on `canRight` decides, as on
   * every other row, so it leaves at the row's end. `measured` is false on the server and in the hydration render.
   */
  const [measured, setMeasured] = useState(false)
  // ⚡ In a transition (phone home, 2026-11-25): a mount flag set in a plain effect right after hydration re-rendered this inside the
  // page's long post-hydration task; a transition render is time-sliced. Nothing reads it before the next frame matters.
  useEffect(() => { startTransition(() => setMeasured(true)) }, [])
  /**
   * ⛔ THE HOME'S PILL ROW PINS UNDER THE HEADER WHILE THE LANES SCROLL (owner-approved 2026-11-15 (build 8), cook r08 home:
   * "search + categories, one bar"): below 640px its root is `sticky` at the header's height (the header itself stays put
   * there — use-header-pin.ts), opaque white, and lets go where the lanes end — not by script: its sticky box is the
   * explorer's `data-ladder-head` block (the row, the recents row and the lanes), so it scrolls away with the last lane,
   * before the feed's own sticky strip reaches the top. `stuck`: the row has pinned (the page has scrolled and the row sits
   * on its sticky line), which draws its one hairline. A passive scroll listener read once a frame, after layout.
   */
  const rootRef = useRef<HTMLDivElement>(null)
  const [stuck, setStuck] = useState(false)
  useEffect(() => {
    const el = rootRef.current
    if (!el || !pills) return
    let frame = 0
    const read = () => {
      frame = 0
      const cs = getComputedStyle(el)
      const line = parseFloat(cs.top)
      // 1px of slack: the header's bottom (the sticky line) can land on a sub-pixel, and a pinned row then reads a hair below it.
      setStuck(cs.position === 'sticky' && window.scrollY > 0 && Number.isFinite(line) && el.getBoundingClientRect().top <= line + 1)
    }
    const onScroll = () => { if (!frame) frame = requestAnimationFrame(read) }
    onScroll()
    window.addEventListener('scroll', onScroll, { passive: true })
    window.addEventListener('resize', onScroll, { passive: true })
    return () => {
      cancelAnimationFrame(frame)
      window.removeEventListener('scroll', onScroll)
      window.removeEventListener('resize', onScroll)
    }
  }, [pills])
  /** The pill row's disc steps to the pill its edge cuts (PILL_ROW); every other row keeps `page`. */
  const pagePills = () => {
    const el = railRef.current
    if (!el) return
    // To the pill the right edge cuts, so it comes back whole on the left (a whole-width step cut it again there, review),
    // one gap in from the edge: the pill before it then ends exactly at the edge, no sliver of it left showing.
    const box = el.getBoundingClientRect()
    const cut = Array.from(el.children).find((c) => c.getBoundingClientRect().right > box.right + 1)
    const step = cut ? cut.getBoundingClientRect().left - box.left - (parseFloat(getComputedStyle(el).columnGap) || 0) : 0
    el.scrollBy({ left: step > 0 ? step : el.clientWidth, behavior: scrollBehavior() })
  }

  // When a category is chosen, slide the rail so that category sits at the left edge
  // — the user immediately sees their pick with its subcategories rolled out beside it.
  useEffect(() => {
    // Only scroll when OPENING a category (bring it to the left). On close/clear
    // ('all') leave the scroll position untouched so the user keeps their place.
    if (activeCategory === 'all') return
    const container = railRef.current
    /* ⛔ A DATASET LOOKUP, NOT AN INTERPOLATED SELECTOR. `activeCategory` comes from `?category=` —
       a value carrying a quote or bracket makes `querySelector` throw SyntaxError, which in an
       effect takes the whole rail down with it (a reviewer's catch; the same pattern was here
       before and is fixed in both effects). */
    const el = ([...(container?.querySelectorAll('[data-cat]') ?? [])] as HTMLElement[])
      .find((n) => n.dataset.cat === activeCategory) ?? null
    if (!container || !el) return
    // Scroll ONLY this rail (see brand-rail): el.scrollIntoView would also scroll the
    // document horizontally and clip the whole results view. Move scrollLeft instead.
    // ⛔ `offsetLeft`, NOT A RECT: the tiles glide to their new places after a press (a transform), and a rect read then is the OLD
    // place. From 1200px, where picking closes the spacing up, that overshot by up to 71px and cut the pressed tile (2026-12-23).
    const left = el.offsetLeft - (el.offsetParent === container ? 0 : container.offsetLeft)
    /**
     * ⛔ AND IF A SUBCATEGORY IS ALSO CHOSEN, THE RAIL SCROLLS TO THE CHIP INSTEAD. The box is one
     * grid item beside the tile and can be over a thousand pixels wide (17 chips on Electronics,
     * measured), so `?category=electronics&subcategory=printers` would otherwise filter the results
     * with the chip that did it far off the right edge — the defect two reviewers raised when the
     * box's own scroller was removed. The tile still goes to the left edge when nothing is chosen.
     */
    const chip = activeSubcategory !== 'all'
      ? ([...container.querySelectorAll('[data-subcat]')] as HTMLElement[]).find((n) => n.dataset.subcat === activeSubcategory)
      : null
    if (chip) {
      const chipLeft = chip.getBoundingClientRect().left - container.getBoundingClientRect().left
      const chipRight = chipLeft + chip.offsetWidth
      if (chipLeft < 0 || chipRight > container.clientWidth) {
        container.scrollTo({ left: container.scrollLeft + chipLeft - 12, behavior: scrollBehavior() })
      }
      // ⛔ AND NOTHING ELSE WHEN A CHIP IS CHOSEN. The first version fell through to the tile scroll
      // whenever the chip was already visible, which meant TAPPING A CHIP dragged the rail back to
      // the category tile — the visitor's own swipe undone by their next tap (a reviewer's catch).
      return
    }
    container.scrollTo({ left, behavior: scrollBehavior() })
    // ⚠️ `categories.length` because with a deep link the tiles can mount AFTER this first runs (an
    // empty first payload), and `countsPending`/`lang` because both change the chips' widths, which
    // moves the chip this is trying to reveal (reviewers, across two rounds).
  }, [activeCategory, activeSubcategory, categories.length, countsPending, lang])


  // The category dimension: counted with `category` (and its whole cascade) released, so
  // `values[slug]` is what tapping that tile returns and `all` is what tapping "All" returns.
  // `all` is legitimately LARGER than the visible tiles sum — rows in a category the taxonomy
  // does not list still come back when the rail is cleared — so it is rendered as its own number
  // and never as a total of what is on screen. (It is edition-scoped like every other base:
  // computeFacetCounts wraps each one in `scopedListingWhere`, which excludes the visa/trip desk
  // and THROWS rather than degrading — so "a category the taxonomy does not list" never means a
  // desk SKU counted into a marketplace rail.)
  //
  // ⚠️ THE TILES ARE THE ONE RAIL A STALE PAYLOAD CANNOT HURT, AND IT IS WORTH KNOWING WHY. The
  // `category` base RELEASES category, subcategory, brand, model, price and every attr_*/range_*
  // (releasedParams in src/lib/facet-counts.ts) — which is exactly the set a category tap clears —
  // so what is left is condition + area + type, none of which a category tap touches. These
  // numbers are therefore IDENTICAL before and after the tap: a payload held over from the
  // previous category is not stale here, it is the same answer. `railDimension` is still applied
  // for one rule everywhere; on this rail it is a no-op, because the dimension is seeded with all
  // of the taxonomy's slugs and can never miss them.
  // (The tiles carry no NUMBER since the owner removed them on 2026-08-12, but the dimension is read
  // again since 2026-09-25 to decide which tiles are drawn — `categories` above — and the reasoning
  // here is why a held-over payload is safe for that too.)

  /**
   * ⚠️ ONE SUBCATEGORY SOURCE, AND `facets.subcategory` IS THE ONE THAT WON. The payload ships the
   * same numbers twice: the long-standing top-level `subcategoryCounts` / `categoryTotal` keys
   * this rail has always read, and `facets.subcategory`, which the route assembles FROM those two
   * (`subcategoryDimension(category, categoryTotal, subcategoryCounts)` in
   * src/app/api/listings/route.ts) over the identical facet base. They cannot disagree by
   * construction, so this is a preference order, not a second opinion — nothing is stacked and no
   * chip ever shows two numbers.
   *
   * `facets.subcategory` is preferred for two things the legacy pair cannot do:
   *  · IT IS ZERO-SEEDED from the taxonomy, so a subcategory with nothing in it reads an honest
   *    "0". The legacy map is groupBy output — a missing key there is indistinguishable from "the
   *    counts have not arrived yet", which is why it can only ever be rendered as `undefined`.
   *  · IT CARRIES `all`, which is the number the subcategory "All" chip needs. Reading
   *    `categoryTotal` for that would have meant a new prop for a value the payload already
   *    publishes here.
   *
   * ⚠️ THE LEGACY MAP IS KEPT AS THE FALLBACK, AND FOR RANKING IT IS THE SAFETY NET. The rail is
   * ORDERED by these counts (see `subs` below), and `subcategoryCounts` ships on EVERY page while
   * `facets` is `{}` for `offset > 0`. Ranking on the fallback chain means the order is computed
   * from the same numbers whichever key is present, so a load-more response cannot re-sort the
   * strip under a reader's finger even if a caller does clobber `facets` with `{}`. Display keeps
   * the same chain purely so a `?facets=0` payload renders precisely what it renders today.
   *
   * ⚠️ AND IT IS PUT THROUGH `railDimension` FIRST, WHICH IS WHAT STOPS A CATEGORY SWITCH PRINTING
   * A GRID OF ZEROS. `facets.subcategory` is seeded with the subcategory slugs of the category it
   * was computed FOR, so the payload held across a Vehicles → Electronics tap misses every
   * Electronics slug — and a miss inside a present dimension is a legitimate 0. Without the guard
   * every chip would read 0 (and rank as 0) until the feed answered. With it the rail falls
   * through to the legacy map, which has no keys for the new category either and therefore renders
   * exactly the numberless, taxonomy-ordered strip it renders today during that same beat.
   *
   * ⚠️ THAT LAST STEP RESTS ON SUBCATEGORY SLUGS BEING GLOBALLY UNIQUE, AND A REVIEWER WAS RIGHT
   * THAT AN UNSTATED ASSUMPTION IS NOT AN ARGUMENT — so it was measured rather than assumed: all
   * 101 subcategory slugs in src/lib/taxonomy.ts are distinct (101 occurrences, 101 distinct), and
   * the taxonomy suffixes the collisions on purpose ('car' vs 'car-rental', 'house' vs
   * 'house-rental'). The legacy map for the previous category therefore cannot key a slug of this
   * one. If a future taxonomy edit reuses a slug across two categories, this fallback starts
   * printing the other category's number on a chip during that beat.
   */
  const { subDim, subs: offeredSubs } = offeredSubcategories(activeCategory, facets, subcategoryCounts, activeSubcategory)
  // ⚠️ BOTH LOOKUPS GO THROUGH `Object.hasOwn`, NOT A BARE INDEX. The first version wrote
  // `subDim.values[slug] ?? 0` here while the sibling helper in count-chip.tsx was being hardened
  // against exactly that — two reviewers caught the inconsistency inside one diff. Neither record
  // is a Map: `values` is built with Object.fromEntries and `subcategoryCounts` is parsed JSON, so
  // both carry Object.prototype and a slug named `constructor` or `toString` indexes to a
  // FUNCTION, which `??` does not catch. `subCount` clamps that to undefined rather than printing
  // a function into a chip. (It also fed a comparator until 2026-09-18, where a NaN would have made
  // the sort order implementation-defined; the sort is gone, the hardening stays.)
  const subCount = (slug: string): number | undefined => subcategoryCountFor(subDim, subcategoryCounts, slug)

  /**
   * ⛔ THE CHIPS ARE IN TAXONOMY ORDER, WHICH IS WHERE THE HIERARCHY LIVES (owner, 2026-09-18: "make
   * rentals follow 58.com hierarchy"). They used to be sorted by listing count and then FROZEN per
   * category, because the plate cut to seven chips plus a "+N" dropdown and the cut had to fall on
   * the most-used ones. The plate shows every chip now, so there is no cut to rank for — and a rail
   * that reorders itself when the counts land is the defect that freezing existed to prevent
   * (owner, 2026-08-29: "it jumps to another place so annoying"). Taxonomy order cannot jump: it is
   * the same before and after the counts arrive, and it is the order src/lib/taxonomy.ts states, so
   * a grouping decision made there — homes, then stays, then commercial, then vehicles — is what
   * the visitor sees. The counts still ride along on each chip.
   */

  // `.press` (icon-language §8): the browse rail's tiles press with the same spring as the
  // home grid's — one tile, one feel, wherever the grid appears.
  /**
   * ⛔ ON A PHONE (<640px) ONE COMPACT ROW; FROM 640px THE SWIPEABLE MULTI-ROW GRID (owner, 2026-11-12:
   * "go all" — one compact row of 84px tiles with one-line labels and no More arrow below 640px, after a
   * blind A/B scored it +0.15 (GPT) / +0.11 (Opus) over the grid). That REPLACED, below 640px only, the
   * two-row grid of the 58 study (owner, 2026-09-18: "2 rows of catogories rest reveal upon swipe", "big
   * top 4 categories rest reveal in 3 rows"), which still holds from 640px.
   *
   * ONE grid expresses every shape, with no duplicated DOM and no JS breakpoint — the phone is `max-sm:`
   * overrides on the same classes, so 640px and up render exactly as before:
   *   <640px  — ONE row, every tile one column (`max-sm:grid-rows-1`, `max-sm:row-span-1`): an 84px tile, a
   *             44px glyph, a one-line label, a 0 or 4px column gap by width (PHONE_GAP — the tile's own `gap-1`
   *             is the icon-to-label space). A tile clipped by the right edge is the swipe cue; where none is,
   *             the More arrow comes back (edgeClipsChild).
   *   640-767 — six unit rows: two rows on the opening screen, three after the swipe (see the span note).
   *   md+     — 2 rows, every tile one cell, so 8 COLUMNS × 2 ROWS = 16 tiles per screen; the rest
   *             are a swipe away. (Measured at 1280: 16 of the 18 tiles fully visible, 1.38 pages.
   *             An earlier version of this line said "8 per screen", which is the column count — a
   *             reviewer read it as the tile count, and the tile count is what a reader wants.)
   * ⛔ …AND ONE ROW FROM 1200px (`oneRow`, owner-approved 2026-12-23, hub question 65; globals.css `.rail-one-row`): every category in
   *             view, each tile as wide as its word, a picked category's plate beside it in four chip rows.
   * `grid-flow-col` fills column by column, which is what makes the overflow horizontal.
   * ⛔ …EXCEPT THE UNDIRECTED HOME'S ROW, WHICH IS PILLS (owner-approved 2026-11-15 (build 7), cook r07 home — `pills`, PILL_*
   * below): the same one row of the same links below 640px, each a 40px pill with its art beside its word. It reverses the
   * 84px tile with a 44px glyph over a one-line label (2026-11-12, "go all") on that row only; every other phone row keeps it.
   */
  // `h-full justify-center` so a tile FILLS its cell instead of sitting at the top of it — measured
  // when the cells were larger: without it a tile drew 93px of content inside a 134px cell and the
  // grid read as icons adrift in whitespace. Still true from 640px, where a cell is taller than its tile.
  // ⚠️ On a phone the one row is exactly as tall as a tile (63px), so there is nothing to centre — unless
  // something else in the row is taller, which is why the phone's subcategory plate is held under 63px.
  /**
   * ⛔ THE TILE CARRIES ITS OWN WIDTH, BECAUSE THE GRID'S COLUMNS ARE `auto-cols-max` NOW. The rail
   * used to fix every column at a fraction of the viewport, which made every grid item that width —
   * including the subcategory box, which has to be as wide as its chips (owner, 2026-09-18:
   * "subcategories will pop next to like brand subbrand but will take all 2 rows to the right" — on
   * a phone since 2026-11-12 that is the one row, beside the pressed tile).
   * With `max-content` columns, each column is as wide as what is in it: a tile column is this
   * width, the box's column is the box. The 640-767px number is the same arithmetic as before —
   * three tiles and two 8px gaps inside a viewport less its 12px gutters — and the desktop one is
   * seven columns filling the page frame (--container-7xl, less its 64px gutters and six 12.5px gaps).
   * ⛔ BELOW 640px `max-sm:w-21` (84px) OVERRIDES IT (owner, 2026-11-12: "go all" — the one compact
   * row). The scroller is the viewport less its 24px of gutters; with no gap that would put the edge
   * exactly between tiles at 360px (336px = 4 × 84), so PHONE_GAP (above) sets a 4px gap there — the
   * 4th tile shows 72px — and none at 372-431px (the 5th shows 15px at 375, 30 at 390, 70 at 430).
   */
  const TILE_W = 'w-[calc((100vw-40px)/3)] md:w-[141px] xl:w-[calc((max(1200px,min(1296px,100vw-152px))-75px)/7)]'
  /**
   * ⛔ NO `snap-start` ON THE TILE, AND THE ABSENCE IS THE FEATURE (owner, 2026-09-21: "make
   * springy action much less now its too much friction and frustrating to swipe").
   * The rail is `snap-x`, which is PROXIMITY — but a snap target on EVERY tile means a flick is
   * never free: momentum is arrested at whichever tile the finger lifts near, so a long rail takes
   * a dozen swipes instead of one. A rail is a strip you skim, not a pager. The scroller keeps
   * ⚠️ With no aligned child the container has NO snap points, so `snap-x` is inert and the rail
   * scrolls freely. Nothing re-aligns at rest — an earlier comment here claimed otherwise.
   */
  const tileCls = `press group flex h-full ${TILE_W} max-sm:w-21 flex-col items-center justify-center gap-1 py-0 text-center md:py-0.5 cursor-pointer select-none`
  /**
   * ⛔ THE HOME PAGE'S PILLS (owner-approved 2026-11-15 (build 7), cook r07 home: "build 7"; `pills`). Below 640px, merged
   * over the tile's own classes, so from 640px the tile is exactly as above:
   *   the pill   40px tall, as wide as its art and word (6px before the art, 8 between, 14 after the word), fully round,
   *              white and raised — the 1px `search-edge` rim (the header's search pill wore it until round 13, 2026-11-17,
   *              when that field went flat) and the rail's own lift
   *              (`shadow-chip`, the More disc's). A press fills it with the field grey. `tap-44`: a 44px hit area (WCAG 2.5.8).
   *   the art    28px, beside the word, on no disc (PILL_GLYPH) — 26px since build 8 (below).
   *   the word   14/20 bold ink, whole: the pill grows to fit it, so it never truncates (PILL_LABEL).
   * It reverses, on this row: the one-line label under a 44px glyph in an 84px tile (2026-11-12, "go all"), the 40px art
   * (2026-09-18, "make it fit this box larger" — note on glyphSize below), and, for these pills, the flat chip (2026-10-18:
   * one chip style, "A FLAT PILL, NOT A RAISED PLATE" — the subcategory chip's note) and the canon's shadows only for
   * things that float (§3b). The row itself bleeds to the screen edges with the 12px text edge as its padding, sits 6px
   * under the header and 12px over the first lane (the rail's root and scroller, below).
   * ⛔ BUILD 8 (owner-approved 2026-11-15, cook r08 home): the art is 26px with 6px to its word and 12px after it (the mock's
   * pill), a flex item 8px from the next that never shrinks or wraps its word (PILL_ROW), and the row ends on the More disc. The row pins under the header (`stuck`, below)
   * and the first lane starts 18px under the pills.
   */
  const PILL_TILE = 'relative tap-44 max-sm:h-10 max-sm:w-auto max-sm:shrink-0 max-sm:flex-row max-sm:justify-start max-sm:gap-1.5 max-sm:rounded-full max-sm:border max-sm:border-search-edge max-sm:bg-background max-sm:pl-1.5 max-sm:pr-3 max-sm:shadow-chip max-sm:active:bg-tint'
  const PILL_GLYPH_BOX = 'max-sm:size-6.5 max-sm:p-0 max-sm:rounded-none max-sm:bg-transparent'
  const PILL_GLYPH = 'max-sm:size-6.5'
  const PILL_LABEL = 'max-sm:w-auto max-sm:overflow-visible max-sm:whitespace-nowrap max-sm:text-sm max-sm:leading-5'
  /** A tile's classes, as a pill on the home's phone row (`pills`); `on`: the current one wears an ink rim there. */
  const tileClass = (span: string, on = false) =>
    pills ? cn('whitespace-normal', tileCls, span, PILL_TILE, on && 'max-sm:border-foreground') : cn('whitespace-normal', tileCls, span)
  /**
   * ⛔ FROM 640px TO md: TWO ROWS FIRST, THREE AFTER THE SWIPE (owner, 2026-09-18: "on mobile 2 rows
   * when swiped transitions into 3"). One grid expresses both: six unit rows, where the first six tiles
   * span THREE units (two to a column → the opening screen is 3 × 2) and every tile after them spans
   * TWO (three to a column → 3 × 3 once the visitor swipes). The rail's height is the same in both
   * states, which is what lets the subcategory box span all of it without the row heights moving.
   * Desktop is unaffected: one unit row each, two rows, as asked.
   * ⛔ BELOW 640px EVERY TILE IS `max-sm:row-span-1` IN ONE ROW (owner, 2026-11-12: "go all"), which
   * replaced this two-then-three shape on phones; the spans below still shape 640-767px.
   */
  const shortcutCount = shortcuts?.length ?? 0
  /**
   * ⛔ THE GLYPH IS SIZED BY THE TILE IT SITS IN (owner, 2026-09-18: "on mobile category image make
   * it fit this box larger"). The opening screen's tiles are 130px tall and the swiped pages' are
   * 85px — one glyph size cannot serve both, and 44px in a 130px tile is the "adrift in whitespace"
   * look this file already warns about. Big tiles take a 64px mark, small ones keep 44px, and
   * desktop keeps 44px at every position because its tiles are 73px.
   * ⚠️ MEASURED, NOT GUESSED: 64 + the 6px gap + a two-line 28px label + 8px of padding is 106px
   * inside a 130px tile. A bigger mark would start clipping the second label line.
   * ⛔ 72 → 60 BOX, 64 → 52 MARK (E-FOLD option A, owner O-10, 2026-09-30). The opening glyphs were the
   * heaviest thing above the feed on a phone. ⚠️ MEASURED 2026-09-30 AT 390×844, AND SAY IT PLAINLY: this
   * does NOT move the first card. The six unit rows are sized by the SWIPED pages' small tiles (48px box
   * + gap + label + padding = 77px over two rows → 36.5px a row), so the opening tiles were already
   * taller than their content (118px holding 101px) and the rail stayed 247px tall before and after. The
   * fold gain of E-FOLD came from option C (the count on the heading row, listings-explorer.tsx); this
   * is the lighter look the owner approved alongside it.
   * ⛔ …AND SO THE SWIPED TILES ARE WHERE THE RAIL'S HEIGHT IS WON (home fold trim, owner 2026-09-30:
   * "try a little from both categ and filter"). Phone small tiles: 48 → 44px box (`p-0.5`, a 40px mark),
   * gap-1.5 → gap-1, py-1 → py-0, rail gap-y-1 → gap-y-0.5: a small tile is 63px (44 + 4 + a 15px
   * label), the unit row 30.5px, the rail 247 → 201px at 360 and 390, en and vi. The opening tiles keep
   * their 60px box and still have ~8px of slack each side (96px holding 79). Desktop: `md:py-0.5` + gap-1
   * make a 71px tile, the rail 170 → 158px. ⚠️ THE DESKTOP FLOOR IS THE SUBCATEGORY PLATE: five 28px
   * chips + `md:py-1` is 148px and it spans both rows, so the two rows (2×71 + md:gap-y-2 = 150) must stay
   * at least that tall or picking a category grows the rail and re-centres every tile (measured 154 → 160
   * with gap-y-1; kept `md:gap-y-2` for that reason). A two-line label on a swiped tile would also grow
   * the rows — none wraps today in either language.
   * ⛔ THE 60/52 OPENING GLYPHS AND THE 201px RAIL ABOVE ARE 640-767px NUMBERS NOW (owner, 2026-11-12:
   * "go all"). Below 640px every tile is the SMALL one — the big branch carries `max-sm:` 44px box / `p-0.5`
   * / 40px mark — in one row of 44 + 4 + a one-line 15px label = a 63px rail at 360-430, en and vi
   * (computed from the classes; the 201px was measured when phones had the six-row grid).
   * ⛔ BESIDE THE WORD ON THE HOME'S PILL ROW (owner-approved 2026-11-15 (build 7), cook r07 home — PILL_GLYPH_BOX /
   * PILL_GLYPH): the 2026-09-18 "larger" ruling is reversed there; the art sits on no disc inside the 40px pill, 26px since
   * owner-approved 2026-11-15 (build 8) (28 in build 7).
   */
  /**
   * ⚠️ THE PRESSED TILE GETS A DISC, because colour stopped being the selection cue when the
   * artwork stopped being greyscaled (category-art.tsx has the ⛔ note). The disc is the selected grey,
   * `line-strong` (owner, 2026-11-17: "Grey everywhere"; it was the brand tint — the field grey was tried
   * and is ~1.1:1 on the canvas, no visible press), sized to the glyph box, and the label steps from the
   * body grey to ink with it, so a pressed tile reads at a glance in a rail where every mark is in colour.
   */
  const glyphBox = (big: boolean, on = false) =>
    cn(
      /* ⚠️ `p-1` SO THE DISC IS BIGGER THAN THE ART IT SITS BEHIND. The first version sized the box
         to exactly the glyph, which painted the tint underneath 64px of opaque artwork — an
         invisible selection cue, as a reviewer pointed out. The padding gives it a 4px rim, which is
         all a tint needs, and the tile still fits: 60 + 6 gap + a two-line 28px label + 8 padding is
         102px inside the opening tile (118px measured at 390, 2026-09-30). */
      'flex items-center justify-center rounded-2xl p-1 transition-colors duration-200',
      big ? 'h-15 w-15 max-sm:h-11 max-sm:w-11 max-sm:p-0.5 md:h-14 md:w-14' : 'h-11 w-11 p-0.5 md:h-14 md:w-14 md:p-1',
      on && 'bg-line-strong',
      pills && PILL_GLYPH_BOX,
    )
  const glyphSize = (big: boolean) => cn(big ? 'h-13 w-13 max-sm:h-10 max-sm:w-10 md:h-12 md:w-12' : 'h-10 w-10 md:h-12 md:w-12', pills && PILL_GLYPH)
  // The SAME widths as glyphSize, as a `sizes` string, so the art is fetched at the size it is drawn (owner 2026-11-27,
  // SEO Site Checkup "Responsive Image Test": the 184px renders were drawn at 26–52px). ⚠️ Change one, change the other:
  // phone 40px (PILL_GLYPH 26px), sm 52px big / 40px, md+ 48px.
  const glyphSizes = (big: boolean) => `(max-width: 639px) ${pills ? 26 : 40}px, (max-width: 767px) ${big ? 52 : 40}px, 48px`
  /**
   * Is one of eno's own product tiles the current view? Only a `filter` shortcut can be — a `route`
   * one navigates away, so it is never "on" while this rail is showing.
   * ⚠️ READ OUT OF THE HREF rather than duplicated as a constant: the href is the single place the
   * filter is already written down, so a shortcut that changes what it points at cannot drift out
   * of sync with what lights up.
   */
  const shortcutActive = (sc: { kind?: string; href: string }) => {
    if (sc.kind !== 'filter') return false
    const q = new URLSearchParams(sc.href.split('?')[1] ?? '')
    const cat = q.get('category')
    const sub = q.get('subcategory')
    return (!cat || cat === activeCategory) && (!sub || sub === activeSubcategory)
  }

  const iconCls = (active: boolean) =>
    cn('h-11 w-11 transition-transform duration-200 group-hover:scale-110', active ? 'text-foreground' : 'text-body group-hover:text-foreground')
  // ⚠️ w-full + break-words. The tile is a FIXED 4.75rem column, but this span is a flex
  // item under `items-center`, so its width is fit-content — a long label (or any label
  // once OS text scaling is on) grew WIDER than the tile and spilled over its neighbours;
  // line-clamp's overflow:hidden can't help, because it's the element, not its content,
  // that overflows. w-full pins it to the tile so the clamp wraps + truncates inside it,
  // and break-words handles a single unbreakable token (a long brand/category word).
  // ⚠️ `hyphens-auto` SITS BEFORE `break-words` IN THE BROWSER'S ORDER OF LAST RESORTS, and that is
  // why it is worth adding: given a token wider than the tile, the browser hyphenates at a real
  // syllable boundary before it resorts to slicing mid-word. Under OS text scaling the app showed
  // "Electroni / cs" (owner's screenshot from inside the Capacitor app, 2026-09-06); with
  // hyphenation the same tile reads "Electron- / ics". `break-words` STAYS as the floor for a
  // token no dictionary can break — a brand name, a slug.
  // ⚠️ It needs the element's language to be known, which `TileLabel` already sets whenever the
  // content language differs from the page's (WCAG 3.1.2) — so the hyphenation follows the word,
  // not the interface.
  // ⛔ BELOW 640px ONE LINE, CUT WITH AN ELLIPSIS AT THE TILE'S EDGE (owner, 2026-11-12: "go all" — one-line
  // labels on the 84px phone tile; same 12px bold, same leading). `truncate`, NOT `line-clamp-1`: the clamp
  // still WRAPS first and shows only line one, so a label a little wider than 84px loses its whole last
  // word — measured with Open Runde Bold 12px in Chromium: "Free &…" and "Cho tặng…" against truncate's
  // "Free & Givea…" and "Cho tặng mi…", and "Find a teacher" (83.3px) would read "Find a…" under any wider
  // face. `max-sm:block` because text-overflow is defined for a block container, not the -webkit-box the
  // base clamp sets. So on a phone the wrap fallbacks above (hyphens, break-words) never act: OS text
  // scaling cuts a label with "…" instead of hyphenating it. From 640px the two-line clamp is unchanged.
  // ⛔ …EXCEPT ON THE HOME'S PILL ROW (owner-approved 2026-11-15 (build 7) — PILL_LABEL): 14/20 bold ink, whole, the pill as
  // wide as its word. `overflow-visible` there: the word is never cut, and a 20px line must not clip a stacked Vietnamese mark.
  const nameCls = (active: boolean) =>
    cn('line-clamp-2 w-full hyphens-auto break-words text-xs font-bold leading-tight transition-colors max-sm:block max-sm:truncate md:text-sm', active || pills ? 'text-foreground' : 'text-body group-hover:text-foreground', pills && PILL_LABEL)



  // ⛔ A FLAT PILL, NOT A RAISED PLATE (owner, 2026-10-18: one chip style). The chosen subcategory used to lift off the
  // plate as a white card with `shadow-sm` — the one raised chip on the page, and the canon keeps shadows for things
  // that float (§3b). It is now the browse chip's pill shape; chosen = ui/segmented's white pill on the grey well, its shadow
  // back because white on the field grey alone is no visible pick (ui/chip-style WELL_PICK — owner, 2026-11-17: "Grey
  // everywhere", mock r14 B; the well was the brand tint, the label blue).
  // (The home page's CATEGORY pills are raised — owner-approved 2026-11-15 (build 7), PILL_TILE; this chip stays flat.)
  // ⚠️ THE ROW STAYS 28px (`py-1`), NOT the chip's 36: the plate's row cap is measured against the tile rail's
  // height (the note on its grid below — 640-767px: 6×28 + gaps ≈ 190px under a ~201px rail; below 640px: three rows,
  // 100px, the model panel's box); a taller chip grows the rail.
  const subChip = (active: boolean) =>
    cn('w-full shrink-0 whitespace-nowrap rounded-full px-2.5 py-1 text-left text-sm font-semibold transition-colors cursor-pointer', active ? WELL_PICK : WELL_ITEM)

  /**
   * ⛔ THE SUBCATEGORY PLATE IS COMPUTED ONCE FOR THE ACTIVE CATEGORY AND RENDERED BELOW THE GRID.
   * It used to be spliced INTO the rail, to the right of the active tile — impossible now that the
   * tiles are a swipeable icon grid: a panel inside the grid becomes a grid cell and breaks the rows.
   *
   * ⛔ AND ONLY FOR A CATEGORY THIS EDITION ACTUALLY SHOWS. Inside the old `categories.map` that was
   * implicit; below the grid it has to be said, or `?category=<slug>` in the URL opens the chips for
   * a category belonging to the OTHER edition (three reviewers found this independently).
   */
  /**
   * ⛔ AN EMPTY SUBCATEGORY IS NOT A CHIP EITHER (owner, 2026-09-25): 65 of 130 subcategory chips
   * read "0" on production that day — every aisle of Jobs, Property and Community, five of six
   * vehicle kinds. A chip is dropped only on an honest, zero-seeded 0 (`facets.subcategory`); the
   * legacy map has no zero keys, so with no fresh payload every chip stays. The active one stays.
   * ⚠️ THE ZERO IS NOW A TRUE ZERO UNDER A SUBCATEGORY-SCOPED FILTER TOO: the route counts each
   * sibling with only the filters its tap keeps (subcategoryDropPlan), so "Office" under
   * Apartment › 2 BR is its 2,270 offices, not a 0 that would have hidden it.
   */
  const subs = categories.some((c) => c.slug === activeCategory) ? offeredSubs : []
  // ⛔ ONE PREDICATE FOR THE PLATE — its layout column (`activeAt` below) AND its render (pill verification, 2026-10-09):
  // teachers open it even with no subcategory offered (its last chip is the way in), and when only the render knew that,
  // the plate got `--sub-col-*: 0` — an invalid grid line, so it auto-placed after the tile and every later tile reflowed.
  // Jobs too (TEACHER_DOOR_CATEGORIES, 2026-10-12): its last chip is the same way in, so it never disappears with the aisles.
  const plateOpen = subs.length > 0 || TEACHER_DOOR_CATEGORIES.includes(activeCategory)


  /**
   * ⛔ THE SPANS COME FROM A FLOW CURSOR, AND NO TILE EVER CHANGES ITS OWN. From 640px to md the
   * opening screen is two rows and the swiped pages are three (owner: "on mobile 2 rows when swiped
   * transitions into 3"), so a tile takes 3 unit rows while the cursor is still in the first `FIRST_COLS`
   * columns and 2 after that — decided by where the tile LANDS, simulated in render order exactly as
   * `grid-flow-col` will place it, because the two-row/three-row boundary must fall on a column edge.
   * Below 640px every tile is `max-sm:row-span-1` in the one row (owner, 2026-11-12: "go all"), so a
   * phone column is one tile and the phone's box column needs no cursor of its own beyond the index.
   *
   * ⛔ AND THE SELECTED TILE IS NOT SPECIAL, WHICH IS THE WHOLE POINT OF THE SECOND VERSION. It used
   * to stretch to fill its column so the full-height subcategory box could start beside it, and the
   * owner saw exactly what that does: "categories when pressed they shift down and center, dont …
   * category doesnt shift and categories below it stays at the same place". A tile that changes span
   * re-centres its own contents and re-flows everything after it. Nothing changes span now; the box
   * is placed EXPLICITLY instead (see `subCol`), so pressing a category moves no tile at all.
   * ⚠️ LITERAL CLASS NAMES, NOT `row-span-${n}` — Tailwind scans source text, so a computed class is
   * never generated and the rule silently does not exist.
   */
  const FIRST_COLS = 3
  const SPAN = ['', 'row-span-1', 'row-span-2', 'row-span-3', 'row-span-4', 'row-span-5', 'row-span-6'] as const
  const layout = (() => {
    const total = shortcutCount + categories.length + (intents?.length ?? 0)
    /* ⚠️ `>= 0` GUARD: `findIndex` returns -1 for a category this edition does not list, and
       `shortcutCount + (-1)` would point at the last SHORTCUT tile — which would then close its
       column for a box that is not beside it. Dead today (DESK_SHORTCUTS is empty on both editions)
       and a reviewer was right that it is one config change from being live. */
    const catAt = categories.findIndex((c) => c.slug === activeCategory)
    const activeAt = plateOpen && catAt >= 0 ? shortcutCount + catAt : -1
    const spans: string[] = []
    const big: boolean[] = []
    // phone cursor (<640px): `i` itself — one row, so tile i is column i
    let col = 0, used = 0   // 640-767px cursor: 6 unit rows per column (the `m` column, named when it was the phone's)
    let dCol = 0, dUsed = 0 // desktop cursor: 2 rows per column
    let subCol = { p: 0, m: 0, d: 0 }
    for (let i = 0; i < total; i++) {
      let span = col < FIRST_COLS ? 3 : 2
      if (used + span > 6) { col++; used = 0; span = col < FIRST_COLS ? 3 : 2 }
      spans[i] = SPAN[span] + ' max-sm:row-span-1 md:row-span-1'
      big[i] = span >= 3
      if (i === activeAt) {
        /**
         * ⛔ THE BOX GOES AFTER THE WHOLE COLUMN, NOT AFTER THE TILE. "when category pressed
         * subcategory pops the right of it … categories below it stays at the same place" — the
         * tiles UNDER the pressed one share its column, so the box has to clear the column rather
         * than split it. 1-based, and `+2` because these cursors are 0-based and the box takes the
         * column AFTER the one the tile is in. On a phone (<640px) a column IS the tile, so `p` puts
         * the box directly right of the pressed tile (owner, 2026-11-12: "go all").
         */
        subCol = { p: i + 2, m: col + 2, d: dCol + 2 }
      }
      used += span; if (used >= 6) { col++; used = 0 }
      dUsed += 1; if (dUsed >= 2) { dCol++; dUsed = 0 }
    }
    return { spans, big, subCol }
  })()
  const spanClasses = layout.spans
  const bigTile = layout.big

  // ⚠️ NOTHING TO OFFER, NO RAIL — not an empty scroller holding its height. A one-category shop's
  // storefront passes no categories (s/[handle]/page.tsx, ST-HEADER, 2026-09-29) and gets no
  // shortcuts or intents, and the empty strip left a ~75px hole between the shop's header and its
  // filters. After every hook, so the hook order never changes between renders.
  if (allCategories.length === 0 && !shortcuts?.length && !allIntents?.length) return null

  /**
   * ⛔ A TILE IS A LINK WHEN THE PAGE CAN SAY WHERE IT GOES (E-TILES, 2026-09-29). The tiles were toggle
   * BUTTONS, so "open Rentals in a new tab" did nothing and no crawler could follow the home page into
   * a category. With `hrefFor` they are `<a href>`s: a modified or middle click keeps the browser's
   * default (a new tab, the URL left as it was), and a plain primary click is taken over — prevented
   * and applied in place through the same handler the button called, so filtering never navigates.
   * `prefetch={false}`: a viewport prefetch of every tile would render the whole explorer per tile.
   * `draggable={false}`: a mouse drag across the rail must not start dragging a URL out of it.
   * ⚠️ `aria-current`, NOT `aria-pressed`: a link has no pressed state. The active tile is the
   * "current" one, and its href is the unfiltered feed (tapping it clears, as it always did).
   * ⚠️ THE LOOK IS UNCHANGED: `Button asChild` puts the same base + className onto the anchor (the
   * base's `inline-flex`/`gap-2`/`whitespace-nowrap` lose to the tile's own classes through cn()).
   */
  const tile = (props: {
    key: string
    className: string
    href: string | null
    onSelect: () => void
    data: Record<string, string>
    pressed?: boolean
    children: React.ReactNode
  }) => {
    if (props.href == null) {
      return (
        <Button key={props.key} variant="bare" size="none" {...props.data} aria-pressed={props.pressed} onClick={props.onSelect} className={props.className}>
          {props.children}
        </Button>
      )
    }
    const onClick = (e: MouseEvent<HTMLAnchorElement>) => {
      if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
      e.preventDefault()
      props.onSelect()
    }
    return (
      <Button key={props.key} asChild variant="bare" size="none" className={props.className}>
        <Link href={props.href} rel={filterLinkRel(props.href)} prefetch={false} scroll={false} draggable={false} {...props.data} aria-current={props.pressed ? 'true' : undefined} onClick={onClick}>
          {props.children}
        </Link>
      </Button>
    )
  }

  return (
    // `relative` anchors the arrows, which sit OUTSIDE the scroller's edges (-left-8).
    // The home's pill row (`pills`, below 640px): the row bleeds to the screen edges (the #listings frame is `px-3`), and
    // its scroller keeps 6px above and below the pills — room for their lift, which the scroller's overflow would clip. The
    // root takes back the frame's 16px top, so that room is the whole gap to the header (the pills sit 6px under it).
    // Directed, this root is display:none on a phone (globals.css data-explorer-fold) and the folded row takes its place, so
    // these margins never move a result.
    // ⛔ BUILD 8 (owner-approved 2026-11-15, cook r08 home): it PINS under the header (`sticky` at the header's 56px + the
    // safe-area inset — the sort strip's own line, explorer-toolbar.tsx), opaque white, z-30 under the header's z-40, and
    // its 52px is the whole pinned row: the pills and 6px either side — no taller than they need ("keep the pinned chrome
    // as short as the design allows": 56 + 52 = 108px, where the mock pinned 116). It ends 12px over the next rung, so the
    // first lane starts 18px under the pills (the mock's 10 + 8). Its sticky box is the explorer's `data-ladder-head`, so it
    // lets go with the last lane (`stuck`'s note, above).
    <div
      ref={rootRef}
      data-category-rail=""
      data-stuck={pills && stuck ? '' : undefined}
      className={cn('relative', pills && 'max-sm:sticky max-sm:top-[calc(max(env(safe-area-inset-top),var(--safe-area-inset-top,0px))+3.5rem)] max-sm:z-30 max-sm:-mx-3 max-sm:-mt-4 max-sm:mb-3 max-sm:bg-background')}
    >
    {/* The pinned row's one hairline (build 8): the header draws none over the home lanes (header.tsx `headerLineOff`), so
        header and pills read as one top block, and this line under them shows only once the row has pinned. Paint only. */}
    {pills && <span aria-hidden className={cn('pointer-events-none absolute inset-x-0 bottom-0 z-10 h-px bg-border opacity-0 transition-opacity duration-150 sm:hidden', stuck && 'opacity-100')} />}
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
      /* ⚠️ role+label ON THE SCROLLER. A bare overflow-x div is an UNNAMED scrollable region:
         a screen-reader user arrives in a run of buttons with nothing saying what the run IS.
         `group`, not `toolbar` — these are filters, and toolbar semantics would also claim the
         arrow-key roving focus this rail does not implement. */
      role="group"
      aria-label={tr('Categories', 'Danh mục')}
      /* ⚠️ `auto-cols-max`, AND THE TILES CARRY THEIR OWN WIDTH — see TILE_W. A fixed fractional
         column would force the subcategory box to a tile's width, and the box has to be as wide as
         the chips it holds so the visitor swipes THROUGH them rather than into a second scroller.
         ⚠️ ONE ROW BELOW 640px, SIX UNIT ROWS FROM 640px, TWO FROM `md`. The unit rows are what let the
         640-767px opening screen be 2 rows (tiles spanning 3 units) and the rest 3 rows (spanning 2) in
         ONE scroller, with a constant rail height — see the flow cursor (`layout`). Below 640px the
         `max-sm:` overrides make it one compact row with no gaps or padding (owner, 2026-11-12: "go all").
         `grid-rows-1` is `repeat(1,minmax(0,1fr))`, and in this auto-height scroller an fr row with
         indefinite free space resolves to its tallest item's max-content (CSS Grid §12.7.1) — exactly
         `auto`, so the row is the 63px tile; the token form keeps it beside `grid-rows-6`.
         The home's pill row (`pills`): one flex line, pills 8px apart, from the 12px text edge to 8px before the More disc (PILL_ROW). */
      className={`grid grid-flow-col grid-rows-6 auto-cols-max gap-x-2 gap-y-0.5 overflow-x-auto overscroll-x-contain scrollbar-none snap-x py-1 max-sm:grid-rows-1 ${pills ? PILL_ROW : `${PHONE_GAP} max-sm:py-0`} max-sm:gap-y-0 md:grid-rows-2 md:gap-x-3 md:gap-y-2${oneRow ? ' rail-one-row' : ''}`}
      data-picked={oneRow && activeCategory !== 'all' ? '' : undefined}
    >
      {/* ⛔ NO "ALL" TILE (owner, 2026-09-18: "remove All category from both desktop and mobile").
          Clearing a category is still one tap — a category tile is a TOGGLE, `onCategory(isActive ?
          'all' : cat.slug)` — and `activeCategory === 'all'` remains the unfiltered state everywhere
          else; only its tile is gone. The subcategory plate keeps its own "All" chip, which resets
          the SUB filter and is a different control. */}
      {/* eno's own products — see the `shortcuts` prop note. A plain <Button>, like every other
          tile here: <Button asChild><Link> CONCATENATES the child's className without
          tailwind-merge, so the base `inline-flex` would beat `flex flex-col` and the base
          `[&_svg:not([class*='size-'])]:size-4` would shrink the 44px glyph. */}
      {shortcuts?.map((sc, si) => (
        <Button key={sc.key} variant="bare" size="none" data-shortcut={sc.key} onClick={() => onShortcut?.(sc)} className={tileClass(spanClasses[si], shortcutActive(sc))}>
          <span className={glyphBox(bigTile[si], shortcutActive(sc))}>
            {/* ⚠️ `sc.art` COMES FROM THE ALIASED SERVICES MODULE, so on a marketplace build it is
                not merely falsy — the string never enters the artifact at all, and the file it
                names is pruned from that image by the Dockerfile. The lucide fallback is what a
                tile without artwork still gets.
                ⛔ AND IT TAKES `selected` LIKE EVERY OTHER TILE. The first version hardcoded grey,
                inheriting `iconCls(false)` from the lucide line it replaced — which was invisible
                while the glyph was a line icon and obvious the moment it became colour artwork:
                filtering to e-Visa lit every category tile blue and left the e-Visa tile itself
                grey, on the two tiles that exist to sell the service. A `kind: 'filter'` shortcut
                is active when the rail's own category and subcategory match its href. */}
            {sc.art ? (
              /* eslint-disable-next-line @next/next/no-img-element -- same reasoning as CategoryArt */
              <img src={sc.art} alt="" aria-hidden width={184} height={184} draggable={false}
                fetchPriority="low" decoding="async"
                className={cn('shrink-0 select-none object-contain transition-[filter] duration-200', !shortcutActive(sc) && 'grayscale', iconCls(shortcutActive(sc)), pills && PILL_GLYPH)} />
            ) : (
              <CategoryIcon name={sc.icon} className={cn(iconCls(shortcutActive(sc)), pills && PILL_GLYPH)} />
            )}
          </span>
          <span className={cn('flex w-full flex-col items-center gap-0.5', pills && 'max-sm:w-auto')}>
            <span className={nameCls(false)}><TileLabel en={sc.name} vi={sc.nameVi} /></span>
          </span>
        </Button>
      ))}

      {categories.map((cat, ci) => {
        const isActive = activeCategory === cat.slug
        const at = shortcutCount + ci
        // A way IN, so its entry label: Teachers reads "Find a teacher" (nav audit N8, category-entry-label.ts).
        const label = categoryEntryLabel(cat)
        return (
          <Fragment key={cat.id}>
            {tile({
              key: `tile-${cat.slug}`,
              className: tileClass(spanClasses[at], isActive),
              href: hrefFor ? hrefFor(isActive ? null : { category: cat.slug }) : null,
              onSelect: () => onCategory(isActive ? 'all' : cat.slug),
              data: { 'data-cat': cat.slug },
              pressed: isActive,
              children: (
                <>
                  <span className={glyphBox(bigTile[at], isActive)}>
                    <CategoryTileGlyph slug={cat.slug} icon={cat.icon} className={cn(iconCls(isActive), glyphSize(bigTile[at]))} sizes={glyphSizes(bigTile[at])} selected={isActive} />
                  </span>
                  <span className={nameCls(isActive)}><TileLabel en={label.name} vi={label.nameVi} /></span>
                </>
              ),
            })}
            {/**
              * ⛔ THE SUBCATEGORIES SIT NEXT TO THEIR CATEGORY, FULL HEIGHT, INSIDE THE SAME SCROLLER
              * (owner, 2026-09-18: "subcategories will pop next to like brand subbrand but will take
              * all 2 rows to the right … and when swiped to 3 rail version … the subcat box will take
              * all 3 rows, both no dropdowns"). `[grid-row:1/-1]` is the WHOLE grid at every width, so
              * the box fills the rail's height in every state — from 640px including the 3-row state,
              * because the rail is six unit rows either way. ⛔ BELOW 640px THE WHOLE GRID IS THE ONE
              * ROW (owner, 2026-11-12: "go all"): the box sits directly right of the pressed tile and its
              * plate is capped at TWO chip rows that flow sideways, so opening a category does not
              * stretch the 63px rail (see the plate's note).
              * ⚠️ BEING A CHILD OF `categories.map` IS ALSO THE EDITION GATE: a box can only exist
              * beside a tile this edition renders, so `?category=<other edition's slug>` cannot open
              * one. That guard had to be written by hand while this lived below the grid.
              */}
            {isActive && plateOpen && (
              <div
                /**
                 * ⛔ EXPLICITLY PLACED, NOT FLOWED. `grid-row: 1 / -1` makes it the rail's full height
                 * in either breakpoint's row count, and an explicit `grid-column` puts it in the
                 * column AFTER the pressed tile's — auto-placement then flows every other tile
                 * around it, so no tile changes size or row and only the ones past the box move
                 * aside. The column index differs per breakpoint (a phone column below 640px holds one
                 * tile, a 640-767px one 2-3, a desktop one 2), which is why it arrives as three custom
                 * properties rather than a class: `--sub-col-p` <640px, `--sub-col-m` 640-767px,
                 * `--sub-col-d` from md.
                 */
                style={{ '--sub-col-p': layout.subCol.p, '--sub-col-m': layout.subCol.m, '--sub-col-d': layout.subCol.d } as CSSProperties}
                data-sub-plate=""
                className="[grid-row:1/-1] [grid-column:var(--sub-col-m)] max-sm:[grid-column:var(--sub-col-p)] md:[grid-column:var(--sub-col-d)] flex shrink-0 items-stretch gap-2 animate-in fade-in slide-in-from-left-2 duration-200"
              >
                {/* ⛔ `items-stretch` + the plate's `min-h-full`/`content-center` below are the fix for
                    "different categories have different-sized plates" (owner, 2026-10-16). The grey
                    box used to hug its chips and sit `items-center`, so a 3-chip category drew a short
                    box floating mid-rail and a 17-chip one a tall one — it resized on every category
                    tap. Stretched to the rail's height, every category's box is the same size; the row
                    cap below keeps its content from exceeding the tiles (which would grow the rail — see
                    that note). The divider stretches with it (was a fixed `h-12`). */}
                <span className="my-1 w-px shrink-0 self-stretch bg-border" aria-hidden="true" />
                {/* ⛔ ROW TRACKS ARE `min-content`, CAPPED AT SIX ON PHONE / FIVE ON DESKTOP (owner,
                    2026-09-18 "mobile 8 rows / desktop 5 rows", phone REVISED to SIX 2026-10-16).
                    `grid-rows-N` is `repeat(N,minmax(0,1fr))`, whose fr tracks collapse to content in an
                    auto-height box, so the box was exactly (filled rows × chip) tall — Jobs (3) a 3-row
                    box, Electronics a 5-row one, resizing per category. `[grid-template-rows:repeat(N,
                    min-content)]` still caps the column at N rows (grid-flow-col wraps after N), but with
                    `min-h-full` + `content-center` the box fills the rail's height and centres its chips.
                    ⚠️ THE PLATE SPANS `[grid-row:1/-1]`, so if its content is TALLER than the tiles it
                    GROWS the rail (fr tracks expand to a spanning item's max-content). That is why the
                    phone cap dropped 8→6: a full EIGHT-row column ≈250px > the ~201px tile rail, so a full
                    category's plate stayed taller than a sparse one — the owner's bug, which survived on
                    the phone until this. SIX rows (6×28 + 5×2 + 12 ≈ 190px) sit under the ~201px rail and
                    FIVE desktop rows (≈148px) under the ~150px rail, so at normal text sizes the tiles
                    always drive the height and every plate matches. ⚠️ TWO HONEST LIMITS: (1) the desktop
                    margin is only ~2px, so a much larger default font / OS text scaling can still push a
                    full plate past the tiles — it then GROWS (never clips), degrading to the old resize
                    only at extreme sizes; (2) fewer rows means WIDER plates — "All" + the teacher door are
                    cells too, so e.g. 17 subcategories (≈19 cells) wrap to ⌈19/6⌉=4 columns, not 3. The
                    extra width is swiped through (`auto-cols-max` + horizontal scroll), the trade for a
                    constant height. Re-measure the 190/201 headroom before changing the cap.
                    (The six-row cap and its 190/201 numbers are 640-767px since 2026-11-12.)
                    ⛔ BELOW 640px THREE ROWS IN A 100px BOX, THE MODEL PANEL'S (owner, 2026-11-17: "3 rows for subcats
                    and models"). It reverses the 11-12 two-row plate ("go all", which kept the plate 60px under the
                    63px one-row tile): 3×28 + 2×2 + 2×6 = 100px, `max-sm:min-h-[6.25rem]` so a sparse category's plate
                    (Jobs: All + the door) is the same box as Electronics' — the 10-16 rule — and the rail is the
                    plate's height while one is open, the tiles centred in it (`h-full justify-center`). On a phone
                    the rail only shows inside the control row's open panel (listings-explorer.tsx `oneRow`), where
                    the brand rail's model panel under it is the same 100px (model-cascade.tsx, brand-rail.tsx). The
                    chips flow sideways in three rows and the rail scrolls (Electronics' ~19 cells → 7 columns). */}
                <div role="group" aria-label={tr('Subcategories', 'Danh mục con')} className={cn('grid min-h-full grid-flow-col auto-cols-max content-center gap-x-1.5 gap-y-0.5 rounded-2xl p-1.5 [grid-template-rows:repeat(6,min-content)] max-sm:min-h-[6.25rem] max-sm:[grid-template-rows:repeat(3,min-content)] md:gap-y-0 md:py-1 md:[grid-template-rows:repeat(5,min-content)]', WELL)}>
                  {/* ⚠️ `flex items-center justify-start gap-0` OVERRIDES ui/button's base
                      `inline-flex … justify-center gap-2` — without `justify-start` the row would centre,
                      without `gap-0` the base 8px gap would double the icon/count margins. An empty
                      icon-slot spacer keeps "All" left-aligned with the chips below it (which carry an
                      icon); the count is pushed to the right edge (`ml-auto`) so every count lines up. */}
                  {/* The chips are LINKS like the tiles above (owner, 2026-11-07: right-click "Open link in new tab", Cmd/Ctrl
                      and middle click): each goes to this category with just that subcategory, and "All" to the category
                      alone; a plain click still filters in place. Without `hrefFor` they stay toggle buttons. */}
                  {tile({
                    key: 'sub-all',
                    className: cn('flex items-center justify-start gap-0', subChip(activeSubcategory === 'all')),
                    href: hrefFor ? hrefFor({ category: cat.slug }) : null,
                    onSelect: () => onSubcategory('all'),
                    data: {},
                    pressed: activeSubcategory === 'all',
                    children: (
                      <>
                        <span className="mr-2 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                        {tr('All', 'Tất cả')}
                        <CountChip pending={countsPending} count={subDim?.all} className="ml-auto pl-2" />
                      </>
                    ),
                  })}
                  {/* ⛔ NO "MORE" DROPDOWN. Every subcategory is a chip; the rail scrolls. */}
                  {subs.map((sub) => {
                    const subActive = activeSubcategory === sub.slug
                    return tile({
                      key: sub.slug,
                      className: cn('flex items-center justify-start gap-0', subChip(subActive)),
                      // The active chip links where a tap on it goes: back to the whole category.
                      href: hrefFor ? hrefFor(subActive ? { category: cat.slug } : { category: cat.slug, subcategory: sub.slug }) : null,
                      onSelect: () => onSubcategory(subActive ? 'all' : sub.slug),
                      data: { 'data-subcat': sub.slug },
                      pressed: subActive,
                      children: (
                      <>
                        {/* ⚠️ `flex items-center` CENTRES the icon on the label — it used to be an inline
                            `align-[-2px]` nudge that sat the glyph low ("icon below its text", owner
                            2026-10-16). `justify-start gap-0` override ui/button's base (see the All chip).
                            At 14px the baked display stroke goes wispy — re-tier the ink line to the UI
                            weight (icon-language §2). */}
                        <CategoryIcon name={sub.icon} stroke={STROKE_UI} selected={subActive} className="mr-2 h-3.5 w-3.5 shrink-0" />
                        <Bilingual en={sub.name} vi={sub.nameVi || sub.name} />
                        <CountChip pending={countsPending} count={subCount(sub.slug)} className="ml-auto pl-2" />
                      </>
                      ),
                    })
                  })}
                  {/* ⛔ TEACHERS: THE PLATE'S LAST CHIP IS THE WAY IN — the teacher sign-up form on its own host (owner,
                      2026-10-09: "on home page add a button here as subcat that will redirect to teacher.eno.vn to create
                      their profile"). So the plate shows for teachers even with no subcategory offered (the condition
                      above). A LINK, not a filter: an <a> with no pressed state, the chip's look in the action colour.
                      `size-3.5` on the glyph keeps ui/button's size-4 inflation off it (CLAUDE.md).
                      JOBS carries the same door, last (owner, 2026-10-12 — TEACHER_DOOR_CATEGORIES): a teacher browsing
                      work had posted themselves as a job ad. */}
                  {TEACHER_DOOR_CATEGORIES.includes(cat.slug) && !noTeacherDoor && (
                    <Button variant="bare" size="none" asChild className={cn('flex items-center justify-start gap-0', subChip(false), 'text-accent-foreground hover:text-accent-foreground')}>
                      {/* A teacher who already has a profile: theirs, on this host (owner, 2026-10-09 — "apply recommended"). */}
                      {teacherProfile ? (
                        <a href={localizedHref('/teachers/edit', lang)} data-cross-link="teacher-profile-edit">
                          <UserRound className="mr-2 size-3.5 shrink-0" aria-hidden />
                          {tr('Your teacher profile', 'Hồ sơ giáo viên của bạn')}
                        </a>
                      ) : teacherDraft ? (
                        // An unfinished one, saved to this account (owner, 2026-10-11): back into it, on THIS host.
                        <a href={localizedHref('/teachers/join', lang)} data-cross-link="teacher-profile-continue">
                          <UserRound className="mr-2 size-3.5 shrink-0" aria-hidden />
                          {tr('Continue your teacher profile', 'Tiếp tục hồ sơ giáo viên')}
                        </a>
                      ) : (
                        <a href={teacherJoinUrl()} data-cross-link="teacher-profile" onClick={(e) => keepTeacherJoinInApp(e, lang)}>
                          <Plus className="mr-2 size-3.5 shrink-0" aria-hidden />
                          {tr('Create a teacher profile', 'Tạo hồ sơ giáo viên')}
                        </a>
                      )}
                    </Button>
                  )}
                </div>
              </div>
            )}
          </Fragment>
        )
      })}

      {/* Free / Wanted intent tiles — mirror the home grid so no shortcut goes missing
          in the results view. Separated from the categories by a hairline so it reads as
          a distinct "intent" group; each toggles the listingType filter. */}
      {intents && intents.length > 0 && (
        <>
          {/* ⚠️ NO VERTICAL HAIRLINE HERE ANY MORE: in the grid it would claim a whole column. The
              intent tiles simply follow the categories, as 58's grid runs its entries together. */}
          {intents.map((s, i) => {
            const active = activeType === s.type
            return (
              tile({
                key: s.type,
                className: tileClass(spanClasses[shortcutCount + categories.length + i], active),
                // The intent is a toggle too (onIntent clears the active one), so its href follows it.
                href: hrefFor ? hrefFor(active ? null : { type: s.type }) : null,
                onSelect: () => onIntent?.(s.type),
                data: { 'data-intent': s.type },
                // ⚠️ `pressed` only reaches a LINK's aria-current: the button form never carried
                // aria-pressed on an intent tile, and still does not.
                pressed: hrefFor ? active : undefined,
                children: (
                  <>
                    {/* Sized by ITS OWN index like every other tile, never a hardcoded box — an intent
                        tile on the first screen is as big as a category tile there. */}
                    <span className={glyphBox(bigTile[shortcutCount + categories.length + i], active)}>
                      <CategoryTileGlyph slug={s.type} icon={s.icon} className={cn(iconCls(active), glyphSize(bigTile[shortcutCount + categories.length + i]))} sizes={glyphSizes(bigTile[shortcutCount + categories.length + i])} selected={active} />
                    </span>
                    <span className={nameCls(active)}><TileLabel en={s.name} vi={s.nameVi} /></span>
                  </>
                ),
              })
            )
          })}
        </>
      )}
    </div>
      <ScrollArrows canLeft={canLeft} canRight={canRight} page={page} arrowTop={arrowTop} tight />
      {/**
        * The touch affordance: on a phone the ScrollArrows above never render (`pc:` = ≥1024px AND a
        * fine pointer), so nothing said the rail continues — the owner asked for "a pleasant arrow
        * here on the right side to indicate users can swipe to get more categories". It shows only
        * while there IS more to the right, which is the same `canRight` the arrows use, so it
        * disappears at the end of the rail instead of lying.
        * ⛔ A REAL BUTTON, NOT A `pointer-events-none` HINT (UX3 NAV-4, nav audit N5). The plate looks like a
        * control and people tap it; the tap went THROUGH to the tile underneath — measured on production,
        * a deep-linked results page switched the category to Mẹ & Bé → "0 kết quả" (prod-signpost-tap-
        * result-0-results). It now scrolls the rail by the desktop arrows' own step (`page(1)`, 85%), the
        * same thing their "Scroll right" does. `tap-44` gives the 32px disc a 44px hit area; the look is
        * unchanged. A swipe that STARTS on the disc no longer pans the rail — the rest of the rail does.
        * ⛔ BELOW 640px ONLY AS A FALLBACK (owner, 2026-11-12: "go all" — no More arrow on the one compact row; the
        * tile the right edge clips is the swipe cue there, and PHONE_GAP keeps one clipped at every common phone
        * width). Where the edge still lands between tiles at rest — odd widths like 280, 464 or 552px (review round
        * 4) — `edgeClip` reads false and the arrow comes back, so a phone never shows whole tiles with nothing saying
        * there are more. It still shows from 640px until `pc:`.
        * ⛔ ON THE HOME'S PILL ROW IT IS ALWAYS THE CUE (owner-approved 2026-11-15 (build 8), cook r08 home: "the strip ends on
        * whole pills and the rail's own More disc"; it reverses there "below 640px only as a fallback" and build 7's "a cut
        * pill whose word shows is the cue"): a 40px grey disc with an ink arrow — the same disc every lane's See all is
        * (shelf.tsx LANE_SEE_ALL) — on the 12px edge, centred on the pills, 8px after the scroller
        * (PILL_ROW). It is in the server's HTML (`measured`), and a tap brings the cut pill to the start (`pagePills`). At the
        * row's end (`canRight` false) it goes, as everywhere.
        * display:none takes it out of the tab order too, which costs nothing: every tile is a real
        * link/button and a focused one scrolls into view.
        */}
      {(canRight || (pills && !measured)) && (
        <IconButton
          size="sm"
          onClick={() => (pills && window.matchMedia?.('(max-width: 639.98px)').matches ? pagePills() : page(1))}
          aria-label={tr('More', 'Xem thêm')}
          // ⚠️ 12px BELOW CENTRE (UI climb 2026-11-05): at dead centre the 32px disc sat on the end of the top row's third label ("Electronics").
          // Here it lands in the gap beside the second row's art, and it is solid: a glass disc over a label read as a layout bug.
          // On the one-row phone rail (the fallback above) it centres on the 44px glyph discs instead; on the home's pill row
          // (`pills`) it is the 40px grey disc on the 12px edge, centred on the pills (build 8). Until measured it shows on a
          // phone only (`sm:hidden`), where the scroller ends 8px before it.
          className={cn(
            'absolute right-0 top-[calc(50%+0.75rem)] z-10 -translate-y-1/2 border border-border bg-popover text-body max-sm:top-[calc(50%-0.594rem)] pc:hidden',
            pills ? cn('max-sm:right-3 max-sm:top-1/2 max-sm:size-10 max-sm:border-0 max-sm:bg-tint max-sm:text-foreground max-sm:active:bg-line-strong', !measured && 'sm:hidden') : edgeClip && 'max-sm:hidden',
          )}
        >
          {/* ⛔ STATIC — the owner removed the drift the moment they saw it ("remove animation from
              right arrow"). The pill row's disc draws the lanes' arrow (build 8). */}
          <ChevronRight className={cn('h-5 w-5', pills && 'max-sm:hidden')} strokeWidth={STROKE_UI} />
          {pills && <ArrowRight className="hidden size-4.5 max-sm:block" strokeWidth={STROKE_UI} />}
        </IconButton>
      )}

    </div>
  )
}
