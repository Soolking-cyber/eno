/**
 * `run` at the first idle moment after `load` (never before it: the first paint's requests go first). Returns a cancel.
 * Moved here from category-rails.tsx (2026-11-29) so the lane gate (shelf.tsx useLaneGate) can use the same moment.
 */
export function afterLoadIdle(run: () => void): () => void {
  let cancelNext = () => {}
  const go = () => { cancelNext = nextIdle(run) }
  if (document.readyState === 'complete') go()
  else window.addEventListener('load', go, { once: true })
  return () => {
    window.removeEventListener('load', go)
    cancelNext()
  }
}

/** `run` at the next idle moment (or 300ms on, where requestIdleCallback is missing — Safari before 26.2). Returns a cancel. */
export function nextIdle(run: () => void): () => void {
  if (typeof requestIdleCallback === 'function') {
    const id = requestIdleCallback(run, { timeout: 2000 })
    return () => cancelIdleCallback(id)
  }
  const timer = setTimeout(run, 300)
  return () => clearTimeout(timer)
}

/**
 * ⛔ NOT ON A PHONE (below `sm`). Measured 2026-11-29 on the preview against production at 390x844, CPU 4x, three runs each: the
 * idle fill added ~10 long tasks of 50–130ms after `load` there (blocking time after load, median 1,695ms vs 1,481ms) — a
 * phone's home page opens on about ten lanes. The owner's condition was "kept only if phone responsiveness doesn't regress", so
 * a phone keeps the gates' own observers (a viewport ahead), exactly as before.
 * ⚠️ …AND NOT ON ANY TOUCH SCREEN (`pointer: coarse`), whatever its width (commit gate, opus): a phone held in landscape is
 * 667–932px wide, past `sm`, and a tablet is a phone's CPU at a desktop's width. The width alone let both in. Decided once,
 * when a place registers — a rotation later changes nothing, and nothing needs it to: the observers still open every place.
 * What is left is a desktop or laptop with a mouse, where the screenshot tools that found the placeholders run.
 */
const PHONE_WIDTH = '(max-width: 39.99rem), (pointer: coarse)'

/** The places still waiting to open at an idle moment (queueIdleOpen), each with how to open it. */
const waiting = new Map<HTMLElement, () => void>()
let pending: (() => void) | null = null

/**
 * ⛔ OPENS `el` AT AN IDLE MOMENT AFTER `load`, ONE PLACE PER IDLE MOMENT, THE HIGHEST ON THE PAGE FIRST (owner, 2026-11-29 — the
 * Visual SEO report: a page captured without scrolling showed Find a teacher and every category lane as placeholders). For the
 * deferred places that otherwise wait for the reader to come near them (shelf.tsx useLaneGate, listings-explorer.tsx
 * useShelfDue): one place per idle callback, so no single task mounts them all; never on a phone or a touch screen (PHONE_WIDTH). A place not rendered at this width
 * (`display: none` on it or above it — the home page draws its lanes twice, one copy hidden) is skipped and left to its own
 * observer, so the copy a phone never shows still costs a phone nothing. Returns a cancel (the place opened some other way,
 * or left the page).
 */
export function queueIdleOpen(el: HTMLElement, open: () => void): () => void {
  if (typeof window.matchMedia === 'function' && window.matchMedia(PHONE_WIDTH).matches) return () => {}
  waiting.set(el, open)
  if (!pending) pending = afterLoadIdle(openNext)
  return () => {
    waiting.delete(el)
    // Nothing left to open: no idle callback outlives the places.
    if (waiting.size === 0 && pending) { pending(); pending = null }
  }
}

function openNext() {
  pending = null
  let first: HTMLElement | null = null
  for (const el of waiting.keys()) {
    if (!el.isConnected || el.getClientRects().length === 0) continue
    if (!first || first.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_PRECEDING) first = el
  }
  if (!first) return
  const open = waiting.get(first)!
  waiting.delete(first)
  open()
  pending = nextIdle(openNext)
}

/** A phone or any touch screen (PHONE_WIDTH): where a deferred place keeps waiting for the reader rather than for idle. */
export function isPhoneOrTouch(): boolean {
  return typeof window !== 'undefined' && typeof window.matchMedia === 'function' && window.matchMedia(PHONE_WIDTH).matches
}

let readerMoved = false
const onReaderMove = new Set<() => void>()
const MOVE_EVENTS = ['scroll', 'touchstart', 'pointerdown', 'keydown', 'wheel'] as const
function readerMoves() {
  if (readerMoved) return
  readerMoved = true
  for (const t of MOVE_EVENTS) window.removeEventListener(t, readerMoves, true)
  const runs = [...onReaderMove]
  onReaderMove.clear()
  for (const run of runs) run()
}

/**
 * ⚡ RUNS `run` ON THE READER'S FIRST SCROLL, TOUCH, CLICK, WHEEL OR KEY ON THIS PAGE (phone speed round 3, 2026-11-30), or at once
 * if that already happened. For a place that is only a screen AHEAD at load: on a phone it waits for the reader instead of
 * mounting inside the load (the home's lanes 3 and 4 added ~680 elements and 16 cards there, measured live). Returns a cancel.
 */
export function afterReaderMoves(run: () => void): () => void {
  if (readerMoved) { run(); return () => {} }
  onReaderMove.add(run)
  return () => { onReaderMove.delete(run) }
}

// Listening from the module's first load, so a move that comes before any place asks is still known (passive, capture, removed
// on the first one).
function listen() { for (const t of MOVE_EVENTS) window.addEventListener(t, readerMoves, { capture: true, passive: true }) }
if (typeof window !== 'undefined') listen()

/** Tests only: a fresh page. */
export function __resetReaderMovedForTests() {
  readerMoved = false
  onReaderMove.clear()
  for (const t of MOVE_EVENTS) window.removeEventListener(t, readerMoves, true)
  listen()
}
