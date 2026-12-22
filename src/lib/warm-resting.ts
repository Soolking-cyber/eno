import { warmListing, type Warmer } from '@/lib/warm-listing'

/**
 * Phones: warm the card a reader has STOPPED on, before the tap. A mouse gives its hover as a head start; a finger gives
 * ~0.1 s, and a tap on a phone took 0.6 s at the median and over 1 s for a quarter of readers (rum_daily `nav`, 2026-12-22).
 * · ONLY AT REST: nothing scrolled for REST_MS, and never before a scroll (a Back that restores one counts: two cards).
 *   A thumb crossing cards warms none of them (warm-listing.ts's reason to leave touch out).
 * · AT MOST TWO CARDS A STOP, the ones nearest the middle of the screen, and MAX_WARMED each time the feed opens: a
 *   bound on the box and on the reader's data.
 */
export const REST_MS = 600
const PER_STOP = 2
export const MAX_WARMED = 16

type Box = { id: string; top: number; bottom: number }

/** The cards to warm: at least half on screen, nearest the middle first. Pure. */
export function restingCards(cards: Box[], viewport: number): string[] {
  const mid = viewport / 2
  return cards
    .filter((c) => c.bottom > c.top && Math.min(c.bottom, viewport) - Math.max(c.top, 0) >= (c.bottom - c.top) / 2)
    .sort((a, b) => Math.abs((a.top + a.bottom) / 2 - mid) - Math.abs((b.top + b.bottom) / 2 - mid))
    .slice(0, PER_STOP)
    .map((c) => c.id)
}

/** Watches the page's scroll and warms `[data-feed-card]` cards; returns the stop function. */
export function warmRestingCards(router: Warmer): () => void {
  if (!window.matchMedia?.('(hover: none) and (pointer: coarse)').matches) return () => {}
  const seen = new Set<string>()
  let timer: ReturnType<typeof setTimeout> | undefined
  const rest = () => {
    if (document.visibilityState !== 'visible') return
    const cards = Array.from(document.querySelectorAll<HTMLElement>('[data-feed-card]'), (el) => {
      const r = el.getBoundingClientRect()
      return { id: el.getAttribute('data-feed-card') ?? '', top: r.top, bottom: r.bottom }
    }).filter((c) => c.id)
    for (const id of restingCards(cards, window.innerHeight)) {
      if (seen.has(id)) continue
      if (seen.size >= MAX_WARMED) { stop(); return }
      seen.add(id)
      warmListing(router, id)
    }
  }
  const onScroll = () => { clearTimeout(timer); timer = setTimeout(rest, REST_MS) }
  const stop = () => { clearTimeout(timer); window.removeEventListener('scroll', onScroll) }
  window.addEventListener('scroll', onScroll, { passive: true })
  return stop
}
