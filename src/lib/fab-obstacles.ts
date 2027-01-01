import { MAX_OBSTACLE_HEIGHT, tapBox, type Box, type Obstacle } from '@/lib/fab-clearance'

/** The controls a floating button must never sit on. Scoped to <main> and the footer: the header, the tab bar
 *  and every overlay are chrome with their own stacking rules, and the floating buttons already stand down under
 *  a modal or a popup.
 *  ⚠️ `#app-footer` IS PAGE CONTENT, NOT CHROME — it sits outside <main>, so the mark rested on its links:
 *  measured at 1280x800 on /contact scrolled to the bottom, the support mark covered "Cookie settings".
 *  ⚠️ `[data-fab-avoid]` is an OPT-IN for a small NON-interactive value a reader has to see (the PDP's
 *  Details values sit flush right, exactly under the mark). Text is otherwise never an obstacle — a
 *  mark that yielded to every paragraph would be hidden on every feed. The yield itself is unchanged:
 *  fade + no pointer, still focusable (YIELDED in src/lib/fab-clearance.ts) — and only ever a yield: a
 *  wide value (the PDP's H1) is never a bar the cluster rises above (`yieldOnly`). */
const OBSTACLES = 'main button, main a[href], main [role="button"], main input, main select, main textarea, main [data-fab-avoid], #app-footer a[href], #app-footer button'

/** `checkVisibility` where the engine has it: an ANCESTOR's opacity-0 / visibility:hidden counts. */
type CheckVisibility = (o?: Record<string, boolean>) => boolean
const hiddenByAncestor = (el: HTMLElement) => {
  const cv = (el as HTMLElement & { checkVisibility?: CheckVisibility }).checkVisibility
  return !!cv && !cv.call(el, { opacityProperty: true, visibilityProperty: true, checkOpacity: true, checkVisibilityCSS: true })
}

/**
 * The page's own controls in the column of `box`, grown to the tap floor. Shared by the two things that float over the page:
 * back-to-top.tsx and the mascot (components/concierge/use-clear-spot.ts). ⛔ Asked at REST only: a querySelectorAll and a rect per control.
 */
/** `skip`: controls inside one of these are none (the mascot stands over cards, and so over their hearts). */
export function pageObstacles(box: Box, skip?: string): Obstacle[] {
  const vh = window.innerHeight
  const obstacles: Obstacle[] = []
  for (const el of Array.from(document.querySelectorAll<HTMLElement>(OBSTACLES))) {
    const r = el.getBoundingClientRect()
    // < 4px is an `sr-only` control (1x1, clipped) — nothing a finger can see or mean.
    if (r.width < 4 || r.height < 4 || r.height > MAX_OBSTACLE_HEIGHT) continue
    if (r.right < box.left - 22 || r.left > box.right + 22 || r.bottom < -22 || r.top > vh + 22) continue
    // Only now, for the handful left in the column: a control that is hidden, inert, transparent or
    // takes no pointer is not something the cluster can steal a tap from, and yielding to it would
    // hide the mark for no visible reason.
    if (el.closest('[inert]') || (skip && el.closest(skip))) continue
    // `checkVisibility` sees an ANCESTOR's opacity-0 / visibility:hidden, which the element's own
    // computed style does not (opacity is not inherited): a button inside a fading wrapper is not
    // there for a finger (codex, opus). The own-style read stays as the fallback and for pointer.
    if (hiddenByAncestor(el)) continue
    const cs = getComputedStyle(el)
    if (cs.visibility === 'hidden' || cs.opacity === '0' || cs.pointerEvents === 'none') continue
    // A `[data-fab-avoid]` value is yielded to, never risen above, however wide (fab-clearance.ts Obstacle).
    obstacles.push({ ...tapBox(r), yieldOnly: el.hasAttribute('data-fab-avoid') })
  }
  return obstacles
}
