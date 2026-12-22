'use client'

import { Suspense, useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from 'react'
import { ChevronsUpDown, ChevronDown } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { retryingLazy, sheetTriggerHandlers, useSheetHistory, useSheetSurface } from '@/components/ui/picker-sheet-kit'
import { cn } from '@/lib/utils'
import type { OptionSheetProps } from './custom-select-sheet'

/** Above this many options the picker becomes type-to-filter (owner, 2026-07-22:
 *  "dropdowns with more than 5 options should have type and search"). Five is the point
 *  where scanning stops being instant and a scroll appears on a phone. */
export const SEARCHABLE_FROM = 6

export interface SelectOption {
  value: string
  label: string
  /** ⚠️ OPTIONAL SECOND LINE, and it is for DISAMBIGUATION, not decoration. Added for the payout
   *  bank picker, where the label a seller recognises ("SCB") is not enough to tell it apart from
   *  the one below it ("SaigonBank") — those are two different banks whose short names collide and
   *  whose legal names ("Ngân hàng TMCP Sài Gòn" vs "…Sài Gòn Công Thương") do not. Picking the
   *  wrong one does not error; it produces a QR that scans and pays a different institution.
   *  ⚠️ Only reach for it when the label alone is genuinely ambiguous. A description on every row
   *  doubles the height of the menu and makes the list harder to scan, not easier. */
  description?: string
  /** ⚠️ OPTIONAL GROUP HEADING (teacher onboarding redesign, 2026-10-08 — the teachers' "Can teach in" pill, whose
   *  65 places mix cities, HCMC districts and provinces). Consecutive options with the same `group` render under one
   *  heading — Base UI's own Select.Group / Combobox.Group with their GroupLabel, so each run is a named
   *  role="group" — and typing keeps the heading of every group that still matches. An option with no `group`
   *  stands in an unlabelled run (the "All" row). Unset everywhere else, so every other picker renders as before. */
  group?: string
  /** ⚠️ OPTIONAL COUNT, DRAWN AFTER THE LABEL ("District 7 · 2") AND NEVER SEARCHED (gate review, 2026-10-08). Inside
   *  `label` a count is part of what type-to-filter matches (Base UI filters on `label`, and Select's typeahead too),
   *  so typing "1" to find District 1 also found every place whose COUNT holds a 1 — and HCMC's districts are named by
   *  number. The facet menus pass it here; the row reads exactly as it did. */
  count?: string
}

/** A run of consecutive options under one heading (`label` undefined = no heading). */
export type OptionGroup = { label: string | undefined; items: SelectOption[] }

/** The options as consecutive runs of the same `group`, in order — or null when no option has a group (the flat
 *  list every picker has always drawn). The run objects hold the SAME option objects as `options`, so the
 *  Combobox's selected value (found in `options`) is still one of its items by identity. */
export function groupRuns(options: SelectOption[]): OptionGroup[] | null {
  if (!options.some((o) => o.group)) return null
  const runs: OptionGroup[] = []
  for (const o of options) {
    const last = runs[runs.length - 1]
    if (last && last.label === o.group) last.items.push(o)
    else runs.push({ label: o.group, items: [o] })
  }
  return runs
}

/** A group's heading — the same quiet sentence-case label the Filter panel puts over its facets (no tracked capitals:
 *  owner-approved 2026-11-14, the redesign's sentence case). */
export const GROUP_LABEL = 'px-3 pb-1 pt-2.5 text-2xs font-bold text-muted-foreground'

/** ⚠️ DIACRITIC- AND CASE-BLIND, BECAUSE NOBODY TYPES THE ACCENTS. Someone looking for "Ngân hàng
 *  TMCP Á Châu" types "ngan hang a chau". NFD splits each letter from its combining mark and the
 *  range strip removes the marks.
 *  ⚠️ `đ` HAS NO COMBINING FORM and survives NFD untouched, so it is mapped by hand — without that
 *  line "ngan hang dai chung" and "dong a" both miss banks that are right there.
 *  ⚠️ THIS IS ONLY USED WHEN AN OPTION CARRIES A `description` (see the filter below). Base UI's
 *  own filter is already accent-insensitive (`sensitivity: 'base'`); what it cannot do is see a
 *  field it was never given. */
export const fold = (s: string) =>
  s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase()

/** The row's text. Two lines when the option carries a description, one when it does not — so
 *  every existing call site renders exactly as before. A `count` follows the label as " · n". */
export function OptionLabel({ label, description, count }: { label: string; description?: string; count?: string }) {
  const counted = count != null ? <>{label} · {count}</> : label
  if (!description) return <span className="min-w-0 flex-1 truncate">{counted}</span>
  return (
    <span className="flex min-w-0 flex-1 flex-col">
      <span className="truncate">{counted}</span>
      {/* ⚠️ `font-normal`, because `itemClassName` sets font-semibold on the ACTIVE row and that
          would otherwise bold the legal name too, making the selected row read as two headings. */}
      <span className="truncate text-xs font-normal text-body">{description}</span>
    </span>
  )
}

export interface CustomSelectProps {
  value: string
  onChange: (value: string) => void
  options: SelectOption[]
  /** The trigger's id, for a visible `<label htmlFor>` elsewhere on the form (it names the field and a tap on it
   *  opens the picker, like a native select's label). Unset, the trigger gets a generated one. */
  id?: string
  /** REQUIRED accessible name — WHICH facet this is ("Transmission", "Sort by", …),
   *  bilingual via tr(). Without it the trigger's only name is its current value, so a
   *  screen-reader user hears "All, combobox" with no idea what it filters. It is NOT an
   *  aria-label: aria-label would REPLACE the trigger's text and swallow the current value.
   *  It is rendered as an sr-only span and referenced together WITH the trigger
   *  (aria-labelledby="label trigger" — the APG select-only-combobox pattern), so the
   *  announcement is "Transmission, All Transmissions, combobox, collapsed". */
  label: string
  placeholder?: string
  className?: string
  activeClassName?: string
  icon?: React.ReactNode
  wrapperClassName?: string
  labelClassName?: string
  /** Override the trigger text (e.g. a short code) while the menu keeps full labels. */
  triggerLabel?: string
  /** Force the type-to-filter variant on or off. Unset = automatic at SEARCHABLE_FROM.
   *  Set it `false` for a list that is long but ORDERED (price bands, years), where
   *  filtering by label is useless and the scroll is the point. */
  searchable?: boolean
  /**
   * The trigger's glyph. `'down'` (the default since 2026-11-06) is the facet pills' ⌄ (E-TOOLBAR, 2026-09-29): in the
   * explorer's toolbar "Any type" and "Any condition" wore ⇅ beside Price's and Area's ⌄ and the Price SORT tab's own ⇅,
   * so one row mixed two disclosure marks and borrowed the sort's. It turns with the menu. `'updown'` is the ⇅ every form
   * and admin picker used to wear: the sprite draws ChevronsUpDown as Solar's `sort-vertical`, two arrows
   * (scripts/lucide-solar-map.mjs), and judges read it on the schools Area picker and the suggest form as a sort control
   * (2026-11-06 audit), so a caller now has to ask for it.
   * `'none'`: no disclosure glyph — an icon-only trigger whose own glyph says what it is (/c/jobs' phone sort, a 44px round
   * button beside the heading; owner-approved 2026-11-14, cook r06 jobs). Its words stay its name (`labelClassName="sr-only"`).
   */
  indicator?: 'updown' | 'down' | 'none'
}

/** The trigger's disclosure glyph — see `indicator`. Same 14px box either way, so no pill reflows. */
export function TriggerGlyph({ indicator = 'down', open }: { indicator?: 'updown' | 'down' | 'none'; open: boolean }) {
  if (indicator === 'none') return null
  if (indicator === 'down') {
    return <ChevronDown className={cn('h-3.5 w-3.5 shrink-0 ml-1.5 text-ink-4 transition-transform', open && 'rotate-180')} />
  }
  return <ChevronsUpDown className="h-3.5 w-3.5 shrink-0 ml-1.5 text-ink-4" />
}

/** The trigger's box. Shared verbatim by both variants so the searchable picker is
 *  pixel-identical to the plain one — a facet row must not visibly reflow just because
 *  one of its filters gained a sixth option. */
export function triggerClassName(
  open: boolean,
  value: string,
  activeClassName: string | undefined,
  className: string | undefined,
) {
  return cn(
    // h-12 (48px) default — kid-friendly filter target across every call site (facet
    // bar, explorer filters, area picker). A caller that sets its own height still wins
    // (its className lands after this in the cn). px-4 for generous horizontal room.
    'flex min-h-12 w-full items-center justify-between gap-0 px-4 text-sm font-semibold outline-none transition-colors duration-150 cursor-pointer active:scale-100',
    // Closed: consistent rounded-xl (no more pills). Caller className may restyle.
    !open && 'rounded-xl',
    // Open: flatten. The base carries rounded-xl unconditionally, so the open
    // state must say rounded-none out loud — and it stays BEFORE `className` so a
    // caller that hard-sets its own radius (area-filter's FIELD) still wins.
    open && 'rounded-none',
    !open && (value !== 'all' && value !== 'newest'
      ? (activeClassName ?? 'bg-accent text-accent-foreground')
      : 'text-body hover:bg-muted'), // flush at rest, color on hover (one-canvas)
    className,
    // Open: just emphasize the text; the menu is a detached card below
    // (consistent with every other dropdown — no morph).
    open && 'text-foreground',
  )
}

/** Row styling, shared by Select.Item and Combobox.Item so the two menus match. */
export function itemClassName(isActive: boolean) {
  return cn(
    // `data-highlighted` moves on arrow keys, and a keyboard-driven change never animates. ⚠️ Dropping
    // `transition-colors` was NOT enough: these rows are ui/button, whose base list (colours, ring,
    // outline, scale — 160ms) then shows through, so every arrow key still faded the highlight and
    // now the focus ring too (measured on the preview). `transition-[scale]` replaces that list — the
    // search-suggest recipe — and `active:scale-100` means nothing on the row animates at all.
    'flex w-full items-center justify-between gap-6 rounded-lg px-3 py-2 text-left text-sm cursor-pointer transition-[scale] active:scale-100 hover:bg-muted hover:text-accent-foreground data-highlighted:bg-muted data-highlighted:text-accent-foreground',
    isActive ? 'font-semibold text-accent-foreground' : 'font-medium text-body',
  )
}

/** The marketplace's facet/filter select: a detached popover card 6px under the trigger
 *  (same width, floored at 176px so a narrow pill's menu stays readable), portaled to
 *  <body> so a scrolling facet row can't clip it. Props-only; no app coupling.
 *
 *  ⛔ ON A PHONE (below `sm`, useIsPhone) IT OPENS AS A BOTTOM SHEET, the filter card's (owner,
 *  2026-10-18: "also mobile all dropdowns should be bottom up card style like the filter card"). The
 *  TRIGGER IS THE SAME ELEMENT at every width and on the server — only what opens differs (see
 *  `usePickerOpen`) — and the sheet keeps the listbox semantics, the groups, the counts and, past
 *  SEARCHABLE_FROM, the search (pinned at the top of the sheet): custom-select-sheet.tsx.
 *
 *  ⚠️ This is BASE UI SELECT under the skin, not a hand-rolled menu — that is the whole
 *  point of the component and must not be unwound. The primitive is what supplies
 *  role="combobox" + aria-expanded/haspopup/controls on the trigger, role="listbox" on the
 *  list, role="option" + aria-selected per row, arrow/Home/End navigation, typeahead,
 *  Escape, and focus return to the trigger — none of which the previous hand-rolled version
 *  had. (The ✓ is a lucide icon and therefore aria-hidden; selection is announced by
 *  aria-selected, NOT by the check, so never lean on the check for semantics.)
 *
 *  Why NOT src/components/ui/select.tsx (the admin-skinned wrapper over the same primitive):
 *    · its SelectTrigger hard-renders its own ChevronDown with no way to suppress or swap it, and
 *      this trigger's glyph is a prop (`indicator`: the ⌄ that turns with the menu, or the ⇅ —
 *      Solar's sort-vertical — a caller can still ask for);
 *    · its SelectContent hardcodes `isolate z-50` on the Positioner. AreaFilter portals its
 *      panel at z-[100] over a z-[99] scrim and facet-bar's advanced panel at z-[1100] over
 *      z-[1099] — a z-50 menu opened from inside either one renders UNDERNEATH the scrim
 *      that owns the click. Hence the explicit z-[1200]/z-[1201] below, which is exactly the
 *      stack the hand-rolled version used.
 *  Both are properties of the admin SKIN, not of the primitive. If ui/select ever grows a
 *  positioner className + an icon slot, collapse this into it.
 */
export function CustomSelect(props: CustomSelectProps) {
  // One decision, made once, for every picker in the app. Call sites don't opt in —
  // a filter that grows a sixth option becomes searchable on its own, which is the only
  // way a rule like this survives contact with a codebase.
  const searchable = props.searchable ?? props.options.length >= SEARCHABLE_FROM
  const uid = useId()
  const picker = usePickerOpen(props.value, props.onChange)
  const { menu, takePress, triggerProps } = useMenuOnPress(picker)
  if (menu) return searchable ? <menu.SearchableSelect {...props} takePress={takePress} /> : <menu.PlainSelect {...props} takePress={takePress} />

  const { id = `${uid}-trigger`, value, options, label, placeholder, className, activeClassName, icon, wrapperClassName, labelClassName, triggerLabel, indicator } = props
  const selectedOption = options.find((o) => o.value === value)
  return (
    <div className={cn('relative', wrapperClassName ?? 'w-full')}>
      <span id={`${uid}-label`} className="sr-only" aria-hidden="true">{label}</span>
      <Button
        type="button"
        variant="bare"
        size="none"
        ref={picker.triggerRef}
        id={id}
        role="combobox"
        aria-expanded={false}
        aria-haspopup={searchable ? 'dialog' : 'listbox'}
        aria-labelledby={`${uid}-label ${id}`}
        {...triggerProps}
        className={triggerClassName(false, value, activeClassName, className)}
      >
        <span className="flex items-center gap-1.5 truncate">
          {icon}
          <span className={cn('truncate', labelClassName)}>{triggerLabel ?? (selectedOption ? selectedOption.label : placeholder)}</span>
        </span>
        <TriggerGlyph indicator={indicator} open={picker.open} />
      </Button>
      {/* The phone surface — mounted from the first phone open on, so later opens animate in from a closed sheet. */}
      {picker.surface === 'sheet' && (
        <Suspense fallback={null}>
          <LazyOptionSheet {...picker.sheet} title={label} options={options} value={value} searchable={searchable} />
        </Suspense>
      )}
    </div>
  )
}

/* ── the desktop menu, on press ───────────────────────────────────────────────────────────────── */

/**
 * ⚡ THE DESKTOP MENU'S CODE LOADS ON THE FIRST HOVER, FOCUS OR PRESS (2026-12-22), as the phone sheet's always has: this file is on
 * every page (the footer's pickers), and Base UI's Select, Combobox and NavigationMenu were ~40 KB of compressed JavaScript each
 * page downloaded for a menu most visits never open. A phone never loads them.
 * Until then the trigger is a plain button with the primitive's own attributes. The first press hands over to
 * custom-select-menu.tsx: the same box, now the primitive's, opened as it mounts. Tabbing onto it hands over too, closed, so letters typed
 * on a closed picker reach the primitive's own typeahead (⛔ never a copy of it here). A failed load leaves the button; the next press
 * tries again.
 * ⛔ NOTHING HERE OR IN AN ALWAYS-LOADED FILE MAY IMPORT custom-select-menu.tsx STATICALLY (custom-select.load.test.tsx).
 */
/** The press the menu opens for, handed over ONCE: a menu that mounts again later (its list crossed SEARCHABLE_FROM) stays closed.
 *  `focus` = the light trigger had the focus, so its successor takes it. */
export type TakePress = () => { focus: boolean; open: boolean } | null
type MenuModule = typeof import('./custom-select-menu')
let menu: MenuModule | null = null
export const loadPickerMenu = () => (menu ? Promise.resolve(menu) : import('./custom-select-menu').then((m) => (menu = m)))
const warm = () => { loadPickerMenu().catch(() => {}) }

function useMenuOnPress(picker: ReturnType<typeof usePickerOpen>) {
  const [handedOver, setHandedOver] = useState(false)
  const loading = useRef<{ open: boolean } | null>(null)
  const handOver = useRef<ReturnType<TakePress>>(null)
  const { triggerRef } = picker
  const takePress = useCallback<TakePress>(() => {
    const press = handOver.current
    handOver.current = null
    return press
  }, [])
  const start = (open: boolean) => {
    if (loading.current) {
      if (open) loading.current.open = true
      return
    }
    const wish = { open }
    loading.current = wish
    // A slow download: whoever has pressed elsewhere, tabbed on or hit Escape by now does not get a menu over them. Read from the
    // events, not from the focus: Safari does not focus a clicked button. (A second press on this trigger wishes again, on its click.)
    const onDown = () => { wish.open = false }
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape' || e.key === 'Tab') wish.open = false }
    document.addEventListener('pointerdown', onDown, true)
    document.addEventListener('keydown', onKey, true)
    const settle = () => {
      document.removeEventListener('pointerdown', onDown, true)
      document.removeEventListener('keydown', onKey, true)
    }
    const go = () => {
      settle()
      if (!triggerRef.current) return
      handOver.current = { focus: document.activeElement === triggerRef.current, open: wish.open }
      setHandedOver(true)
    }
    if (menu) go()
    else loadPickerMenu().then(go, () => { settle(); loading.current = null })
  }
  return {
    /** Set once the hand-over has happened, and only while its code is here. */
    menu: handedOver ? menu : null,
    takePress,
    triggerProps: picker.isPhone
      // The phone handlers are written for Base UI's events; on a plain button its `preventBaseUIHandler?.()` is absent, and optional.
      ? (picker.triggerProps as React.ComponentProps<'button'>)
      : {
          onPointerEnter: warm,
          onFocus: warm,
          onClick: () => start(true), // Enter, Space and a visible <label>'s tap are clicks too
          onKeyDown: (e: React.KeyboardEvent) => {
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); start(true) }
          },
          // The Tab that brought the focus here ends on this button. Never on focus itself: a mouse press focuses too, and a swap
          // between its down and its up would lose the click.
          onKeyUp: (e: React.KeyboardEvent) => { if (e.key === 'Tab') start(false) },
        },
  }
}

/* ── the phone sheet ──────────────────────────────────────────────────────────────────────────── */

/**
 * The sheet's code arrives on the first phone open — this file is on every page (the footer's language
 * and currency pickers), and Base UI Drawer has no business in every route's first load. The trigger's
 * press warms it, so the tap that follows rarely waits.
 */
const loadOptionSheet = () => import('./custom-select-sheet')
let optionSheetLoading: Promise<unknown> | null = null
function preloadOptionSheet() {
  LazyOptionSheet.retry() // a failed load gets a fresh try on this tap (picker-sheet-kit `retryingLazy`)
  optionSheetLoading ??= loadOptionSheet().catch(() => { optionSheetLoading = null })
}
/** A failed load (offline) closes the picker instead of throwing into an error boundary; the next tap retries
 *  (picker-sheet-kit `retryingLazy` — React.lazy alone would keep this fallback for the rest of the page life). */
function OptionSheetUnavailable({ open, onClose }: OptionSheetProps) {
  useEffect(() => { if (open) onClose() }, [open, onClose])
  return null
}
export const LazyOptionSheet = retryingLazy<OptionSheetProps>(() => loadOptionSheet().then((m) => m.OptionSheet), OptionSheetUnavailable)

/**
 * ONE OPEN STATE, TWO SURFACES — shared by both variants. `open` is "the picker is open"; `surface` is
 * WHERE, decided on the render it opens and kept through its close (picker-sheet-kit `useSheetSurface`).
 *
 *   · The Base UI root only ever sees `popoverOpen`. On a phone it stays closed, so its popup, scroll lock
 *     and dismiss logic never run; a request from it to open is ignored (the trigger's click opens the
 *     sheet — `sheetTriggerHandlers`, which also explains why never the press), and a close it reports
 *     while the sheet is up is not the sheet's to obey.
 *   · The trigger is untouched markup at every width. Its `aria-expanded` is the primitive's — `false`
 *     behind a phone sheet, since Base UI's own popup is closed — so it is set by hand while the sheet is
 *     up. (Inert behind the modal anyway; the sheet is the named dialog.)
 *   · A pick commits AFTER the sheet's history entry is popped (`useSheetHistory` afterClose): a language
 *     change reloads the page, and must never race the sheet's `history.back()`.
 */
export function usePickerOpen(value: string, onChange: (value: string) => void, takePress?: TakePress) {
  const [open, setOpen] = useState(false)
  const { isPhone, surface } = useSheetSurface(open)
  const sheetOpen = open && surface === 'sheet'
  const [keyboard, setKeyboard] = useState(false)
  const triggerRef = useRef<HTMLButtonElement>(null)
  // The pick lands a beat later (after the pop): call the newest handler, not the one from the render
  // the sheet was opened in.
  const onChangeRef = useRef(onChange)
  useEffect(() => { onChangeRef.current = onChange })
  const close = useCallback(() => setOpen(false), [])
  // Once, at the hand-over from the light trigger (useMenuOnPress): the menu opens once its own trigger is in the page to anchor to.
  // A LAYOUT effect: the swap and the focus are one step, so no key and no screen reader finds the focus on <body> in between.
  useLayoutEffect(() => {
    const press = takePress?.()
    if (!press) return
    if (press.focus) triggerRef.current?.focus({ preventScroll: true })
    if (press.open) setOpen(true)
  }, [takePress])
  const { afterClose } = useSheetHistory(sheetOpen, close, 'picker')

  return {
    open,
    isPhone,
    surface,
    sheetOpen,
    popoverOpen: open && surface === 'popover',
    triggerRef,
    onRootOpenChange: (next: boolean) => {
      if (next ? isPhone : surface === 'sheet') return
      setOpen(next)
    },
    triggerProps: isPhone
      ? {
          ...sheetTriggerHandlers((_e, kb) => { setKeyboard(kb); setOpen(true) }, preloadOptionSheet),
          ...(sheetOpen ? { 'aria-expanded': true as const } : {}),
        }
      : {},
    sheet: {
      open: sheetOpen,
      onClose: close,
      keyboard,
      finalFocus: triggerRef,
      onPick: (next: string) => {
        if (next !== value) afterClose(() => onChangeRef.current(next))
        setOpen(false)
      },
    },
  }
}

/**
 * ⛔ THE PICKER WHOSE OPTIONS ARE LINKS (crawlable language links, owner "a", 2026-12-06: "same-looking picker, but its choices
 * become real links in the page HTML"). Every English page declared its 21 language copies in hreflang only: the footer's
 * Language picker was a Select whose options exist only while it is open (a portal), so no page linked to a folder page with an
 * `<a href>`, and Googlebot spent ~100 fetches a day on 4,800 of them (GSC + box log, 2026-12-06).
 *
 * ⚠️ BASE UI NAVIGATION MENU, not Select or Combobox: its `Content keepMounted` is the one part that renders a closed menu's
 * contents on the SERVER ("Ensures the content is present during server-side rendering for web crawlers", its own d.ts), inline
 * and `hidden`, and keeps them in the DOM after it moves them into the kept-mounted Viewport — so the links are in the HTML a
 * crawler reads first AND in the page it renders (plan review, Opus: links that vanish once the page renders carry little).
 * A Select/Combobox popup is portaled and renders nothing until opened.
 *
 * Looks and acts as CustomSelect: the same trigger box and glyph, the same detached card on its scrim from `sm` up, the same
 * search field, and on a phone the same bottom sheet (`usePickerOpen` — the menu itself never opens there). It opens on press
 * only: a hover-open (NavigationMenu's default) is ignored, as a select does not open on hover. A plain click on a row does
 * not follow the link: it calls `onChange` (the language picker's setLang, which owns the cookie, the reload and the twin), as
 * a pick always did; a middle-click or ⌘-click opens the href.
 */
export type LinkSelectProps = Pick<CustomSelectProps, 'value' | 'onChange' | 'options' | 'label' | 'className' | 'activeClassName' | 'wrapperClassName'> & {
  /** The row's link: its href, and its hrefLang/lang when the option names a language. */
  hrefOf: (value: string) => { href: string; hrefLang?: string; lang?: string }
  /** What the trigger shows below `sm` in place of the picked row's label ("VI" for "Tiếng Việt" in a crowded phone header). */
  shortLabel?: string
}

export function LinkSelect(props: LinkSelectProps) {
  const { value, onChange, options, hrefOf, label, className, activeClassName, wrapperClassName, shortLabel } = props
  const picker = usePickerOpen(value, onChange)
  const { menu, takePress, triggerProps } = useMenuOnPress(picker)
  if (menu) return <menu.LinkSelect {...props} takePress={takePress} />

  const selectedOption = options.find((o) => o.value === value)
  return (
    <div className={cn('relative', wrapperClassName ?? 'w-full')}>
      <nav aria-label={label}>
        <ul className="contents">
          <li className="contents" data-link-select-inline="">
            <Button
              type="button"
              variant="bare"
              size="none"
              ref={picker.triggerRef}
              aria-expanded={false}
              aria-label={`${label}: ${selectedOption?.label ?? ''}`}
              {...triggerProps}
              className={triggerClassName(false, value, activeClassName, className)}
            >
              <span className={cn('truncate', shortLabel && 'max-sm:hidden')}>{selectedOption?.label}</span>
              {shortLabel ? <span className="sm:hidden">{shortLabel}</span> : null}
              <TriggerGlyph open={picker.open} />
            </Button>
            {/* The links a crawler reads. ⛔ Collapsed by CSS, never `hidden` (custom-select-menu.tsx says why). */}
            <ul className="in-data-link-select-inline:hidden">
              {options.map((o) => {
                const link = hrefOf(o.value)
                return (
                  <li key={o.value}>
                    <a href={link.href} hrefLang={link.hrefLang} lang={link.lang} aria-current={o.value === value ? 'page' : undefined}>{o.label}</a>
                  </li>
                )
              })}
            </ul>
          </li>
        </ul>
      </nav>
      {picker.surface === 'sheet' && (
        <Suspense fallback={null}>
          <LazyOptionSheet {...picker.sheet} title={label} options={options} value={value} searchable />
        </Suspense>
      )}
    </div>
  )
}
