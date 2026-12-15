'use client'

import { useContext, useSyncExternalStore, type ReactNode } from 'react'
import { PhoneHint } from '@/hooks/phone-hint'
import { useLanguage, Tr } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { PILL_BOX, PILL_ON, PILL_REST } from '@/components/ui/chip-style'
import { Toggle } from '@/components/ui/toggle'
import { CollapsiblePanel, CollapsibleTrigger } from '@/components/ui/collapsible'
import { ChevronDown, LayoutGrid, Plus, UserRound } from '@/components/ui/icons'
import { CategoryIcon } from './category-icons'
import { offeredCategories, offeredIntents, offeredSubcategories } from './count-chip'
import { STROKE_UI } from '@/lib/icon-tokens'
import { cn } from '@/lib/utils'
import { TEACHER_DOOR_CATEGORIES } from '@/lib/teachers/constants'
import { teacherJoinUrl } from '@/lib/teachers/host'
import { categoryEntryLabel } from '@/lib/category-entry-label'
import { localizedHref } from '@/lib/lang-pinned'
import { keepTeacherJoinInApp } from '@/components/teachers/teacher-join-click'
import type { SerializedCategory } from '@/lib/types'
// Type only — erased at compile, so the module's Prisma/`server-only` chain never reaches the client.
import type { FacetCounts } from '@/lib/facet-counts'

/**
 * THE CATEGORY LADDER, COLLAPSED TO ONE ROW — the phone feed once the reader has asked it something.
 *
 * ⛔ OWNER DECISION (mobile audit, 2026-09-24): "Collapse to one compact row". Measured at 390×844 on
 * production: with a search or a filter applied, the first result sat at y=681 (search) and y=535
 * (home), under a two-to-three-row category tile grid (~263px) and a brand-logo rail (~112px) — about
 * 80% of the first screen was controls, and a "no results" answer sat below the fold. Once the feed
 * is DIRECTED those tiles have done their job; the answer is what the reader came for.
 *
 * ⛔ EXCEPT A SEARCH WITH NO CATEGORY PICKED, ON A PHONE (owner-approved 2026-11-14, cook r06 goods): there this row is not drawn —
 * the scope chip joins the sticky filter row (ScopeChip, below) and the quick chips are what it opens.
 * ⛔ …AND A CATEGORY FEED, ON A PHONE (owner, 2026-11-16, hub Q17; cook r12 R1): a category (or a subcategory) picked is not drawn
 * as this row either — the chip names the deepest rung there ("Electronics ⌄", ScopeChip `label`) and the subcategory chips wait
 * in the ladder it opens. ⛔ Since 2026-11-17 EVERY phone feed (owner: "make sure mobile top navigation is consistent"): words or
 * a brand inside a category, a model, and Teachers and Jobs, whose teacher door now follows the chip in the strip
 * (TeacherDoorChip). This row is left to a phone storefront's directed grid and to widths from sm.
 * WHAT THE ROW HOLDS (one line, horizontally scrollable, nothing wraps):
 *   · the SCOPE button first — the current category (or "All categories"), highlighted, with a
 *     chevron: tap it and the full ladder (tile grid + brands) opens below it, tap again and it folds
 *     back. It is a Base UI Collapsible trigger, so aria-expanded / aria-controls come from the library.
 *   · then the NEXT RUNG, as chips: the active category's subcategories when it has any, otherwise
 *     the categories themselves and the intent shortcuts (Free, Wanted, Wholesale). One tap narrows,
 *     exactly as the same chip does in the full rail.
 * ⚠️ eno's own DESK shortcuts are not offered here: the list is empty on both editions (taxonomy.ts,
 * 2026-09-13), and the expanded ladder still carries the slot if it ever fills again.
 *
 * ⚠️ NO MOTION ON THE COLLAPSE ITSELF. It happens on the tap that directs the feed — a search, a
 * category, a filter — i.e. tens of times a session, which is exactly where an animation reads as
 * the interface being slow (Emil's frequency rule). Only the chevron turns, which says "this opens".
 */
export function LadderCompactRow({
  categories,
  activeCategory,
  activeSubcategory,
  onCategory,
  onSubcategory,
  intents,
  activeType,
  onIntent,
  expanded,
  facets,
  subcategoryCounts = {},
  teacherProfile = false,
  teacherDraft = false,
}: {
  categories: SerializedCategory[]
  activeCategory: string
  activeSubcategory: string
  onCategory: (slug: string) => void
  onSubcategory: (slug: string) => void
  intents?: { type: string; name: string; nameVi: string; icon: string }[]
  activeType?: string
  onIntent?: (type: string) => void
  /** Is the full ladder open below this row? The chips give way to it while it is. */
  expanded: boolean
  /** The feed's chip counts and legacy subcategory counts — the same two the full rail reads. */
  facets?: FacetCounts
  subcategoryCounts?: Record<string, number>
  /** The viewer already has a teacher profile: the teachers row's first chip opens it instead of the sign-up form. */
  teacherProfile?: boolean
  /** An unfinished teacher profile is saved to this account: the chip continues it (category-rail.tsx, the same rule). */
  teacherDraft?: boolean
}) {
  const { lang, tr } = useLanguage()
  // tr(name, nameVi): the authored Vietnamese for vi, a translation of the English for the nine others
  // (it used to hand the Vietnamese to <Tr>, which machine-translated Vietnamese into Vietnamese).
  const label = (x: { name: string; nameVi?: string | null }) => tr(x.name, x.nameVi || x.name)
  /**
   * ⛔ THE SAME OFFER AS THE FULL RAIL (E-TILES, 2026-09-29): an empty category, subcategory or intent is
   * not a chip here either. This row used to list EVERY subcategory — eleven for Rentals at 390px, most
   * of them empty, beside the four the desktop plate offers for the same feed. The rules are shared
   * with CategoryRail (count-chip.tsx), so the two ladders cannot offer different sets.
   */
  const shown = offeredCategories(categories, facets, activeCategory)
  const shownIntents = offeredIntents(intents, facets, activeType)
  // ⚠️ ONLY A CATEGORY THIS EDITION SHOWS. `?category=<slug>` can name one from the other edition;
  // the rail guards the same way (its subcategory plate lives inside `categories.map`).
  const active = categories.find((c) => c.slug === activeCategory) ?? null
  const subs = active ? offeredSubcategories(active.slug, facets, subcategoryCounts, activeSubcategory).subs : []
  // Teachers keep the SUBCATEGORY shape even with none offered — "All" and the way in — exactly as the rail's plate does
  // (category-rail.tsx `plateOpen`); otherwise the link sank to the end of every category chip, in a "Categories" group
  // (pill verification, 2026-10-09).
  // The teacher form's door: Teachers and Jobs (TEACHER_DOOR_CATEGORIES — owner, 2026-10-12, for Jobs). Both keep the
  // subcategory shape with none offered, so the door never sinks into the category list.
  const teacherDoor = !!active && TEACHER_DOOR_CATEGORIES.includes(active.slug)
  const subRow = subs.length > 0 || teacherDoor

  // One chip look for every rung — the browse chip (ui/chip-style PILL_*, owner 2026-10-18: one chip style), the same
  // 36px pill as the facet pills directly below, with an invisible 44px hit area (`tap-44`, which the
  // scroller's `py-1` leaves room for); pressed = the SELECTED GREY (owner, 2026-11-17: "Grey everywhere" — it was the ink
  // fill from 11-14, the brand tint before), its glyph in the label's ink (`icon-own-ink`).
  const chipCls = cn(
    PILL_BOX,
    PILL_REST,
    'shrink-0 whitespace-nowrap transition-[background-color,color,scale] duration-150 ease-[var(--ease-out-strong)] active:scale-[0.97] motion-reduce:transition-none',
    'data-pressed:border-transparent data-pressed:bg-line-strong data-pressed:text-foreground icon-own-ink',
  )

  return (
    <div className="flex items-center gap-2" data-slot="ladder-compact-row">
      {/* The look lives on the <Button> itself, not on the trigger: a render child's className is
          concatenated, not merged, so only the primitive's own className beats its base classes
          (CLAUDE.md — the same shape custom-select.tsx uses). */}
      <CollapsibleTrigger
        // The folded ladder's one pill names what is chosen, so it wears the chosen look: the selected grey (owner, 2026-11-17:
        // "Grey everywhere" — it was the ink fill from 11-14, the brand tint before). Its glyph is the plain line in the
        // label's ink.
        render={<Button variant="bare" size="none" className={cn(PILL_BOX, PILL_ON, 'shrink-0 gap-1.5 pl-3 pr-2.5')} />}
      >
        {active
          ? <CategoryIcon name={active.icon} stroke={STROKE_UI} className="h-4 w-4 shrink-0" />
          : <LayoutGrid className="h-4 w-4 shrink-0" aria-hidden />}
        <span className="max-w-[10rem] truncate">
          {active ? label(active) : tr('All categories', 'Tất cả danh mục')}
        </span>
        <ChevronDown
          aria-hidden
          className={cn('h-4 w-4 shrink-0 transition-transform duration-200 ease-[var(--ease-out-strong)] motion-reduce:transition-none', expanded && 'rotate-180')}
        />
      </CollapsibleTrigger>

      {!expanded && (
        <div
          role="group"
          aria-label={subRow ? tr('Subcategories', 'Danh mục con') : tr('Categories', 'Danh mục')}
          // Bleeds to the page's right gutter so the last chip is cut by the screen edge, not by an
          // invisible box — which is what says "this row scrolls".
          // `-my-1 py-1`: room inside the scroller's clip for the chips' 44px hit area, without moving the row.
          className="-my-1 -mr-3 flex min-w-0 flex-1 items-center gap-1.5 overflow-x-auto overscroll-x-contain scrollbar-none py-1 pr-3 sm:-mr-6 sm:pr-6"
        >
          {subRow ? (
            <>
              {/* ⛔ TEACHERS: THE WAY IN, FIRST in this row (owner, 2026-10-09: "add a button here as subcat that will
                  redirect to teacher.eno.vn to create their profile" — and "apply recommended": first, so a phone shows it
                  without a swipe). The rail plate's last chip in this row's pill look. A link: no pressed state; in the
                  app it stays in the app (keepTeacherJoinInApp); a teacher who already has a profile gets theirs. JOBS carries the
                  same door, first too (owner, 2026-10-12 — TEACHER_DOOR_CATEGORIES). */}
              {teacherDoor && <TeacherDoorChip className={chipCls} teacherProfile={teacherProfile} teacherDraft={teacherDraft} />}
              <Toggle pressed={activeSubcategory === 'all'} onPressedChange={() => onSubcategory('all')} className={chipCls}>
                {tr('All', 'Tất cả')}
              </Toggle>
              {subs.map((sub) => {
                const on = activeSubcategory === sub.slug
                return (
                  <Toggle key={sub.slug} pressed={on} onPressedChange={() => onSubcategory(on ? 'all' : sub.slug)} className={chipCls}>
                    {label(sub)}
                  </Toggle>
                )
              })}
              {/* ⚠️ AN APPLIED INTENT STAYS VISIBLE (and clearable) HERE TOO: Free + a category with
                  subcategories would otherwise filter the feed by something this row never shows. */}
              {intents?.filter((it) => it.type === activeType).map((it) => (
                <Toggle key={it.type} pressed onPressedChange={() => onIntent?.(it.type)} className={chipCls}>
                  {label(it)}
                </Toggle>
              ))}
            </>
          ) : (
            <>
              {shown.map((cat) => {
                const on = cat.slug === activeCategory
                return (
                  <Toggle key={cat.slug} pressed={on} onPressedChange={() => onCategory(on ? 'all' : cat.slug)} className={chipCls}>
                    {/* A way in, so its entry label, like the rail tile it folds from: Teachers reads "Find a
                        teacher" (category-entry-label.ts). The pill above names the ACTIVE filter, so it keeps
                        the category's own name, as the result line does. */}
                    {label(categoryEntryLabel(cat))}
                  </Toggle>
                )
              })}
              {shownIntents?.map((it) => (
                <Toggle key={it.type} pressed={activeType === it.type} onPressedChange={() => onIntent?.(it.type)} className={chipCls}>
                  {label(it)}
                </Toggle>
              ))}
            </>
          )}
        </div>
      )}
    </div>
  )
}

/**
 * ⛔ THE TEACHER FORM'S DOOR AS A CHIP (owner, 2026-10-09: "add a button here as subcat that will redirect to teacher.eno.vn to
 * create their profile" — first, so a phone shows it without a swipe; Jobs too since 2026-10-12, TEACHER_DOOR_CATEGORIES). The
 * compact row leads its chips with it; on a phone feed it follows the category chip in the control row (listings-explorer.tsx
 * `oneRow`, owner 2026-11-17), still on the first screen. A link: no pressed state; in the app it stays in the app
 * (keepTeacherJoinInApp); a teacher who already has a profile gets theirs. `className` is the host row's chip look.
 */
export function TeacherDoorChip({ className, teacherProfile, teacherDraft }: {
  className: string
  teacherProfile: boolean
  teacherDraft: boolean
}) {
  const { lang, tr } = useLanguage()
  return (
    <Button variant="bare" size="none" asChild className={cn(className, 'inline-flex items-center gap-1 text-accent-foreground')}>
      {teacherProfile ? (
        <a href={localizedHref('/teachers/edit', lang)} data-cross-link="teacher-profile-edit">
          <UserRound className="size-4 shrink-0" aria-hidden />
          {tr('Your teacher profile', 'Hồ sơ giáo viên của bạn')}
        </a>
      ) : teacherDraft ? (
        <a href={localizedHref('/teachers/join', lang)} data-cross-link="teacher-profile-continue">
          <UserRound className="size-4 shrink-0" aria-hidden />
          {tr('Continue your teacher profile', 'Tiếp tục hồ sơ giáo viên')}
        </a>
      ) : (
        <a href={teacherJoinUrl()} data-cross-link="teacher-profile" onClick={(e) => keepTeacherJoinInApp(e, lang)}>
          <Plus className="size-4 shrink-0" aria-hidden />
          {tr('Create a teacher profile', 'Tạo hồ sơ giáo viên')}
        </a>
      )}
    </Button>
  )
}
/**
 * The door's look in the phone control row: the filled strip's resting grey, written out rather than through `pill-rest` — the
 * strip's rule greys a resting pill's glyph (`--ink-3`, globals.css), and the door's + is part of its blue label, a link.
 */
export const TEACHER_DOOR_STRIP = cn(PILL_BOX, 'border border-transparent bg-muted hover:bg-secondary active:bg-secondary shrink-0 whitespace-nowrap')

/**
 * THE LADDER'S SLOT: the full rails (children) as they always were, or — collapsed — the compact row
 * with the same rails behind it.
 * ⚠️ UNCOLLAPSED IT IS A FRAGMENT, so the rails stay DIRECT children of the explorer's `space-y-4`
 * stack exactly as before: home, desktop and every undirected state render byte-for-byte what they did.
 * ⚠️ COLLAPSED, THE RAILS ARE NOT MOUNTED UNTIL OPENED (the Collapsible panel unmounts when closed):
 * the brand rail fetches /api/brands on mount, and a folded ladder should cost the directed feed
 * nothing. Opening mounts them, so the category rail's own "scroll the active tile into view" runs
 * against a visible rail.
 * The panel fades in on open (150ms, opacity only; none under reduced motion) and leaves at once:
 * the chips take its place in the same commit, so a fade-out would stack the two.
 * ⚠️ NO COLLAPSIBLE ROOT OF ITS OWN SINCE 2026-11-14 (cook r06 goods): the explorer's `[data-ladder]` IS the root, in every
 * state (listings-explorer.tsx), so a trigger elsewhere in the ladder — the goods search's scope chip at the head of the
 * sticky filter row (<ScopeChip>) — reaches the same open state. A bare fragment here: the row and the panel stay where
 * they always were in the stack, and the open state is the root's (`ladderOpen`).
 */
export function LadderSlot({
  collapsed,
  row,
  children,
}: {
  collapsed: boolean
  row: ReactNode
  children: ReactNode
}) {
  // `.ladder-row-reserve` — display:none, EXCEPT on a phone whose pre-paint script marked a link the explorer will fold
  // (html[data-explorer-fold], explorer-url.ts): there it holds the folded row's height open while the rails it replaces
  // are hidden, so the first frame is the folded page and the fold itself moves nothing (all21 phone hunt #1, 2026-11-09).
  if (!collapsed) return <><div aria-hidden className="ladder-row-reserve" />{children}</>
  return (
    <div>
      {row}
      <CollapsiblePanel className={LADDER_PANEL}>
        {children}
      </CollapsiblePanel>
    </div>
  )
}

/** The folded ladder's panel: the full rails, faded in on open (150ms, opacity only). Shared by the compact row's slot and the
 *  goods search's panel under the filter row (listings-explorer.tsx `oneRow`), which drops the `mt-4` (the stack's gap). */
export const LADDER_PANEL = 'mt-4 space-y-4 transition-opacity duration-150 ease-out-strong data-starting-style:opacity-0 motion-reduce:transition-none'

/**
 * ⛔ THE GOODS SEARCH'S SCOPE CHIP (owner-approved 2026-11-14, cook r06 goods — it reverses this file's "WHAT THE ROW HOLDS: the
 * scope button, then the NEXT RUNG as chips", owner 2026-09-24 "Collapse to one compact row", for one state). On a phone, a
 * search with no category picked (listings-explorer.tsx `oneRow`) has ONE control row: this chip first, then Sort and the
 * filter pills — the sticky filter row (SortStrip `phoneScope`); since build 7 (owner-approved 2026-11-15, cook r07 goods) the
 * view circle leads the row, right before this chip (SortStrip `phoneView`). The quick category and intent chips are not drawn there:
 * they are what this chip opens (the full ladder, in the panel right under the row). ⛔ Since 2026-11-16 (owner, hub Q17) a
 * category feed draws it too, naming the category (`label`); since 2026-11-17 every phone feed does (owner: "make sure mobile
 * top navigation is consistent"), naming the deepest rung — the brand, the model.
 * A plain chip like its neighbours (ui/chip-style PILL_* — the field grey of the filled strip since 2026-11-16, hub Q15; ink
 * label): "All categories" is not a choice the reader made, so it is not the selected grey (PILL_ON) the compact row's scope pill
 * wears (owner, 2026-11-17: "Grey everywhere" — it was the ink fill). Words and a chevron only — the
 * row's one glyph family (no grid glyph). A Base UI Collapsible trigger: aria-expanded and aria-controls come from the
 * library, from the root on `[data-ladder]`. `relative tap-44`: 36px seen, 44 to the thumb (the row's `py-1` leaves room).
 */
export function ScopeChip({ expanded, label }: {
  expanded: boolean
  /**
   * ⛔ The category feed's chip (owner, 2026-11-16, hub Q17; every phone feed since 2026-11-17 — listings-explorer.tsx
   * `oneRow`): the deepest rung picked — the category's own name ("Electronics"), the subcategory's, the brand's ("Apple"), the
   * model — already translated. A plain chip still — the field grey of the filled strip it sits in (hub Q15): the words say what
   * is picked. `max-w-[10rem] truncate`, the compact row's own cap. Omitted: "All categories".
   */
  label?: string
}) {
  const { tr } = useLanguage()
  return (
    <CollapsibleTrigger
      data-scope-chip=""
      // The look on the <Button> itself (a render child's className is concatenated, not merged — CLAUDE.md).
      render={<Button variant="bare" size="none" className={SCOPE_CHIP} />}
    >
      {label ? <span className="max-w-[10rem] truncate">{label}</span> : tr('All categories', 'Tất cả danh mục')}
      <ChevronDown aria-hidden className={cn(SCOPE_CHEVRON, expanded && 'rotate-180')} />
    </CollapsibleTrigger>
  )
}
const SCOPE_CHIP = cn(PILL_BOX, PILL_REST, 'shrink-0 gap-1.5 whitespace-nowrap')
const SCOPE_CHEVRON = 'size-4 shrink-0 transition-transform duration-200 ease-out-strong motion-reduce:transition-none'

/**
 * The scope chip's place on a COLD search link's first frame (the ISR home under the pre-paint mask, before the explorer has
 * folded): `.scope-chip-reserve` is display:none, except on a phone whose pre-paint script folds a link with no category
 * (globals.css, the goods cold-link rules) — there it holds the chip's exact width, invisible, at the head of the strip, so
 * when the fold draws the real chip in its place the pills after it do not move. The SAME box as <ScopeChip> (its classes,
 * words and chevron, through the same primitive), so the two can never differ in width, in either language. Decorative:
 * aria-hidden, a span, never focusable.
 */
export function ScopeChipReserve() {
  const { tr } = useLanguage()
  return (
    <Button asChild variant="bare" size="none" className={cn(SCOPE_CHIP, 'scope-chip-reserve')}>
      <span aria-hidden>
        {tr('All categories', 'Tất cả danh mục')}
        <ChevronDown aria-hidden className={SCOPE_CHEVRON} />
      </span>
    </Button>
  )
}

/**
 * Is the viewport at least `md` (768px) — the breakpoint where the category rail itself switches from
 * its phone layout to its desktop one? The compact row is a PHONE answer; desktop keeps the full rail.
 * ⚠️ "DESKTOP" ON THE SERVER AND ON THE HYDRATING RENDER, and that cannot mismatch: the explorer's
 * filters are applied from the URL in effects, so the directed state this gates never exists in the
 * server HTML or in the hydration pass. The real value arrives with the first client commit.
 * ⚠️ `addListener` fallback: Safari ≤13 has no `addEventListener` on MediaQueryList (ui/tooltip.tsx
 * records the white screen that throw would cause).
 */
const MD_UP = '(min-width: 768px)'
function subscribeMdUp(onChange: () => void) {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return () => {}
  const mql = window.matchMedia(MD_UP)
  if (typeof mql.addEventListener === 'function') {
    mql.addEventListener('change', onChange)
    return () => mql.removeEventListener('change', onChange)
  }
  mql.addListener(onChange)
  return () => mql.removeListener(onChange)
}
const getMdUp = () => (typeof window !== 'undefined' && typeof window.matchMedia === 'function' ? window.matchMedia(MD_UP).matches : true)
export function useMdUp(): boolean {
  const phoneHint = useContext(PhoneHint)
  return useSyncExternalStore(subscribeMdUp, getMdUp, () => !phoneHint)
}
