/**
 * Warm a listing's page before the click, so it opens without waiting on the server (a mouse over the card, or keyboard
 * focus on it). Owner, 2026-11-07: listings "open almost instantly on desktop".
 * · ONCE PER ROUTE PER FIVE MINUTES, wherever its card is drawn — the feed grid, a rail on the listing page, a shelf:
 *   `onFocus` bubbles once per focusable descendant and a fast mouse sweep crosses many cards, and `router.prefetch`
 *   caches too, but not before paying the call (listings-explorer.tsx's prefetchListing note). Five minutes is Next's
 *   own lifetime for a prefetched page, so a card hovered again after that is warmed again rather than never.
 * · NOT ON TOUCH (the callers' rule): a finger that lands on a card is usually starting a scroll. In the feed a phone warms the card
 *   its reader has stopped on instead (warm-resting.ts). Not on data saver or 2G either, where the browser says so (Safari never does).
 * · ⛔ THE WHOLE PAGE (`kind: 'full'`), measured 2026-12-22: the plain call fetches a 333-byte outline, and the tap then waits for the
 *   page and AFTER it for the listing page's eight scripts. 250 ms away: a phone tap 1.06 s → 0.16 s, a desktop
 *   click 1.03 s → 0.20 s after a 1.5 s hover, 0.93 s after 0.4 s; the plain call was no faster than none. The first costs ~115 KB, mostly scripts every listing shares; the next ones ~15 KB. A warmed page can be up to WARM_MS old.
 */
export type Warmer = { prefetch: (href: string, options: { kind: 'full' }) => void }
const WARM_MS = 5 * 60_000
const warmed = new Map<string, number>()

export function warmListing(router: Warmer, id: string, now: number = Date.now()): void {
  const conn = typeof navigator === 'undefined' ? undefined : (navigator as Navigator & { connection?: { saveData?: boolean; effectiveType?: string } }).connection
  if (conn?.saveData || /2g$/.test(conn?.effectiveType ?? '')) return
  const at = warmed.get(id)
  if (at !== undefined && now - at < WARM_MS) return
  warmed.set(id, now)
  if (warmed.size > 500) for (const [k, t] of warmed) if (now - t >= WARM_MS) warmed.delete(k)
  router.prefetch(`/listings/${id}`, { kind: 'full' })
}
