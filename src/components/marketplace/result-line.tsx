'use client'

import * as React from 'react'
import { PhoneHint } from '@/hooks/phone-hint'
import { Bookmark } from '@/components/ui/icons'

import { RemovableBadge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
  BreadcrumbSeparator,
} from '@/components/ui/breadcrumb'
import { useLanguage } from '@/context/language-context'
import { cn } from '@/lib/utils'
import { groupVnd, moneyLocale } from '@/lib/vnd'

/**
 * THE RESULT LINE — the one sentence the explorer says back to the user after every tap:
 * how many things they are looking at, which taps got them here, which filters are on, and
 * (once it is worth it) an offer to keep this search.
 *
 * PURE AND PROPS-DRIVEN ON PURPOSE. It owns no filter state, no URL, no query. The explorer
 * (which owns all three) hands it a count, a ladder and an ORDERED list of active filters, and
 * gets back callbacks. That is what makes it testable without a router, a DB or a network — and
 * what stops the third copy of the chip row appearing (there are two hand-rolled ones inside
 * `listings-explorer.tsx` today, in `renderSaveBox` and `renderEmptyState`, and they have already
 * drifted apart: one wraps chips at `text-xs font-semibold` in a brand-50 tray, the other at
 * `rounded-xl` with no tray at all).
 */

/** tr from useLanguage(), passed explicitly into the pure helpers so they are testable
 *  without a LanguageProvider. Signature matches LanguageContextProps['tr'] exactly. */
export type TrFn = (en: string, vi?: string) => string

/** One rung of the ladder the user climbed: "Vehicles" › "Manual" › "Honda" › "Vision". */
export type ResultCrumb = {
  /** Already localised by the caller — these are taxonomy words, and the taxonomy owns
   *  its own en/vi fields (see src/lib/taxonomy.ts). */
  label: string
  /** Optional: makes this rung a control that climbs back down to it. The LAST rung is
   *  always inert (it is where you are), whatever this says. */
  onSelect?: () => void
}

/**
 * One active filter. ⚠️ These arrive as an ARRAY, never a Set or a `Record<facet, value>`,
 * because THE ORDER IS DATA: the row must read back in the order the user picked, so the
 * newest choice is the last chip and the first thing to reach for is the thing they just did.
 * A record would hand us insertion order by accident and lose it the moment a value is
 * replaced rather than added (re-assigning an existing key keeps its ORIGINAL position, so
 * changing the district would leave the district chip stranded at position 1).
 */
export type ResultFilter = {
  /**
   * Stable identity — the facet key ('district', 'brand', 'price') is fine, INCLUDING for a
   * facet the user can pick twice. ResultLine identifies a chip by `id` + `label` (that pair is
   * both the React key and the focus-restore identity), so two districts keyed 'district' are
   * safe. Two chips identical in BOTH id and label are the same filter listed twice, which is a
   * caller bug and warns in development.
   */
  id: string
  /** Visible chip text, already localised. */
  label: string
  onRemove: () => void
  /** Optional: tapping the chip's LABEL re-opens this filter. It never removes — see the
   *  RemovableBadge header for why. */
  onReopen?: () => void
}

export type ResultLineProps = {
  /** Total matching listings. Clamped to a non-negative integer before formatting.
   *  `null` = there is no answer to count (the request for these filters failed): the line prints
   *  no number rather than the previous filters' one, and keeps its node (live region, focus target). */
  count: number | null
  /**
   * The words the count answers, when the feed is a search ("honda"). With it the count reads as the
   * results header — "1,204 results for “honda”" / "1.204 kết quả cho “honda”" (E-RESULTS, owner O-13,
   * 2026-09-30) — instead of a bare "1,204 listings" that does not say what it counts. Omit on a feed
   * with no words (the undirected home, a category browse): the count keeps its plain form there.
   */
  term?: string
  /**
   * How many filters are APPLIED, when that is more than the chips drawn — the explorer drops a chip
   * whose value a facet pill already shows (E-ACTIVE, O-14), but "Clear all" still clears those. Only the
   * "Clear all" threshold reads it; the chips are always exactly `filters`. Defaults to `filters.length`.
   */
  appliedCount?: number
  /** The ladder, root first. Omit/empty for an unfiltered feed. */
  crumbs?: ResultCrumb[]
  /** Active filters IN PICK ORDER. See ResultFilter. */
  filters: ResultFilter[]
  /** THE CALLER DECIDES. The rule is `shouldOfferSaveSearch(filters.length)` — offered from
   *  the SECOND filter tap on — but the explorer may also have already saved this search, or
   *  be showing a signed-out visitor, and the primitive cannot know either. */
  showSaveSearch?: boolean
  onSaveSearch?: () => void
  /** Optional: renders "Clear all" beside the chips, only when there is more than one to clear. */
  onClearAll?: () => void
  /**
   * Below `sm`, put the two halves on DIFFERENT rows: the chips stay on the toolbar row and the
   * count + path drop to a full-width caption under it.
   *
   * ⚠️ IT IS AN OPT-IN PROP RATHER THAN A CLASS THE CALLER PASSES IN, AND THAT DISTINCTION IS A
   * REVIEW FINDING. The first version put the `max-sm:order-*` / `max-sm:w-full` classes on
   * unconditionally and argued they were inert unless the caller also set the root to
   * `display: contents`. Only the REORDERING PAST A SIBLING needs `contents`; `order`, `w-full`
   * and `flex-none` apply to any flex child — so a second call site would silently render the
   * chips BEFORE the count under 640px, with half one at 100% width shoving the other into
   * page-level horizontal overflow (opus). There is exactly one call site today, which is why it
   * was invisible; a prop makes the behaviour travel with the intent instead of with a class name.
   *
   * ⚠️ THE CALLER STILL OWES `max-sm:contents` ON `className` for the split to reach across its
   * siblings — see the mount in listings-explorer.tsx. This prop turns the classes on; that one
   * dissolves the box they need to escape.
   */
  splitOnMobile?: boolean
  /**
   * ⛔ ON A PHONE THE CHIPS LIVE IN THE STICKY FILTER ROW (owner, 2026-11-10 — PhoneFilterChips): the caller passes no
   * filters and no Clear all here, and the count half takes the line beside the view pill instead of a line of its own.
   */
  chipsInStrip?: boolean
  /**
   * A control pinned at the END OF THE COUNT ROW, outside its scroller — the phone's labelled "Save search"
   * pill (UX3 JOIN-SAVE). The count + path half keeps scrolling on its own; this sits beside it at its own
   * width, so a long breadcrumb can never push it off screen. The CALLER decides where it shows (the
   * explorer passes an `sm:hidden` pill: from sm the save offer lives with the view modes). Omitted, the
   * half renders exactly as before — one scroller, no wrapper.
   */
  countTrailing?: React.ReactNode
  /**
   * Extra classes for the count itself — the live `<p>`. The explorer's undirected phone row hides it visually
   * (sr-only, behind the E-SSR mask gate) because the same number is drawn on the title's line there (owner,
   * 2026-10-18: one compact line); the live region itself never moves or doubles.
   */
  countClassName?: string
  className?: string
}

/**
 * ⚠️ THE SAVE-SEARCH THRESHOLD, EXPORTED SO THERE IS ONE COPY OF IT.
 * One filter is browsing; two is an intent worth keeping. Offering at the first tap trains
 * people to dismiss the offer, and offering only at the fourth means almost nobody sees it.
 *
 * ⚠️ IT COUNTS ACTIVE FILTERS, NOT TAPS, AND THE TWO ARE NOT THE SAME. The spec says "after
 * the second filter tap"; a user who picks a district and then CHANGES that district has
 * tapped twice and still has one chip, so no offer appears. That is deliberate rather than
 * unnoticed: tap history is not in these props and a pure component cannot invent it, and of
 * the two readings the ACTIVE-FILTER one is the honest signal — it asks "is this search
 * specific enough to be worth keeping?", which is the question the offer is really about. A
 * caller that genuinely wants tap-count semantics owns the history and can pass
 * `showSaveSearch` from it — but only to SUPPRESS; the floor below still applies.
 */
export const SAVE_SEARCH_MIN_FILTERS = 2
export function shouldOfferSaveSearch(activeFilterCount: number): boolean {
  return activeFilterCount >= SAVE_SEARCH_MIN_FILTERS
}

/**
 * How long a pending focus-restore stays armed. Long enough for a router transition to land,
 * short enough that a removal the caller silently drops cannot move focus later in the session.
 * If it expires the user simply keeps the focus behaviour they have today — no regression.
 */
const FOCUS_INTENT_TTL_MS = 5000

/**
 * "2,418 listings" / "2.418 tin đăng".
 *
 * ⚠️ VIETNAMESE HAS NO PLURAL INFLECTION, so this does NOT build an English string and
 * translate it. It picks the NOUN per language and lets each language answer the plural
 * question its own way: `tr('listing', …)` and `tr('listings', …)` are two independent
 * catalogue entries, and the Vietnamese side of both is the same invariant "tin đăng". If
 * this instead did `tr(\`${n} listings\`)` it would be wrong twice over — it would ask a
 * translator to inflect a noun that does not inflect, AND a template literal is invisible to
 * `scripts/gen-ui-strings.mjs` (it harvests quoted `tr(` arguments only), so the string would
 * never reach the catalogue and all eleven machine-translated languages would fall back to
 * English. Both halves here are plain single-quoted literals with no apostrophes, which is
 * what the harvester can actually see.
 *
 * ⚠️ KNOWN LIMIT, STATED SO NOBODY READS MORE INTO THIS THAN IT DOES: the split is BINARY
 * (one / not one). That is exactly right for en and for vi, and wrong for the Slavic
 * languages in the roster — Russian needs three forms (1 / 2–4 / 5+), so "2,418 listings"
 * translated word-for-word lands on the wrong one. Closing that needs `Intl.PluralRules`
 * and a plural-aware catalogue entry; measured, the repo contains ZERO uses of
 * `Intl.PluralRules` today, so this is a pre-existing app-wide gap and not something this
 * line introduces. Do not "fix" it here by adding English plural rules — that is the
 * failure this helper exists to avoid.
 *
 * ⚠️ THE NUMBER GOES THROUGH `groupVnd`, NOT `formatCount`. formatCount is the repo's COMPACT
 * count formatter and it is the wrong tool here: measured, `formatCount(2418)` returns '2.4k'
 * (src/lib/vnd.test.ts pins the same behaviour at 1200 → '1.2k'), which throws away the exact
 * figure this line exists to state. `groupVnd` is the grouping half of the same module and is
 * the only thing that gets the Vietnamese separator right — vi groups thousands with a DOT
 * ("2.418"), en with a comma ("2,418"). The test file asserts both, and asserts the
 * formatCount value too so the reason this call is not formatCount cannot rot silently.
 */
export function resultCountLabel(count: number, lang: string, tr: TrFn): string {
  const safe = Number.isFinite(count) ? Math.max(0, Math.trunc(count)) : 0
  const n = groupVnd(String(safe), moneyLocale(lang))
  const noun = safe === 1 ? tr('listing', 'tin đăng') : tr('listings', 'tin đăng')
  return `${n} ${noun}`
}

/**
 * The results header for a search: "1,204 results for “honda”" / "1.204 kết quả cho “honda”" (E-RESULTS,
 * O-13). Same grouping as `resultCountLabel`; the words are data and are spliced in after tr(), for the
 * harvester reason given on `removeFilterLabel` below. A blank term falls back to the plain count.
 */
export function resultsForLabel(count: number, term: string, lang: string, tr: TrFn): string {
  const words = term.trim()
  if (!words) return resultCountLabel(count, lang, tr)
  const safe = Number.isFinite(count) ? Math.max(0, Math.trunc(count)) : 0
  const n = groupVnd(String(safe), moneyLocale(lang))
  const phrase = safe === 1 ? tr('{n} result for {q}', '{n} kết quả cho {q}') : tr('{n} results for {q}', '{n} kết quả cho {q}')
  return phrase.replace('{n}', n).replace('{q}', `“${words}”`)
}

/**
 * Accessible name for a chip's ✕: "Remove Thảo Điền" / "Bỏ Thảo Điền".
 *
 * The verb is a catalogue string, the value is data, and they are joined here rather than
 * inside tr() for the harvester reason above. Vietnamese uses "Bỏ" (drop) rather than "Xóa"
 * (delete): the filter is being lifted, not destroyed, and "Xóa Thảo Điền" reads like it
 * deletes the district.
 *
 * ⚠️ SAME KNOWN LIMIT AS THE PLURAL, AND FOR THE SAME REASON: this hard-codes VERB-THEN-VALUE
 * word order. That is right for en and vi and wrong for a verb-final language; a language whose
 * grammar wants the value first cannot express that, because `tr()` translates a whole string
 * and has no placeholder form to reorder around. The alternative — putting the value inside the
 * tr() literal — is strictly worse: the string becomes unharvestable AND unbounded (one
 * catalogue entry per district). Fixing this properly means a placeholder-aware catalogue, which
 * is an app-wide change. Every screen-reader user still hears the value, which is the property
 * that mattered enough to build this helper.
 */
export function removeFilterLabel(label: string, tr: TrFn): string {
  return `${tr('Remove', 'Bỏ')} ${label}`
}

/** The count + path half's own scroller classes — the half IS the scroller unless something is pinned beside it. */
const COUNT_SCROLLER = 'flex-nowrap overflow-x-auto overscroll-x-contain scrollbar-none whitespace-nowrap'
/**
 * ⛔ A SCROLLER ONLY WITH SOMETHING IN IT TO TAB TO (P09, 2026-12-15; WCAG 2.1.1, axe scrollable-region-focusable on every phone search):
 * the count alone — 1px wide on a phone, where it is read and not shown — was a scroll box no keyboard could reach. Alone, it is cut
 * with an ellipsis; the words it may lose are the search term, which the search box shows.
 */
const COUNT_ALONE = 'flex-nowrap overflow-hidden whitespace-nowrap [&>p]:truncate'

/**
 * The count + path half. Without `trailing` it is ONE box that is both the flex item and the scroller —
 * byte for byte the element this line always rendered. With `trailing` the scroller moves INSIDE and the
 * control sits after it, outside the scroll, at its own width (the chips half below does the same for
 * "Clear all" — see its note).
 */
function CountHalf({ trailing, scrolls, className, children }: { trailing?: React.ReactNode; scrolls: boolean; className: string; children: React.ReactNode }) {
  const run = scrolls ? COUNT_SCROLLER : COUNT_ALONE
  if (trailing == null) return <div className={cn(className, run)}>{children}</div>
  return (
    <div className={className}>
      <div className={cn('flex min-w-0 flex-1 items-center gap-x-2 sm:gap-x-3', run)}>{children}</div>
      {trailing}
    </div>
  )
}

export function ResultLine({
  count,
  crumbs,
  filters,
  showSaveSearch = false,
  onSaveSearch,
  onClearAll,
  splitOnMobile = false,
  className,
  term,
  appliedCount,
  countTrailing,
  countClassName,
  chipsInStrip = false,
}: ResultLineProps) {
  const { lang, tr } = useLanguage()
  const ladder = crumbs ?? []
  // ⚠️ THE THRESHOLD IS ENFORCED HERE, NOT ONLY ADVERTISED. `showSaveSearch` can only ever
  // SUPPRESS the offer (already saved, signed out, a surface where it makes no sense) — it
  // cannot bring it forward. Exporting `shouldOfferSaveSearch` and then not applying it would
  // leave the rule as a suggestion, and `filters={[]} showSaveSearch` would render an offer to
  // save nothing. One filter is browsing; two is an intent worth keeping.
  const saveSearch = showSaveSearch && !!onSaveSearch && shouldOfferSaveSearch(filters.length)
  const clearAll = !!onClearAll && Math.max(filters.length, appliedCount ?? 0) > 1

  // ONE identity for a chip, used for the React key AND for knowing when its removal has landed.
  // id ALONE is not enough: a multi-select facet ("district" twice) is a perfectly reasonable
  // thing for a caller to produce, and keying by facet alone would make React reconcile the two
  // chips as one — removing one could leave the other showing the removed label. Pairing in the
  // label makes it unique for free and stays position-independent.
  //
  // ⚠️ JSON, NOT `${id}::${label}`. Both halves are free-form caller strings, so ANY literal
  // separator can appear inside them: `{id:'a::b', label:'c'}` and `{id:'a', label:'b::c'}`
  // produce the same joined string and React would reconcile two different filters as one.
  // JSON.stringify escapes its own delimiters, so the encoding is unambiguous by construction
  // rather than by hoping no label contains the magic characters.
  const chipKey = (f: ResultFilter) => JSON.stringify([f.id, f.label])

  // ⚠️ A TRUE DUPLICATE (same id AND same label) IS NAMED OUT LOUD IN DEV — it is the same filter
  // listed twice, which no correct caller produces, and it is the one shape `chipKey` cannot
  // disambiguate. Warned from an EFFECT keyed on the chip identities, not from the render body:
  // a warning in render fires twice under StrictMode and again on every re-render of a caller
  // that rebuilds `filters` inline, which is how a useful warning becomes noise people filter out.
  const chipKeys = filters.map(chipKey)
  const chipKeySignature = JSON.stringify(chipKeys)
  React.useEffect(() => {
    if (process.env.NODE_ENV === 'production') return
    const keys: string[] = JSON.parse(chipKeySignature)
    const dup = keys.find((k, i) => keys.indexOf(k) !== i)
    if (dup) {
      console.warn(
        `<ResultLine>: duplicate filter chip ${dup}. A chip is identified by id + label — two chips ` +
          'identical in both are the same filter twice, and React cannot tell them apart for keying ' +
          'or for focus restore. (Re-using an `id` across a multi-select facet is fine; re-using id ' +
          'AND label is not.)',
      )
    }
  }, [chipKeySignature])

  /**
   * ⚠️ REMOVING A CHIP MUST NOT DROP KEYBOARD FOCUS ON THE FLOOR.
   *
   * The ✕ that was activated is the element that unmounts, so without this a keyboard or
   * switch user presses Enter on "Remove Honda" and focus resets to <body> — they then have to
   * traverse the whole page again to remove a second filter, and the only feedback is a polite
   * live region they may already have talked over. Removing three filters means three full
   * re-traversals. Mouse users never see it, which is why it survives review.
   *
   * Destination: the ✕ that took the removed one's place (or the last one, if the tail went),
   * so repeated removals stay under the same finger; and the COUNT when the row empties,
   * because it is the surviving anchor and the thing that just changed.
   *
   * ⚠️ THE INTENT IS NOT "THE NEXT RENDER" — REMOVAL IS NOT NECESSARILY SYNCHRONOUS, AND THE
   * FIRST VERSION OF THIS ASSUMED IT WAS. A caller that removes a filter by pushing a URL gets
   * its new props an async transition later, and a caller that builds `filters` inline gets a
   * fresh array identity on EVERY render. So "fire on the next `filters` change" fires on a
   * render where the chip is still there: it focuses the ✕ that is about to unmount, clears the
   * intent, and then focus lands on <body> anyway — the exact bug this exists to prevent, now
   * silent. Three reviewer families converged on it; the test harness could not see it because
   * a `useState` parent removes in the same commit.
   *
   * So the intent names WHAT it is waiting for and is only consumed once that is true:
   *   · a chip removal waits for that chip's KEY (id + label) to be GONE from `filters`;
   *   · "Clear all" waits for the list to be EMPTY.
   * Three further guards keep an unresolved intent from becoming a delayed focus steal:
   *   · it is dropped if the user has already put focus somewhere (we only ever reclaim focus
   *     that our own unmount dropped, which shows up as <body>);
   *   · it expires, so a removal the caller rejects or debounces away cannot fire minutes later;
   *   · nothing arms it except our own controls, so an unrelated filters change never triggers it.
   */
  const listRef = React.useRef<HTMLUListElement | null>(null)
  const countRef = React.useRef<HTMLParagraphElement | null>(null)
  const focusIntent = React.useRef<{ index: number; id: string | null; count: number; at: number } | null>(null)

  /**
   * ⚠️ ONLY ARM THE RESTORE IF THE ROW ACTUALLY HELD FOCUS. This is the whole precondition, and
   * skipping it makes the feature actively harmful on the platform this app is built for.
   *
   * Restoring focus is only ever "give back what my unmount took" — and a TOUCH TAP never takes
   * it. iOS Safari does not focus a <button> on tap (nor does Safari/Firefox on macOS for a mouse
   * click), so activeElement stays <body>. Without this check a phone user taps ✕, scrolls two
   * screens down while the URL push is in flight, and when it lands `.focus()` fires on a chip
   * and drags the viewport back up to the filter row. The suite could never see it because
   * user-event always focuses what it clicks.
   *
   * "Was focus inside our list?" is exactly the right question: true for keyboard and switch
   * users (the ✕ they activated is in there), false for every pointer tap that did not focus.
   */
  const armFocusRestore = (intent: { index: number; id: string | null }) => {
    const active = document.activeElement
    if (!active || !listRef.current?.contains(active)) return
    focusIntent.current = { ...intent, count: filters.length, at: Date.now() }
  }

  React.useEffect(() => {
    const intent = focusIntent.current
    if (!intent) return
    if (Date.now() - intent.at > FOCUS_INTENT_TTL_MS) {
      focusIntent.current = null
      return
    }
    // Still pending — leave it armed. This is the render the old version got wrong.
    //
    // Matched on the CHIP KEY, not on `id`: with `id` alone, a caller with two districts both
    // keyed 'district' would never see this resolve (the sibling keeps the id alive), the intent
    // would sit armed until the TTL, and focus would land on <body> — the exact regression this
    // effect exists to prevent, in the exact state the dev warning above tolerates.
    //
    // ⚠️ AND THE ROW MUST ACTUALLY HAVE SHRUNK. A key can stop existing without anything being
    // removed: the key contains the localised label, so switching language mid-flight retires
    // every key at once, and a facet REPLACE or a background refetch can retire one. Any of
    // those would otherwise resolve the intent early — focus would be restored to a chip that is
    // still there, the intent would be spent, and when the real removal landed a moment later
    // focus would drop to <body> after all. Our own ✕ always removes exactly one chip, so
    // requiring the count to fall is free here and excludes every one of those look-alikes.
    // "Clear all" resolves on EMPTY or on any shrink: a caller whose clear legitimately keeps a
    // pinned chip would otherwise never resolve, sit until the TTL, and strand focus on <body>.
    const shrank = filters.length < intent.count
    const done = intent.id == null ? filters.length === 0 || shrank : shrank && !chipKeys.includes(intent.id)
    if (!done) return
    focusIntent.current = null
    // ⚠️ "DID THE USER CHOOSE THIS?" — NOT "IS IT <body>?". The first version bailed out unless
    // activeElement was exactly <body>, which disarmed the restore in the case it was written
    // for: a caller that removes a filter by pushing a URL gets the App Router's focus-and-scroll,
    // which parks focus on the changed SEGMENT ROOT — not <body> — so the guard declined and the
    // keyboard user was left stranded anyway. The distinguishing property is not the tag, it is
    // whether the element is something a user could have TABBED to: a real control has
    // tabIndex >= 0, while a scroll/segment container is a tabindex="-1" programmatic target.
    // So we yield to a deliberate choice and reclaim focus from a container that merely caught it.
    const active = document.activeElement as HTMLElement | null
    const userChose =
      !!active &&
      active !== document.body &&
      active !== document.documentElement &&
      (active.tabIndex >= 0 || active.isContentEditable)
    if (userChose) return
    // ⚠️ `preventScroll: true` — MOVE THE FOCUS RING, NEVER THE VIEWPORT. `armFocusRestore` asks
    // whether the row held focus, which separates keyboard from pointer only on WebKit: Blink
    // (Chrome, Edge, Android) and Firefox on Windows/Linux DO focus a <button> on click, so a
    // pointer user arms the intent there too. If their removal is async and they scroll into the
    // results while it is in flight, a plain .focus() scrolls the chip back into view and yanks
    // the page out from under them. preventScroll keeps the accessibility win (focus continues
    // where the user was working, so the next Enter removes the next filter) and drops the only
    // harmful half, in every engine, for every activation type — which is why it is the fix
    // rather than a better guess about which input device was used.
    const xs = listRef.current?.querySelectorAll<HTMLElement>('[data-slot="removable-badge-remove"]')
    if (xs && xs.length > 0) xs[Math.min(intent.index, xs.length - 1)].focus({ preventScroll: true })
    else countRef.current?.focus({ preventScroll: true })
    // ⚠️ KEYED ON THE CHIP SIGNATURE, NOT ON THE `filters` ARRAY IDENTITY. A string dep means the
    // effect runs exactly when the set of chips actually changed — it cannot be starved by a
    // caller that mutates and re-uses the same array (no new reference, no effect, dangling
    // intent), and it does not re-run on the identity churn of a caller that rebuilds the array
    // inline every render. Everything the body reads is derived from that signature.
    // (Measured, because a reviewer expected the opposite: `npx eslint` on this file reports no
    // `react-hooks/exhaustive-deps` finding — the repo's flat config runs the React Compiler
    // lint, and the rule is not error-level here. If it is ever turned on, the honest response is
    // a narrow disable with this paragraph as the reason, not widening the dep back to `filters`.)
  }, [chipKeySignature])

  return (
    /* ⚠️ ONE LINE, SPLIT IN HALF — NOT A COLUMN (owner, 2026-08-12: "the selection line and chips
       are on top of each other rather than this put them in one line. divide available space into
       2 and give each half if overflow make it scrollable").
       Each half is `flex-1 basis-1/2`, so with both present they share the row evenly and with
       only one present it takes the whole width — a breadcrumb should not sit in half a row when
       there are no chips beside it.
       ⚠️ EACH HALF SCROLLS INSTEAD OF WRAPPING, which is what keeps this to one line at any
       length. That needs THREE things together and they are easy to half-apply: `flex-nowrap` so
       items stay on the line, `overflow-x-auto` so the overflow is reachable rather than clipped,
       and `min-w-0` because a flex item defaults to min-content width — without it the half
       refuses to shrink, pushes its sibling out, and the page gains a horizontal scrollbar
       instead of the half gaining one.
       ⚠️ IT IS DELIBERATELY THINNER ON A PHONE (owner, 2026-08-12: "move this line below right
       above products but thinner make sure it has good harmony"). At 390px this line is a CAPTION
       over the grid, not a control row: the count drops to `text-xs` so it sits in the same tier
       as the crumbs beside it rather than shouting over them, and the gaps tighten by 4px. At sm+
       nothing changes — there the line shares a row with the section heading and the view modes,
       and `text-sm` is what keeps it level with them.

       ⚠️ ON A PHONE THE TWO HALVES GO TO DIFFERENT ROWS, AND THE `max-sm:*` CLASSES BELOW ARE
       INERT UNTIL A CALLER ASKS FOR IT (owner, 2026-08-12: "put the chips to the empty space to
       the left of save search on mobile"). A phone cannot fit both halves side by side — measured
       at 390px they were 179px each, which is one truncated chip and a breadcrumb scrolled out of
       sight — so the CHIPS ride the toolbar row, in the gap the sr-only heading leaves beside Save
       search, and the count + path drop to a full-width caption against the grid.

       The caller opts in by setting this root to `display: contents` under sm (listings-explorer
       passes `max-sm:contents`), which dissolves this box so the halves become flex items of the
       ROW and the `max-sm:order-*` below can place them independently. Without that they are
       ordinary children of this flex box and every `max-sm:` class here is a no-op — which is why
       they are scoped to `max-sm` rather than left unprefixed: an unscoped `order-2` on the second
       half would REVERSE the two at desktop, where DOM order is the layout. */
    <div data-slot="result-line" className={cn('flex items-center gap-x-2 sm:gap-x-3', className)}>
      <CountHalf
        trailing={countTrailing}
        scrolls={ladder.some((c, i) => i < ladder.length - 1 && !!c.onSelect)}
        className={cn(
          'flex min-w-0 flex-1 basis-1/2 items-center gap-x-2 sm:gap-x-3',
          // The chips moved to the phone's filter row (PhoneFilterChips): the count shares ITS line with the view pill.
          splitOnMobile && (chipsInStrip ? 'max-sm:order-4 max-sm:min-w-0 max-sm:flex-1 max-sm:basis-0' : 'max-sm:order-last max-sm:w-full max-sm:flex-none max-sm:basis-auto'),
        )}
      >
        {/* The count changes on every tap and the change is the whole feedback loop, so it is
            announced. `polite` — it must never interrupt what a screen reader is reading; the
            user is mid-gesture and will hear it at the next pause.
            `tabIndex={-1}` makes it a programmatic focus destination only (never in the tab
            order) for the last-chip-removed case above. */}
        <p ref={countRef} tabIndex={-1} aria-live="polite" className={cn('text-xs font-bold text-ink sm:text-sm', countClassName)}>
          {count === null ? null : term?.trim() ? resultsForLabel(count, term, lang, tr) : resultCountLabel(count, lang, tr)}
        </p>

        {ladder.length > 0 && (
          // ⚠️ THE LADDER AND THE CHIPS ARE TWO DIFFERENT THINGS AND EACH NAMES ITSELF.
          // An earlier draft put "Filters applied" here, on the TAXONOMY path — so a screen
          // reader announced the category ladder as the filters, and the list that actually
          // holds the filters was unlabelled. Worse, a deep category with zero filters still
          // announced "Filters applied". The nav is the category path; the <ul> below is the
          // filters. (ui/breadcrumb hardcodes an untranslated aria-label="breadcrumb", which is
          // why this is passed at all rather than left to the primitive.)
          <Breadcrumb aria-label={tr('Category', 'Danh mục')}>
            {/* ⚠️ `flex-nowrap` OVERRIDES THE PRIMITIVE, WHICH SHIPS `flex-wrap`. ui/breadcrumb
                is built to wrap a long path onto a second line; this line must not — its half is
                a scroller, and a wrapping crumb pushed "MacBook" under "Electronics › Apple" and
                doubled the row's height. Verified against the computed style, not assumed:
                getComputedStyle(list).flexWrap read "wrap" before this. */}
            <BreadcrumbList className="flex-nowrap gap-1 text-xs">
              {ladder.map((c, i) => {
                // The LAST rung is where you are standing: always inert, always
                // `aria-current="page"` (BreadcrumbPage), whatever the caller passed — a link
                // back to the page you are on is noise for keyboard and screen-reader users.
                // An earlier rung is a control only if the caller gave it somewhere to go; the
                // ladder is a receipt first and a navigation affordance second.
                const last = i === ladder.length - 1
                let rung: React.ReactNode
                if (last) rung = <BreadcrumbPage>{c.label}</BreadcrumbPage>
                else if (!c.onSelect) rung = <span>{c.label}</span>
                else
                  rung = (
                    <BreadcrumbLink render={<Button type="button" variant="bare" size="none" />} onClick={c.onSelect}>
                      {c.label}
                    </BreadcrumbLink>
                  )
                return (
                  <React.Fragment key={`${c.label}-${i}`}>
                    {i > 0 && <BreadcrumbSeparator />}
                    <BreadcrumbItem>{rung}</BreadcrumbItem>
                  </React.Fragment>
                )
              })}
            </BreadcrumbList>
          </Breadcrumb>
        )}
      </CountHalf>

      {(filters.length > 0 || saveSearch || clearAll) && (
        // ⚠️ THE SCROLLER MOVED OFF THIS HALF AND ONTO THE <ul> INSIDE IT (owner, 2026-08-12:
        // "chips shouldnt overflow clear all button"). While the HALF scrolled, "Clear all" and
        // "Save search" were inside the scrolling content — so a run of chips wide enough to
        // overflow pushed the control for GETTING RID OF THEM off-screen, reachable only by
        // scrolling past the very thing you wanted to clear. Now the chips scroll and the two
        // buttons are pinned siblings; see the <ul> and the `shrink-0` on each button below.
        //
        // ⚠️ `basis-auto` ON A PHONE, DELIBERATELY, AND IT WAS `basis-0` FOR ONE ROUND. From zero
        // this half always laid out beside Save search and the view modes and squeezed itself into
        // whatever they left (~178px of a 366px row). The owner asked for the opposite once the
        // chips no longer fit — "when chips overflow the line the view selector box goes to next
        // lines right side" — and `auto` is what does it: a wrapping flex line is packed from
        // flex-BASIS, so a chip run wider than the space left over breaks the line and takes the
        // whole width, and the cluster drops to the next line (right-aligned by its own `ml-auto`
        // in listings-explorer.tsx). Short runs still share the row.
        // (A `{/* … */}` here would be a SYNTAX ERROR, not a comment — this is expression
        //  position, inside a `&&`, and a JSX comment is only valid as a child.)
        <div
          className={cn(
            'flex min-w-0 flex-1 basis-1/2 flex-nowrap items-center gap-x-2 sm:gap-x-3',
            splitOnMobile && 'max-sm:order-2 max-sm:basis-auto',
          )}
        >
          {filters.length > 0 && (
            // ⚠️ THE LIST HOLDS FILTERS AND NOTHING ELSE. "Clear all" and "Save search" used to
            // be <li>s in here, which made two filters announce as "Filters, list, 4 items" and
            // put non-filters inside a list named "Filters". They are siblings of the list now.
            //
            // ⚠️ `role="list"` IS NOT REDUNDANT. Tailwind's preflight sets `list-style: none` on
            // every ul, and Safari/VoiceOver drop list semantics from an unstyled-marker list —
            // so without this the count ("3 filters") is not announced at all. Restating the
            // implicit role is WebKit's own documented mitigation.
            //
            // ⚠️ RENDERED STRAIGHT FROM `filters`, IN ARRAY ORDER — no sort, no group-by-facet,
            // no Object.keys(). Pick order is the contract (see ResultFilter) and any tidying
            // here would quietly break it.
            <ul
              ref={listRef}
              role="list"
              aria-label={tr('Filters', 'Bộ lọc')}
              // ⚠️ THIS IS THE SCROLLER, NOT THE HALF AROUND IT — that is what keeps "Clear all"
              // and "Save search" on screen no matter how many chips there are (see the half's
              // note). flex-nowrap keeps the chips on one line inside it; `flex-1 min-w-0` lets
              // the list shrink below its content so the overflow becomes ITS scrollbar rather
              // than the page's.
              // ⚠️ `-my-2.5 py-2.5` IS THE ✕'s HIT AREA, NOT SPACING. A scroller clips on BOTH
              // axes (overflow-x: auto computes overflow-y to auto), so the chip ✕'s 10px vertical
              // extender (ui/badge.tsx, RemovableBadge) was cut back to this list's 28px box. The
              // padding gives it room inside the clip; the equal negative margin keeps the row's
              // layout exactly where it was.
              className="-my-2.5 flex min-w-0 flex-1 flex-nowrap items-center gap-1.5 overflow-x-auto overscroll-x-contain py-2.5 scrollbar-none"
            >
              {filters.map((f, i) => (
                // ⚠️ `min-w-0` IS LOAD-BEARING, NOT TIDINESS. A flex item defaults to
                // `min-width: auto`, i.e. its min-content width — and the chip's label is
                // `whitespace-nowrap` (Badge's base) so its min-content width is the WHOLE
                // string. Without this the <li> cannot shrink, `max-w-full` on the badge
                // resolves against a content-sized parent and never bites, and the label's
                // `truncate` never fires: "honda vision 2022 màu đen" pushes the page into
                // horizontal scroll on a 360px phone instead of ellipsising. Caught by two
                // reviewers; the fix belongs on the FLEX ITEM, which is the <li>, not the badge.
                // ⚠️ THE KEY IS `chipKey(f)` (id + label), NOT id ALONE, and it is POSITION-
                // INDEPENDENT. An index-based key would remount every chip after the one that
                // moved, which is exactly what the pick-order contract must not do.
                //
                // The tradeoff, stated because two reviewers argued opposite sides of it: a
                // RELABEL (switching UI language) changes every key at once and remounts the
                // whole row. That costs a repaint of some stateless spans. The thing it buys is
                // that a caller keying by facet cannot make React remove the WRONG filter —
                // silent data loss beats a repaint, so the composite wins.
                // ⚠️ `shrink-0` NOW THAT THE ROW SCROLLS. While this wrapped, letting a chip
                // shrink and ellipsise was right. In a scroller it is not: every chip would
                // squeeze toward zero instead of overflowing, and the scrollbar the half now
                // provides would never appear. Width comes from the label; the half scrolls.
                <li key={chipKey(f)} className="shrink-0">
                  <RemovableBadge
                    label={f.label}
                    removeLabel={removeFilterLabel(f.label, tr)}
                    onRemove={() => {
                      armFocusRestore({ index: i, id: chipKey(f) })
                      f.onRemove()
                    }}
                    onReopen={f.onReopen}
                    // No `reopenLabel`: the button's accessible name is its visible text, which
                    // is what WCAG 2.5.3 wants and pairs cleanly with "Remove <label>" beside it.
                    // ⛔ THE BROWSE CHIP'S "ON" LOOK (owner, 2026-10-18: one chip style): 36px like every chip on
                    // the page (ui/chip `md`), the selected grey of every applied chip and an ink label, no hairline
                    // (owner, 2026-11-17: "Grey everywhere" — ui/badge `removable`). The ✕ (24px) and its vertical
                    // extender sit inside the 36px pill; the list's `py-2.5` room is unchanged.
                    className="min-h-9 border-0 pl-3.5 text-sm"
                  />
                </li>
              ))}
            </ul>
          )}

          {clearAll && (
            <Button
              type="button"
              variant="bare"
              size="none"
              onClick={(e) => {
                // Same reason as a chip's ✕ — this button unmounts itself, so it hands focus on.
                // `id: null` = wait for the list to be EMPTY, not for one chip to go.
                // This button sits OUTSIDE the <ul>, so armFocusRestore's containment test would
                // never pass for it; ask the same question directly instead — did this control
                // have focus, i.e. was this a keyboard activation rather than an untracked tap?
                if (document.activeElement === e.currentTarget) {
                  focusIntent.current = { index: 0, id: null, count: filters.length, at: Date.now() }
                }
                onClearAll?.()
              }}
              // ⚠️ `shrink-0` — it is a SIBLING of the chip scroller now, not inside it, and this
              // is what stops it being squeezed to nothing by a long chip run.
              // ⚠️ `min-h-10 px-3`: the commit/undo controls need a real target, and this was 64×24.
              // The row it sits in is already 40px tall, so 40 costs no height. Moving it to the
              // START of the row is the owner's call, not done here.
              className="min-h-10 shrink-0 rounded-full px-3 text-xs font-semibold text-body underline-offset-2 hover:underline"
            >
              {tr('Clear all', 'Xóa tất cả')}
            </Button>
          )}

          {saveSearch && (
            // ⚠️ INLINE, NEVER A MODAL. The offer sits in the same row as the chips that earned
            // it, so accepting it costs one tap and ignoring it costs none. A dialog here would
            // interrupt a browsing gesture to ask for a commitment the user has not made yet.
            //
            // ⚠️ `outline`, NOT `cta`. Canon reserves `variant="cta"` for THE one brand CTA on a
            // page (docs/design-language.md; the brand-CTA rule). A dismissible offer sitting in
            // the filter row is by definition not that — on a results page the primary action is
            // opening a listing, and a solid brand button here competes with every card below it.
            <Button type="button" variant="outline" size="sm" onClick={onSaveSearch} className="shrink-0 gap-1.5">
              <Bookmark className="h-4 w-4" />
              {tr('Save search', 'Lưu tìm kiếm')}
            </Button>
          )}
        </div>
      )}
    </div>
  )
}

/**
 * Is the viewport at least `sm`, where the result line keeps its chips? "Desktop" on the server and on the hydrating render,
 * as useMdUp (ladder-compact-row.tsx): chips come from the URL's filters, applied in effects, so none exists in the server
 * HTML or the hydration pass — the real width is known before the first chip paints.
 * ⚠️ `40rem`, NOT `640px` (review): Tailwind's `max-sm:` and the cold-link reserve in globals.css are `40rem` queries, which
 * follow the browser's default font size — with a 20px default, 640px and 40rem disagree from 640 to 800px, and the row would
 * keep its chips under a one-line reserve. One unit, so the three always agree.
 */
const SM_UP = '(min-width: 40rem)'
function subscribeSmUp(onChange: () => void) {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return () => {}
  const mql = window.matchMedia(SM_UP)
  if (typeof mql.addEventListener === 'function') {
    mql.addEventListener('change', onChange)
    return () => mql.removeEventListener('change', onChange)
  }
  mql.addListener(onChange)
  return () => mql.removeListener(onChange)
}
const getSmUp = () => (typeof window !== 'undefined' && typeof window.matchMedia === 'function' ? window.matchMedia(SM_UP).matches : true)
export function useSmUp(): boolean {
  const phoneHint = React.useContext(PhoneHint)
  return React.useSyncExternalStore(subscribeSmUp, getSmUp, () => !phoneHint)
}

/**
 * ⛔ ON A PHONE THE APPLIED CHIPS LEAD THE STICKY FILTER ROW (owner, 2026-11-10: "2 yes" — the playbook's applied filters as
 * one-tap chips in the facet row, "Clear all" first). They had a row of their own above the count, and on a category link
 * that row held only the ⊞▾ view pill: ~45px of nothing over the first results. Here they open the one phone scroller —
 * Clear all (from two applied filters, the result line's own rule), the chips, then Sort · Filter · Price · Area — and the
 * results row is one line whatever is applied (count, Save search, view pill), so a cold link reserves one height
 * (globals.css). From sm the chips stay on the result line, unchanged. Placed by JS (useSmUp), never twice in the DOM.
 * ⚠️ A CHIP OR CLEAR ALL REMOVES ITSELF: a keyboard or screen-reader user who activated one lands on the results row
 * (#results, tabIndex -1) — the count it holds is the live region that says what changed.
 */
export function PhoneFilterChips({ filters, appliedCount = 0, onClearAll }: { filters: ResultFilter[]; appliedCount?: number; onClearAll?: () => void }) {
  const { tr } = useLanguage()
  const clearAll = !!onClearAll && Math.max(filters.length, appliedCount) > 1
  if (!clearAll && filters.length === 0) return null
  const chipKey = (f: ResultFilter) => JSON.stringify([f.id, f.label])
  const handOn = (hadFocus: boolean) => {
    if (hadFocus) requestAnimationFrame(() => document.getElementById('results')?.focus({ preventScroll: true }))
  }
  return (
    <>
      {clearAll && (
        <Button
          type="button"
          variant="bare"
          size="none"
          onClick={(e) => { const had = document.activeElement === e.currentTarget; onClearAll?.(); handOn(had) }}
          className="min-h-9 shrink-0 rounded-full px-3 text-sm font-semibold text-body underline-offset-2 hover:underline"
        >
          {tr('Clear all', 'Xóa tất cả')}
        </Button>
      )}
      {filters.length > 0 && (
        // A list, as on the result line ("Filters, list, 2 items"); a flex box of its own inside the row, never `contents`
        // (older Safari drops a `display: contents` list from the accessibility tree).
        <ul role="list" aria-label={tr('Filters', 'Bộ lọc')} data-phone-chips="" className="flex shrink-0 items-center gap-2">
          {filters.map((f) => (
            <li key={chipKey(f)} className="shrink-0">
              <RemovableBadge
                label={f.label}
                removeLabel={removeFilterLabel(f.label, tr)}
                onRemove={() => { const had = !!document.activeElement?.closest('[data-phone-chips]'); f.onRemove(); handOn(had) }}
                onReopen={f.onReopen}
                className="min-h-9 border-0 pl-3.5 text-sm"
              />
            </li>
          ))}
        </ul>
      )}
    </>
  )
}

/**
 * ⛔ THE GOODS SEARCH'S TITLE LINE (owner-approved 2026-11-14, cook r06 goods: "after this cook round build all best options and
 * deploy"). On a phone, a search with no category picked (listings-explorer.tsx `oneRow`) opens on ONE line: the count, then
 * Save search at its end. It replaces, there, the caption row over the grid ("ON A PHONE THE META LINE DROPS TO ITS OWN ROW,
 * DIRECTLY ABOVE THE GRID", owner 2026-08-12): the count is the title at the TOP now, and the 2026-11-10 "results row is one
 * line: count, Save search, view pill" is kept as a line, moved up — less the view pick (below).
 * ⛔ A CALM HEADING, SAVE SEARCH IN WORDS, THE VIEW PICK IN THE CONTROL ROW (owner-approved 2026-11-15 (build 7), cook r07 goods —
 * it reverses r06's "the count as the page's one display element, 28/34" and "Save search and the view pick as two 36px circles,
 * Save search accent-filled while results show", and the owner's 2026-08-12 "SAVE SEARCH SITS LEFT OF THE VIEW MODES, ON THE
 * SAME LINE" on this line): the count is the closed scale's h3 role (`text-t-h3`, 17/24 bold ink), so it reads WHOLE beside
 * Save search; the view pick is the first chip of the sticky control row under it (SortStrip `phoneView`).
 * ⚠️ 17, NOT THE MOCK'S 20/26 — AND NOT `t-h2`. 20 is not a role (the scale is closed, owner-approved 2026-11-14: "nothing in
 * between"), and the next role up does not fit. Measured in Open Runde Bold: the line has 366px, Save search takes 125 (130 in
 * Vietnamese) less the 8 it gives back, and the gap 8 — so the count gets 241px (236 in Vietnamese). "254 results for “iphone”"
 * is 245px at 22 (cut) and 198 at 17; "254 kết quả cho “iphone”" 260 at 22, 236 at 20 (cut by half a pixel), 209 at 17; a
 * four-digit count in Vietnamese, "1.254 kết quả cho “iphone”", 222 at 17. So 17 is the one role that keeps the count and a
 * short query whole in both languages.
 *   · THE COUNT HERE IS A PICTURE (aria-hidden), the undirected row's pattern: the number a screen reader hears stays <ResultLine>'s
 *     ONE live count in #results (sr-only in this state, never moved or remounted). The results' h2 ("Results for “iphone”")
 *     moves here, sr-only — still the page's one results heading, first in the results.
 *   · ONE LINE, ALWAYS: its height never waits for the answer (the count lands after the first frame on a cold link, and a
 *     wrapping title would push the strip and the grid). `truncate` stays as the floor for a long query only — the count
 *     leads the line, so it is never what the ellipsis takes; the header's search box and the h2 keep the whole words.
 *     `-my-1 py-1`: `truncate` clips at the padding box, and Open Runde's stacked Vietnamese marks rise past the line box —
 *     4px of padding gives them room and the margins give it back, so the line still takes its 24px in a 36px row.
 *   · SAVE SEARCH IS ITS OWN WORDS NOW: the accent label role (14/20 bold) after its 20px bookmark — "Save search" / "Lưu tìm
 *     kiếm", the name it always carried (sr-only until build 7), shown — with no fill and no ring at rest (an offer, not the
 *     page's CTA: the 2026-08 "`outline`, never `cta`" note holds again) and the field grey under a press. 44px tall
 *     (`h-11`, the margins give 8px back, so the line stays 36px) and padded 8px each side, its last 8px out in the gutter
 *     (`-mr-2`) so the words end on the 12px text edge.
 * Same words as <ResultLine>'s count (`resultsForLabel` / `resultCountLabel`), so a filter-only link reads "N listings".
 */
export function ResultsTitle({ count, term, heading, onSaveSearch }: {
  /** The deferred count <ResultLine> states; `null` = no answer to state yet (the line stays, empty, at its height). */
  count: number | null
  /** The words the count answers (a search); omitted, the plain "N listings". */
  term?: string
  /** The results' sr-only h2. */
  heading: string
  /** Save search, where the explorer offers it (`phoneSaveOffered`); omitted, no action on the line. */
  onSaveSearch?: () => void
}) {
  const { lang, tr } = useLanguage()
  const text = count === null ? '' : term?.trim() ? resultsForLabel(count, term, lang, tr) : resultCountLabel(count, lang, tr)
  return (
    <div data-results-title="" className="flex min-h-9 items-center gap-2">
      <h2 className="sr-only">{heading}</h2>
      <p aria-hidden className="-my-1 min-w-0 flex-1 truncate py-1 text-t-h3 text-foreground">{text}</p>
      {onSaveSearch && (
        <Button
          type="button"
          variant="bare"
          size="none"
          onClick={onSaveSearch}
          data-save-search=""
          className="-my-1 -mr-2 inline-flex h-11 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl px-2 text-sm font-bold text-accent-foreground transition-colors hover:bg-muted active:bg-muted"
        >
          <Bookmark className="size-5 shrink-0" aria-hidden />
          {tr('Save search', 'Lưu tìm kiếm')}
        </Button>
      )}
    </div>
  )
}
