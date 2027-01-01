import { useEffect, useRef, useState, type RefObject } from 'react'
import { clearanceLift, type Box } from '@/lib/fab-clearance'
import { pageObstacles } from '@/lib/fab-obstacles'

/** "At rest": this long after the last scroll event, where `scrollend` is missing (back-to-top.tsx REST_MS). */
const REST_MS = 120
/** The bird may stand this much higher than its floor, no more: past it, it fades out instead. */
const MAX_RISE_PX = 200
/** The page's very top, where its place is chosen: a few px further and the same control would choose another. */
const TOP_PX = 2
/** Its ✕ and that button's tap area reach this far above its head. */
const ABOVE_PX = 36
/** A control that reaches this much further left than the bird (a row of questions, "Load more") is pressed beside it. */
const WIDE_PX = 160
const CARD = '[data-sid], [data-card-root]'

/**
 * ⛔ THE BIRD NEVER TAKES A TAP MEANT FOR THE PAGE (measured 2027-01-01: it stood on the Jobs row's "See all", on a desktop and on a
 * phone whose tab bar had just come back). Two answers, both given only once the page is at rest:
 *   · at the top of a page it picks ONE place clear of every control in its column, its floor or a little higher, and keeps it: a bird
 *     that hops at every stop is a button that moves under the finger (fab-clearance.ts has the measurement);
 *   · further down, a control that comes to rest under it has the spot: the bird fades out and takes no pointer until the page moves.
 *   · ⛔ on a phone that place is the opening's only: once the page has moved it is never chosen again, not even back at the top, and it
 *     ends when the bird leaves with the tab bar: it comes back standing on the bar (owner, 2027-01-02: "jumps up when scrolled up"; measured in Safari's 390x664: it came back 72 px over the bar).
 * `left`: gone with the tab bar. `phone`: no mouse-and-desk layout.
 * `floor`: what it stands on. ⛔ Another floor is another place to look at: the cookie card leaves with no scroll and no resize, and a
 * bird that had made way over it stayed unseen on a small phone (measured on the live site, 2027-01-01).
 * ⛔ Seen or gone, never seen and dead: a keyboard that stands on it keeps it there. The focus a finger left on it does not.
 * ⛔ A card and its heart are no obstacle: on a feed there is one at nearly every stop, and the bird was gone at 10 to 29 of 30 (measured
 * 2027-01-01), when "it does not disappear on scrolling" (owner). "See all", a pager, a filter are.
 */
export function useClearSpot(walk: RefObject<HTMLElement | null>, on: boolean, held: boolean, path: string, floor: string, phone: boolean, left: boolean): { rise: number; yields: boolean } {
  const [at, setAt] = useState({ rise: 0, yields: false, path })
  // Another page: its floor again, until that page has been looked at.
  const now = at.path === path ? at : { rise: 0, yields: false, path }
  const rise = now.rise
  /** The last thing used was the keyboard. */
  const keyed = useRef(false)
  /** The page that has moved under a phone's bird: no place is chosen there any more. */
  const moved = useRef<string | null>(null)
  useEffect(() => {
    if (moved.current !== path) moved.current = null
    // At the top the bar has not left this page: a new page opened before its bar came back.
    if (!phone || !left || window.scrollY < TOP_PX) return
    // Out of sight, so its way down to the bar is never seen.
    moved.current = path
    setAt((p) => (p.rise === 0 ? p : { rise: 0, yields: false, path }))
  }, [phone, left, path])
  useEffect(() => {
    if (!on) return
    let timer: ReturnType<typeof setTimeout> | undefined
    let raf = 0
    let down = false
    const give = (next: { rise: number; yields: boolean }) => setAt((p) => (p.path === path && p.rise === next.rise && p.yields === next.yields ? p : { ...next, path }))
    const solve = () => {
      const el = walk.current
      const root = el?.closest<HTMLElement>('[data-mascot-helper]')
      if (!el || !root || held || down) return
      // Its own slide (the tab bar back, a cookie card gone) is waited out: the place it is going to is what counts.
      if (root.getAnimations?.().some((a) => a.playState === 'running')) { soon(); return }
      const frame = el.parentElement!.getBoundingClientRect()
      const right = frame.right - (Number.parseFloat(getComputedStyle(el.parentElement!).paddingRight) || 0) // not `el`: it may be walking
      // ⛔ Near the top of a short screen its translate is clamped (mascot-helper-body.tsx `100dvh - 9rem`), and `rise` no longer says where
      // its floor is: from the floor again, and never chosen past the clamp, or the two would answer each other for ever.
      const most = window.innerHeight - 9 * (Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16) - (window.innerHeight - frame.bottom - rise)
      if (rise > 0 && rise >= most - 1) { give({ rise: 0, yields: false }); return }
      const floor = frame.bottom + rise
      const box: Box = { left: right - el.offsetWidth, right, bottom: floor, top: floor - el.offsetHeight - ABOVE_PX }
      const obstacles = pageObstacles(box, CARD).filter((o) => o.left > box.left - WIDE_PX)
      const kept = keyed.current && root.contains(document.activeElement)
      if (phone && window.scrollY >= TOP_PX) moved.current = path
      if (window.scrollY < TOP_PX && !(phone && moved.current === path)) {
        const lift = clearanceLift(box, obstacles, Math.min(MAX_RISE_PX, Math.max(0, most - 3)), 0)
        give(lift === null ? { rise: 0, yields: !kept } : { rise: Math.ceil(lift), yields: false })
        return
      }
      const [top, bottom] = [box.top - rise, box.bottom - rise]
      give({ rise, yields: !kept && obstacles.some((o) => o.left < box.right && o.right > box.left && o.top < bottom && o.bottom > top) })
    }
    const look = () => { clearTimeout(timer); cancelAnimationFrame(raf); raf = requestAnimationFrame(solve) }
    const soon = () => { clearTimeout(timer); timer = setTimeout(look, REST_MS) }
    // It is back the moment the page moves.
    const onScroll = () => { setAt((p) => (p.yields ? { ...p, yields: false } : p)); soon() }
    const press = () => { down = true; keyed.current = false }
    const key = (e: KeyboardEvent) => { if (e.key === 'Tab') keyed.current = true }
    const focus = () => { if (keyed.current) look() }
    const lift = () => { down = false; soon() }
    look()
    window.addEventListener('scroll', onScroll, { passive: true })
    window.addEventListener('scrollend', look, { passive: true })
    window.addEventListener('resize', soon, { passive: true })
    window.addEventListener('pointerdown', press, { passive: true, capture: true })
    window.addEventListener('keydown', key, { passive: true, capture: true })
    window.addEventListener('focusin', focus)
    window.addEventListener('pointerup', lift, { passive: true, capture: true })
    window.addEventListener('pointercancel', lift, { passive: true, capture: true })
    // The feed rendering in moves controls without a scroll.
    const grown = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(soon)
    grown?.observe(document.body)
    return () => {
      clearTimeout(timer)
      cancelAnimationFrame(raf)
      grown?.disconnect()
      window.removeEventListener('scroll', onScroll)
      window.removeEventListener('scrollend', look)
      window.removeEventListener('resize', soon)
      window.removeEventListener('pointerdown', press, { capture: true })
      window.removeEventListener('keydown', key, { capture: true })
      window.removeEventListener('focusin', focus)
      window.removeEventListener('pointerup', lift, { capture: true })
      window.removeEventListener('pointercancel', lift, { capture: true })
    }
  }, [walk, on, held, path, rise, floor, phone])
  // Called for, or in the middle of an answer, it is seen whatever lies under it.
  return { rise, yields: now.yields && on && !held }
}
