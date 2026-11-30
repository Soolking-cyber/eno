'use client'

import { useEffect, useRef, useState, type ReactNode } from 'react'
import { cn } from '@/lib/utils'

/** How long a cell waits for its new photo before it lets the old card go anyway (a slow phone network). */
export const CROSSFADE_PHOTO_WAIT_MS = 1500
/** The dissolve itself — `duration-300` on the copy below (a Tailwind transition, none under reduced motion). */
export const CROSSFADE_MS = 300

/**
 * ⛔ A CARD THAT CHANGES IN ITS CELL AFTER LOAD DISSOLVES, IT NEVER SNAPS (owner, 2026-11-30: "desktop and mobile i dont need
 * any gittery swap actions on home page all smooth" → "Ad fades in, stays first"). The home page's first twelve cards are an
 * edge-cached snapshot with no paid row in it (src/lib/ads/serve.ts: an ad there would outlive its run), so the live answer
 * puts the paid card into cell 0 — and a sold or taken-down card's cell takes another — about a third of a second after the
 * page shows (src/lib/feed-stable.ts keeps every other card in its cell). That swap used to be instant.
 *
 * Laid OVER the cell's new card: a copy of the card that was there, which stays fully opaque until the new card's photo has
 * loaded (or CROSSFADE_PHOTO_WAIT_MS passed), then fades out — so the reader never sees an empty photo box, only the old card
 * dissolving into the new one. Inert and hidden from assistive tech (the new card underneath is the real one), and it leaves
 * the tree when the fade ends. Under reduced motion it lets go without a transition. While it is there the cell is inert
 * (listings-explorer.tsx: no tap or key reaches the card under it), and <AdBeacons> does not start a paid card's one visible
 * second (ad-beacons.tsx).
 */
export function FeedCellCrossfade({ children, onDone }: { children: ReactNode; onDone: () => void }) {
  const ref = useRef<HTMLDivElement>(null)
  const [fading, setFading] = useState(false)
  const done = useRef(onDone)
  done.current = onDone

  useEffect(() => {
    const el = ref.current
    const cell = el?.parentElement
    if (!el || !cell) { done.current(); return }
    // The new card's cover photo (`card-img`), never one inside this copy. None (a held photo, a video cover): nothing to wait on.
    const img = Array.from(cell.querySelectorAll<HTMLImageElement>('img.card-img')).find((i) => !el.contains(i)) ?? null
    let settled = false
    let wait: ReturnType<typeof setTimeout> | undefined
    const release = () => {
      if (settled) return
      settled = true
      clearTimeout(wait)
      img?.removeEventListener('load', release)
      img?.removeEventListener('error', release)
      if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) { done.current(); return }
      setFading(true)
      // The transition's end removes the copy; a backstop in case `transitionend` never fires (a hidden tab, a detached node).
      setTimeout(() => done.current(), CROSSFADE_MS + 150)
    }
    wait = setTimeout(release, CROSSFADE_PHOTO_WAIT_MS)
    if (!img || (img.complete && img.naturalWidth > 0)) {
      // Already there (cached) or no photo at all: let go on the next frame, so the copy has painted once.
      requestAnimationFrame(release)
    } else {
      img.addEventListener('load', release)
      img.addEventListener('error', release)
    }
    return () => { settled = true; clearTimeout(wait); img?.removeEventListener('load', release); img?.removeEventListener('error', release) }
  }, [])

  return (
    <div
      ref={ref}
      aria-hidden="true"
      inert
      data-cell-crossfade=""
      // Opaque (the page's own background): a card's text sits on the page, so without it the new card's words would show through.
      className={cn('pointer-events-none absolute inset-0 z-30 flex flex-col bg-background transition-opacity duration-300 ease-out motion-reduce:transition-none', fading && 'opacity-0')}
      onTransitionEnd={(e) => { if (e.target === e.currentTarget) done.current() }}
    >
      {children}
    </div>
  )
}
