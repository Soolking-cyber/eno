'use client'

/**
 * The desktop menus behind custom-select.tsx's three pickers, on Base UI's Select, Combobox and NavigationMenu. ⛔ Loaded on the first
 * press only (custom-select.tsx, useMenuOnPress): never import this file statically.
 */
import { Fragment, Suspense, useEffect, useId, useRef, useState } from 'react'
import { Select as SelectPrimitive } from '@base-ui/react/select'
import { Combobox as ComboboxPrimitive } from '@base-ui/react/combobox'
import { NavigationMenu as NavigationMenuPrimitive } from '@base-ui/react/navigation-menu'
import { Check, Search } from '@/components/ui/icons'
import { Button } from '@/components/ui/button'
import { useLanguage } from '@/context/language-context'
import { cn } from '@/lib/utils'
import { DROPDOWN_PANEL_Z, DROPDOWN_SCRIM_Z } from './dropdown-layers'
import { isComposingEnter } from '@/lib/ime-enter'
import {
  GROUP_LABEL, LazyOptionSheet, OptionLabel, TriggerGlyph, fold, groupRuns, itemClassName, triggerClassName, usePickerOpen,
  type CustomSelectProps, type LinkSelectProps, type TakePress, type OptionGroup, type SelectOption,
} from './custom-select'

// The popup card + the layer it sits on. z-[1200]/z-[1201] is NOT decoration: AreaFilter
// portals its panel at z-[100] over a z-[99] scrim and facet-bar's advanced panel at
// z-[1100] over z-[1099], so a menu opened from inside either one has to clear both or it
// renders UNDERNEATH the scrim that owns the click. Both variants use this same stack.
// ⚠️ FROM `sm` UP ONLY (owner, 2026-10-18). On a phone the picker is a bottom sheet (`OptionSheet`) and a
// select inside the Filter, Area or guest Account sheet is a NESTED drawer, which Base UI stacks above its
// parent on its own — no z-index of ours is involved there.
/* ⚠️ NOW PAINTS, VIA THE SHARED SCRIM. These two backdrops existed purely to own a z-layer and
   absorb the dismissing tap; they rendered nothing, so a CustomSelect opened over a page left it
   undimmed while every other overlay scrimmed it. `.overlay-scrim` is the one definition (see
   globals.css); the z-[1200] stays because this control opens INSIDE other overlays and has to
   clear them. */
// `--scrim-exit` matches POPUP_MOTION's 75ms exit (below), so the scrim and the menu leave together.
const BACKDROP_Z = `overlay-scrim fixed inset-0 ${DROPDOWN_SCRIM_Z} [--scrim-exit:75ms_var(--ease-out-strong)]`
const POSITIONER_Z = DROPDOWN_PANEL_Z
// ⚠️ min-w-64 + max-w, NOT the plain w-(--anchor-width) the plain variant uses. The
// searchable card holds a search field AND long labels ("Phường Bến Nghé, Quận 1"), and
// AreaFilter renders its two pickers in a `grid-cols-2`, so the anchor is HALF the panel.
// Tracking that width truncated every ward name to a few characters. The card is allowed
// to be wider than its trigger; collisionPadding keeps it on screen.
/**
 * ⚠️ THE ui/popover MOTION RECIPE, BOTH HALVES — shared by the two popups in this file. They used to
 * animate the OPEN only (150ms `ease-out` fade), so a pick or an outside tap made the menu vanish on
 * frame 1 while its `.overlay-scrim` faded for 150ms behind it: measured on 'Any type' / 'Any
 * condition'. Now: grow from the trigger (`--transform-origin`, set by the Positioner) in 100ms with a
 * 95% zoom, leave in 75ms — exits faster than entrances — on the strong ease-out every other popover
 * in the app uses. Base UI waits for the declared exit before it hides/unmounts the popup, which is why
 * both halves have to exist together (see the note on the plain Select's popup).
 */
const POPUP_MOTION =
  'origin-(--transform-origin) duration-100 ease-[var(--ease-out-strong)] data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-[side=bottom]:slide-in-from-top-2 data-[side=top]:slide-in-from-bottom-2 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 data-[side=bottom]:data-closed:slide-out-to-top-2 data-[side=top]:data-closed:slide-out-to-bottom-2 data-closed:duration-75'
const POPUP_CARD =
  `min-w-64 max-w-[min(22rem,calc(100vw-1rem))] overflow-hidden rounded-2xl bg-popover shadow-pop ${POPUP_MOTION}`

/** The type-to-filter variant: Base UI COMBOBOX, with the input inside the popup.
 *
 *  ⚠️ It has to be a different primitive, not a text field bolted into the Select popup.
 *  Select owns every keystroke for typeahead (that is how a native <select> behaves), so an
 *  input inside its listbox fights the primitive for keys AND puts a textbox inside
 *  role="listbox", which is invalid. Base UI ships Combobox for exactly this, and per the
 *  standing Base-UI-first policy that is what we use.
 *
 *  Filtering is the primitive's, not ours: `items` is a list of `{ value, label }`, the shape
 *  Base UI recognises natively — it filters on `label` and needs no itemToStringLabel.
 */
export function SearchableSelect({
  id, value, onChange, options, label, placeholder, className, activeClassName, icon, wrapperClassName, labelClassName, triggerLabel, indicator, takePress,
}: CustomSelectProps & { takePress?: TakePress }) {
  const uid = useId()
  const { tr } = useLanguage()
  const picker = usePickerOpen(value, onChange, takePress)
  const selectedOption = options.find((o) => o.value === value) ?? null
  /**
   * ⛔ ONLY OVERRIDDEN WHEN A DESCRIPTION EXISTS — `undefined` otherwise, which leaves Base UI's
   * own collator in place. Replacing the filter unconditionally would quietly change how EVERY
   * facet and ward picker in the app matches text, to fix one new call site. The default already
   * handles accents; it simply cannot search a field it was never handed.
   */
  const searchesDescription = options.some((o) => o.description)
  // Grouped options (`group`): Base UI takes `items` as `{ items }[]` natively — it filters inside each group, drops a
  // group nothing in it matches, and hands the List the surviving groups.
  const groups = groupRuns(options)
  const renderItem = (item: SelectOption) => {
    const isActive = item.value === value
    return (
      // ⚠️ A DIV, not ui/button — the one place these two menus must differ.
      // Combobox drives the list with VIRTUAL focus: the real focus stays in the
      // search input while `data-highlighted` moves. A natively focusable child
      // breaks that twice — Base UI's own source says "Focusable items steal focus
      // from the input upon mouseup. Warn if the user renders a natively focusable
      // element like <button>, as it should be a <div> instead"
      // (combobox/item/ComboboxItem.mjs), and a real button also stays in the tab
      // order, so Tab can land on individual options. Select.Item below IS a button
      // on purpose: it uses roving focus, not virtual focus. Caught by codex.
      <ComboboxPrimitive.Item
        key={item.value}
        value={item}
        className={itemClassName(isActive)}
      >
        <OptionLabel label={item.label} description={item.description} count={item.count} />
        {isActive && <Check className="h-4 w-4 shrink-0" />}
      </ComboboxPrimitive.Item>
    )
  }

  return (
    // Same sizing wrapper, and for the same reason as the plain variant below: the Root
    // emits a hidden form input as a SIBLING of its children, which would break every
    // caller's `space-y-*` (compiled to `> :not(:last-child)`) if it landed in their column.
    <div className={cn('relative', wrapperClassName ?? 'w-full')}>
      <ComboboxPrimitive.Root
        items={groups ?? options}
        value={selectedOption}
        onValueChange={(v) => { if (v && typeof v === 'object' && 'value' in v) onChange((v as { value: string }).value) }}
        open={picker.popoverOpen}
        onOpenChange={picker.onRootOpenChange}
        filter={
          searchesDescription
            ? (item: SelectOption, query: string) =>
                fold(`${item.label} ${item.description ?? ''}`).includes(fold(query.trim()))
            : undefined
        }
        // Highlight the best match as you type, so Enter picks the obvious thing.
        autoHighlight
      >
        <span id={`${uid}-label`} className="sr-only" aria-hidden="true">{label}</span>
        <ComboboxPrimitive.Trigger
          ref={picker.triggerRef}
          id={id ?? `${uid}-trigger`}
          aria-labelledby={`${uid}-label ${id ?? `${uid}-trigger`}`}
          nativeButton
          {...picker.triggerProps}
          // `popoverOpen`: behind a phone sheet the pill keeps its resting shape (the open state flattens it into
          // the anchored card, which is not there).
          render={<Button type="button" variant="bare" size="none" className={triggerClassName(picker.popoverOpen, value, activeClassName, className)} />}
        >
          <span className="flex items-center gap-1.5 truncate">
            {icon}
            <span className={cn('truncate', labelClassName)}>{triggerLabel ?? (selectedOption ? selectedOption.label : placeholder)}</span>
          </span>
          <TriggerGlyph indicator={indicator} open={picker.open} />
        </ComboboxPrimitive.Trigger>

        <ComboboxPrimitive.Portal>
          <ComboboxPrimitive.Backdrop className={BACKDROP_Z} />
          <ComboboxPrimitive.Positioner
            // No alignItemWithTrigger here: that is a Select-only prop (it parks the
            // selected row over the trigger, native-<select> style). Combobox is always a
            // detached card, which is the geometry we want anyway.
            side="bottom"
            align="start"
            sideOffset={6}
            collisionPadding={8}
            className={POSITIONER_Z}
          >
            <ComboboxPrimitive.Popup className={POPUP_CARD}>
              {/* The search field. min-w-44 on the card would squeeze this on a narrow
                  facet pill, so the popup widens to 15rem here — a filter you cannot read
                  while typing is worse than a slightly wider card. */}
              <div className="flex items-center gap-2 border-b border-border px-3 py-2.5">
                <Search className="h-4 w-4 shrink-0 text-ink-4" aria-hidden="true" />
                <ComboboxPrimitive.Input
                  placeholder={tr('Search', 'Tìm kiếm')}
                  // The input IS the combobox's accessible control once open, so it needs
                  // the facet name too — otherwise it announces only "Search".
                  aria-label={label}
                  className="min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-ink-4"
                />
              </div>
              {/* ⚠️ empty:hidden is load-bearing. Base UI keeps this element MOUNTED and visible when
                  there are matches — it just clears the children — so measured on prod it sat 48px
                  tall and blank above every result list. `:empty` collapses it exactly when it has
                  no message to show. */}
              <ComboboxPrimitive.Empty className="px-3 py-6 text-center text-sm text-body empty:hidden">
                {tr('No matches', 'Không có kết quả')}
              </ComboboxPrimitive.Empty>
              <ComboboxPrimitive.List className="max-h-60 overflow-y-auto overflow-x-hidden p-1.5 scroll-thin">
                {groups
                  // A heading only over a NAMED run; the unlabelled one (the "All" row) is its rows alone, so the
                  // listbox holds no nameless group. Rows are indexed in DOM order either way.
                  ? (group: OptionGroup) => (group.label ? (
                      <ComboboxPrimitive.Group key={group.label} items={group.items}>
                        <ComboboxPrimitive.GroupLabel className={GROUP_LABEL}>{group.label}</ComboboxPrimitive.GroupLabel>
                        {group.items.map(renderItem)}
                      </ComboboxPrimitive.Group>
                    ) : (
                      <Fragment key={`\u0000${group.items[0]?.value ?? ''}`}>{group.items.map(renderItem)}</Fragment>
                    ))
                  : renderItem}
              </ComboboxPrimitive.List>
            </ComboboxPrimitive.Popup>
          </ComboboxPrimitive.Positioner>
        </ComboboxPrimitive.Portal>
      </ComboboxPrimitive.Root>
      {/* The phone surface — mounted from the first phone open on, so later opens animate in from a closed sheet. */}
      {picker.surface === 'sheet' && (
        <Suspense fallback={null}>
          <LazyOptionSheet {...picker.sheet} title={label} options={options} value={value} searchable />
        </Suspense>
      )}
    </div>
  )
}

export function PlainSelect({
  id, value, onChange, options, label, placeholder, className, activeClassName, icon, wrapperClassName, labelClassName, triggerLabel, indicator, takePress,
}: CustomSelectProps & { takePress?: TakePress }) {
  const uid = useId()
  // `open` is held in React rather than read off the trigger's data-popup-open, because the
  // open-state classes below MUST stay inside the same cn() call as `className`: the caller's
  // radius (area-filter's FIELD) has to keep beating the open-state `rounded-none`, and
  // `text-foreground` has to keep beating the caller's colour. A data-popup-open:* variant
  // would carry an attribute selector — (0,2,0) — and silently win BOTH fights, inverting the
  // precedence that tailwind-merge gives us here.
  const picker = usePickerOpen(value, onChange, takePress)

  const selectedOption = options.find((o) => o.value === value)
  // Grouped options (`group`): each NAMED run is a Select.Group under its GroupLabel (a named role="group"); the
  // unlabelled run (the "All" row) is its rows alone. The flat list, as ever, when no option has a group.
  const groups = groupRuns(options)
  const renderOption = (opt: SelectOption) => {
    const isActive = opt.value === value
    return (
      // ui/button (variant="bare" size="none") = focus ring + icon rule only; the
      // row's box/colours stay hand-rolled. Base classes neutralised below:
      //   · justify-center → justify-between, text-center → text-left, inline-flex → flex
      //   · gap-2 → gap-6 · rounded-xl → rounded-lg · transition-all → transition-colors
      //   · active:scale-[0.97] → active:scale-100. These are PORTAL MENU ROWS: they
      //     live in a fixed-position card anchored to the trigger and never had a
      //     press-scale. Do not let the base scale back in.
      // data-highlighted is the KEYBOARD cursor (ArrowDown/Up, Home/End, typeahead).
      // It must paint the same as :hover, or arrow-key navigation moves an invisible
      // cursor. Base UI also highlights on hover, so the two always agree.
      <SelectPrimitive.Item
        key={opt.value}
        value={opt.value}
        // Feeds the primitive's typeahead (it matches on this string, not on DOM text).
        label={opt.label}
        // Select.Item renders a <div> by default, so it assumes nativeButton={false}
        // and layers its own Enter/Space emulation on top. We render it as ui/button —
        // a REAL <button> — so it must be told: otherwise Base UI warns and
        // double-handles activation keys on an element that already has them natively.
        nativeButton
        render={
          <Button
            type="button"
            variant="bare"
            size="none"
            className={itemClassName(isActive)}
          />
        }
      >
        <OptionLabel label={opt.label} description={opt.description} count={opt.count} />
        {/* Decorative only — lucide stamps aria-hidden on it. The row's selected state
            is announced by the primitive's aria-selected, not by this ✓. */}
        {isActive && <Check className="h-4 w-4 shrink-0" />}
      </SelectPrimitive.Item>
    )
  }

  return (
    // ⚠️ THE SIZING WRAPPER MUST STAY *OUTSIDE* Select.Root. Do not move it back in.
    //
    // Select.Root is NOT DOM-free: SelectRoot.js:422 renders `[children, <input/>, hiddenInputs]` —
    // a hidden form/autofill input emitted as a SIBLING of its children. With the wrapper inside the
    // Root, that input lands in the CALLER's parent, so the wrapper stops being :last-child. Tailwind
    // v4 compiles `space-y-*` to `> :not(:last-child)`, which means every caller that ends a
    // `space-y-*` column with a select suddenly gains a margin it never had — +6px under all 9 filters
    // in explorer-filters and both pickers in area-filter, silently.
    //
    // Root renders no element of its own, so nesting it inside the wrapper is free and costs nothing.
    // The hidden input then sits inside this `relative` div, where it is position:fixed and nothing
    // selects on :last-child. The bug is invisible in review because the offending node is emitted by
    // the primitive, not by the JSX.
    <div className={cn('relative', wrapperClassName ?? 'w-full')}>
      <SelectPrimitive.Root
        value={value}
        onValueChange={(v) => { if (typeof v === 'string') onChange(v) }}
        open={picker.popoverOpen}
        onOpenChange={picker.onRootOpenChange}
      >
        {/* aria-hidden, yet still the label: an aria-labelledby reference is resolved even when
            the referenced node is hidden (AccName §Step2B), so the name still computes — but the
            text no longer shows up a SECOND time as loose prose when a screen-reader user browses
            the page. Most call sites already render a VISIBLE <label> with this same wording, and
            without aria-hidden the facet is read three times ("Transmission" / "Transmission" /
            "Transmission All Transmissions, combobox"). Verified with a real AX-tree snapshot. */}
        <span id={`${uid}-label`} className="sr-only" aria-hidden="true">{label}</span>
        <SelectPrimitive.Trigger
          ref={picker.triggerRef}
          id={id ?? `${uid}-trigger`}
          aria-labelledby={`${uid}-label ${id ?? `${uid}-trigger`}`}
          {...picker.triggerProps}
          // ui/button (variant="bare" size="none") owns nothing but focus ring + icon rule
          // here; the box, colours and radius stay exactly as hand-rolled. It is passed via
          // `render` (Base UI's composition prop — never asChild), so the trigger's
          // role/aria/handlers merge ONTO the button. Three base classes are deliberately
          // neutralised in the className below:
          //   · gap-2      → gap-0   (the children carry their own margins: the label
          //                           group has gap-1.5, the chevron has ml-1.5)
          //   · font-medium→ font-semibold, justify-center → justify-between, inline-flex
          //                  → flex, transition-all → transition-colors (all via cn/twMerge)
          //   · active:scale-[0.97] → active:scale-100. This trigger is the POPOVER ANCHOR:
          //                  floating-ui measures its rect to place the menu, and a transform
          //                  scales that rect — a pressed trigger would anchor the menu off by
          //                  ~3%. It also never had a press-scale before. Do not let it back in.
          render={
            <Button
              type="button"
              variant="bare"
              size="none"
              className={triggerClassName(picker.popoverOpen, value, activeClassName, className)}
            />
          }
        >
          <span className="flex items-center gap-1.5 truncate">
            {icon}
            <span className={cn('truncate', labelClassName)}>{triggerLabel ?? (selectedOption ? selectedOption.label : placeholder)}</span>
          </span>
          {/* Select-trigger convention (shadcn/macOS): stacked chevrons = value picker — unless the
              caller asked for the facet pills' ⌄ (`indicator`). */}
          <TriggerGlyph indicator={indicator} open={picker.open} />
        </SelectPrimitive.Trigger>

      <SelectPrimitive.Portal>
        {/* Transparent backdrop: it's the tap target, so an outside tap CLOSES the menu and is
            absorbed here — never passing through to a card/button below, and never reaching the
            scrim of a panel this select is nested in (AreaFilter, the advanced-filter sheet),
            which would otherwise tear the whole panel down on the same tap. */}
        <SelectPrimitive.Backdrop className={BACKDROP_Z} />
        <SelectPrimitive.Positioner
          // The menu is a detached card BELOW the trigger, not a native-select overlay that
          // morphs out of it — hence alignItemWithTrigger={false}. (The primitive defaults to
          // true; leaving it on would park the selected row on top of the trigger and move the
          // card up by a variable amount. This is the geometry the hand-rolled version had:
          // top = trigger.bottom + 6, left-aligned, 8px viewport gutter.)
          alignItemWithTrigger={false}
          side="bottom"
          align="start"
          sideOffset={6}
          collisionPadding={8}
          className={POSITIONER_Z}
        >
          <SelectPrimitive.Popup
            // w-(--anchor-width) + min-w-44 == the old Math.max(triggerRect.width, 176):
            // track the trigger, but never let a narrow pill's menu render as a sliver.
            //
            // ⚠️ BOTH HALVES NOW (POPUP_MOTION, above). This was enter-only, inherited from the
            // hand-rolled menu that vanished instantly — and that is what it still did, on frame 1,
            // while the scrim behind it faded. The two halves go together: Base UI waits for the
            // declared exit animation to finish before it hides the popup, and an exit with no
            // enter (or the reverse) is the asymmetry this replaced.
            //
            // ⚠️ Do NOT "fix" the popup still being in the DOM after close. Base UI force-mounts
            // the list so typing on a CLOSED trigger can jump the value (native-<select> parity).
            // It is safe: the positioner carries the native `hidden` attribute when closed, so the
            // subtree is 0×0 AND out of the accessibility tree — an AX snapshot after Escape shows
            // no listbox and no options. It is NOT a leak (the node count stays at one across
            // repeated open/close) and NOT a visible orphan.
            className={cn('max-h-60 w-(--anchor-width) min-w-44 overflow-y-auto overflow-x-hidden rounded-2xl bg-popover p-1.5 shadow-pop scroll-thin', POPUP_MOTION)}
          >
            <SelectPrimitive.List>
              {groups
                ? groups.map((group) => (group.label ? (
                    <SelectPrimitive.Group key={group.label}>
                      <SelectPrimitive.GroupLabel className={GROUP_LABEL}>{group.label}</SelectPrimitive.GroupLabel>
                      {group.items.map(renderOption)}
                    </SelectPrimitive.Group>
                  ) : (
                    <Fragment key={`\u0000${group.items[0]?.value ?? ''}`}>{group.items.map(renderOption)}</Fragment>
                  )))
                : options.map(renderOption)}
            </SelectPrimitive.List>
          </SelectPrimitive.Popup>
        </SelectPrimitive.Positioner>
      </SelectPrimitive.Portal>
      </SelectPrimitive.Root>
      {/* The phone surface — see the searchable variant. A short list: no search field, the listbox takes focus. */}
      {picker.surface === 'sheet' && (
        <Suspense fallback={null}>
          <LazyOptionSheet {...picker.sheet} title={label} options={options} value={value} searchable={false} />
        </Suspense>
      )}
    </div>
  )
}

/** LinkSelect once opened (custom-select.tsx has the picker's own story). */
export function LinkSelect({
  value, onChange, options, hrefOf, label, className, activeClassName, wrapperClassName, shortLabel, takePress,
}: LinkSelectProps & { takePress?: TakePress }) {
  const { tr } = useLanguage()
  const picker = usePickerOpen(value, onChange, takePress)
  const [query, setQuery] = useState('')
  const searchRef = useRef<HTMLInputElement>(null)
  const listRef = useRef<HTMLUListElement>(null)
  const selectedOption = options.find((o) => o.value === value)
  const MENU = 'picker'
  const q = fold(query.trim())
  const matches = (o: SelectOption) => !q || fold(o.label).includes(q)
  // Typing goes to the search on open, and the list shows the current row, as in the Combobox card. A frame later: the
  // Content moves into the Viewport as the popup opens.
  useEffect(() => {
    if (!picker.popoverOpen) return
    const f = requestAnimationFrame(() => {
      searchRef.current?.focus({ preventScroll: true })
      const list = listRef.current
      const current = list?.querySelector<HTMLElement>('[aria-current]')
      if (list && current) list.scrollTop = current.offsetTop - (list.clientHeight - current.offsetHeight) / 2
    })
    return () => cancelAnimationFrame(f)
  }, [picker.popoverOpen])
  return (
    <div className={cn('relative', wrapperClassName ?? 'w-full')}>
      <NavigationMenuPrimitive.Root
        value={picker.popoverOpen ? MENU : null}
        onValueChange={(next, details) => {
          if (details.reason === 'trigger-hover') return
          if (!next) setQuery('')
          picker.onRootOpenChange(next === MENU)
        }}
        aria-label={label}
      >
        <NavigationMenuPrimitive.List className="contents">
          <NavigationMenuPrimitive.Item value={MENU} className="contents" data-link-select-inline="">
            <NavigationMenuPrimitive.Trigger
              ref={picker.triggerRef}
              aria-label={`${label}: ${selectedOption?.label ?? ''}`}
              {...picker.triggerProps}
              render={<Button type="button" variant="bare" size="none" className={triggerClassName(picker.popoverOpen, value, activeClassName, className)} />}
            >
              <span className={cn('truncate', shortLabel && 'max-sm:hidden')}>{selectedOption?.label}</span>
              {shortLabel ? <span className="sm:hidden">{shortLabel}</span> : null}
              <TriggerGlyph open={picker.open} />
            </NavigationMenuPrimitive.Trigger>
            {/* ⛔ COLLAPSED BY CSS, NEVER BY THE `hidden` ATTRIBUTE (Seobility crawl 7, 2026-11-25: a crawler skipped the
                footer's links under [hidden]; e2e/ci/crawler-html.spec.ts fails any word under [hidden] in the HTML a crawler
                reads). Base UI marks a closed keepMounted Content `hidden`; `hidden={false}` overrides it (element props merge
                last) and the class collapses it instead — WHERE IT SITS INLINE, in this Item: the server HTML and the page before
                the menu first opens. Moved into the popup it is shown, and the popup's own open state and exit animation decide
                (the Positioner's, as Base UI intends), so the rows fade with the card instead of vanishing on its first frame. */}
            <NavigationMenuPrimitive.Content keepMounted hidden={false} className="w-64 in-data-link-select-inline:hidden">
              <div className="flex items-center gap-2 border-b border-border px-3 py-2.5">
                <Search className="h-4 w-4 shrink-0 text-ink-4" aria-hidden="true" />
                <input
                  ref={searchRef}
                  type="search"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  // The Combobox card's keys: ↓ goes to the first row shown, Enter picks it once something is typed, and every
                  // other key edits the text (←/→/Home/End move the caret, not the menu's focus: the Content is a composite).
                  onKeyDown={(e) => {
                    if (e.key === 'Escape' || e.key === 'Tab') return
                    e.stopPropagation()
                    const first = listRef.current?.querySelector<HTMLAnchorElement>('li:not([hidden]) a')
                    if (e.key === 'ArrowDown' && first) { e.preventDefault(); first.focus() }
                    if (e.key === 'Enter' && !isComposingEnter(e) && first && q) { e.preventDefault(); first.click() }
                  }}
                  placeholder={tr('Search', 'Tìm kiếm')}
                  aria-label={label}
                  className="min-w-0 flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-ink-4"
                />
              </div>
              {!options.some(matches) && (
                <p className="px-3 py-6 text-center text-sm text-body">{tr('No matches', 'Không có kết quả')}</p>
              )}
              <ul ref={listRef} className="relative max-h-60 overflow-y-auto overflow-x-hidden p-1.5 scroll-thin">
                {options.map((o) => {
                  const isActive = o.value === value
                  const link = hrefOf(o.value)
                  return (
                    <li key={o.value} hidden={!matches(o)}>
                      <NavigationMenuPrimitive.Link
                        href={link.href}
                        hrefLang={link.hrefLang}
                        lang={link.lang}
                        active={isActive}
                        onClick={(e) => {
                          if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return
                          e.preventDefault()
                          setQuery('')
                          picker.onRootOpenChange(false)
                          if (!isActive) onChange(o.value)
                        }}
                        className={itemClassName(isActive)}
                      >
                        <span className="truncate">{o.label}</span>
                        {isActive && <Check className="h-4 w-4 shrink-0" />}
                      </NavigationMenuPrimitive.Link>
                    </li>
                  )
                })}
              </ul>
            </NavigationMenuPrimitive.Content>
          </NavigationMenuPrimitive.Item>
        </NavigationMenuPrimitive.List>
        <NavigationMenuPrimitive.Portal keepMounted>
          <NavigationMenuPrimitive.Backdrop className={BACKDROP_Z} />
          {/* ⚠️ THE SIZE VARIABLES ARE NOT DECORATION. The menu measures its content and places the card from them (an adaptive
              origin, so a flipped card stays anchored while it resizes); a card that does not take them was placed a whole card
              height above the trigger, and below it once the search shrank the list (measured on the preview, 2026-12-06). */}
          <NavigationMenuPrimitive.Positioner
            side="bottom"
            align="start"
            sideOffset={6}
            collisionPadding={8}
            className={cn(POSITIONER_Z, 'h-(--positioner-height) w-(--positioner-width) max-w-(--available-width)')}
          >
            <NavigationMenuPrimitive.Popup className={cn(POPUP_CARD, 'relative h-(--popup-height) w-(--popup-width)')}>
              <NavigationMenuPrimitive.Viewport className="relative size-full overflow-hidden" />
            </NavigationMenuPrimitive.Popup>
          </NavigationMenuPrimitive.Positioner>
        </NavigationMenuPrimitive.Portal>
      </NavigationMenuPrimitive.Root>
      {picker.surface === 'sheet' && (
        <Suspense fallback={null}>
          <LazyOptionSheet {...picker.sheet} title={label} options={options} value={value} searchable />
        </Suspense>
      )}
    </div>
  )
}
