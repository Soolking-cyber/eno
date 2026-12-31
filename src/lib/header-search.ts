import { explorerFallbackUrl } from '@/lib/explorer-presence'

/** The header's search field — what the explorer's '/' and Ctrl/⌘+K shortcuts focus (use-explorer.ts useSearchShortcuts). */
export const HEADER_SEARCH_INPUT_ID = 'header-search-input'

/** Rendered but not shown (a breakpoint hides it) is no field to focus. */
function shownField(): HTMLInputElement | null {
  const field = document.getElementById(HEADER_SEARCH_INPUT_ID) as HTMLInputElement | null
  return field && field.getClientRects().length > 0 ? field : null
}

/** How long the explorer may take to arrive, and how long its header may still be swapped (loading screen → page) after that. */
const ARRIVE_MS = 10_000
const SETTLE_MS = 1_000

/**
 * OPEN THE SEARCH, READY TO TYPE (the mascot's "Type instead", owner 2026-12-31) — call it straight from the tap. The field on this page
 * when it shows one, else the explorer's. `mayLeave`: asked before the page changes; refused, nothing opens and this is false.
 * `lost`: the field never came.
 * ⛔ iOS raises the keyboard only for a focus made inside the tap, and the explorer's field is a page away: an unseen field takes
 * the focus now and hands it over, the keyboard staying up.
 */
export function openHeaderSearch(nav: { push: (href: string) => void }, variant: string, label: string, mayLeave: () => boolean = () => true, lost: () => void = () => {}): boolean {
  const here = shownField()
  if (here) {
    // Safari leaves the focus in the field when a button is pressed; its search opens on a new focus only.
    if (document.activeElement === here) here.blur()
    here.focus({ preventScroll: true })
    return true
  }
  if (!mayLeave()) return false
  const hold = document.createElement('input')
  hold.type = 'search'
  hold.setAttribute('aria-label', label)
  // 16px: anything smaller and iOS zooms the page.
  hold.style.cssText = 'position:fixed;top:0;left:0;width:1px;height:1px;opacity:0;font-size:16px;pointer-events:none'
  document.body.append(hold)
  hold.focus({ preventScroll: true })
  const from = window.location.pathname
  const to = explorerFallbackUrl(null, {}, variant)
  const target = new URL(to, window.location.origin).pathname
  nav.push(to)
  let until = Date.now() + ARRIVE_MS
  let given: HTMLInputElement | null = null
  const look = () => {
    const at = window.location.pathname
    const field = at === target ? shownField() : null
    // Nobody else has the focus. Once handed over, only a header that was swapped gives it back: a field the person left stays left.
    const free = given ? !given.isConnected && document.activeElement === document.body : document.activeElement === hold || document.activeElement === document.body
    if (field && free) {
      field.focus({ preventScroll: true })
      // What was typed on the way goes with it, as typing (React hears the native setter and the event).
      const typed = (given ?? hold).value
      if (typed && !field.value) {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field, typed)
        field.dispatchEvent(new Event('input', { bubbles: true }))
      }
      if (!given) until = Date.now() + SETTLE_MS
      given = field
    }
    // Over: handed over and settled, too late, or the person went somewhere else (another page, another field).
    if (Date.now() >= until || (at !== target && at !== from) || (!given && !free)) {
      hold.remove()
      if (!given) lost()
      return
    }
    setTimeout(look, 50)
  }
  setTimeout(look, 50)
  return true
}
