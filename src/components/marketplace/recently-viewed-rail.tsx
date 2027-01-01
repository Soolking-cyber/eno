'use client'

import { useEffect, useState } from 'react'
import { useRouter } from 'next/navigation'
import { History } from '@/components/ui/icons'
import type { SerializedListingCard } from '@/lib/types'
import { ListingCard } from './listing-card'
import { ListingCardSkeleton } from './listing-card-skeleton'
import { Shelf, RAIL_CARD_W, RAIL_SKELETON_COUNT } from './shelf'
import { useLanguage } from '@/context/language-context'
import { useNearViewport } from '@/hooks/use-near-viewport'
import { personalizationAllowed } from '@/lib/consent'
import { CONSENT_V2_KEY } from '@/lib/consent-value'
import { fetchTimeLimit } from '@/lib/fetch-time-limit'
import { getViewedListingIds } from '@/lib/reco-signals'

// History floor, deliberately below the promotional rails' MIN_RAIL_ITEMS — see the doc
// comment on RecentlyViewedRail.
const MIN_HISTORY_ITEMS = 2

/** "Recently viewed" — the buyer's own trail of opened listings (device-local),
 *  so they can jump back to the exact item without re-searching. Consent-gated
 *  (the Personalization purpose, same bar as the For-You rail — without it the
 *  history is not even saved); hidden below MIN_HISTORY_ITEMS = 2. Deliberately
 *  NOT the promotional rails' MIN_RAIL_ITEMS=3 floor: this rail is personal recall,
 *  not manufactured density — a buyer on a PDP with exactly two viewed items still
 *  needs the way back to them (guard-review catch, 2026-08-06; briefly raised to 3
 *  with the other rails the same day and reverted for exactly that scenario).
 *  IO-gated: the fetch waits until the shelf is ~a viewport away, so on the PDP
 *  (deep below the fold) it never competes with the gallery LCP image — and on
 *  surfaces where it sits near the top it still fires immediately.
 *  Card size/gaps match the other home rails + feed grid (cols-2 / -3 / -4). */
export function RecentlyViewedRail({ excludeId, sectionClassName, after }: {
  excludeId?: string
  sectionClassName?: string
  /** Drawn after the shelf, only when it has cards (the listing page's third ad place). */
  after?: React.ReactNode
}) {
  const router = useRouter()
  const { tr, lang } = useLanguage()
  const [listings, setListings] = useState<SerializedListingCard[]>([])
  // Personalization, read on the client only (the cookie is not known at SSR) and RE-READ on every
  // `eno:consent`. ⛔ A withdrawal must take the rail off the screen at once — /privacy promises
  // that switching Personalization off takes effect immediately, and the consent cleanup has just
  // deleted the history these cards came from (consent-runtime.ts `enforceConsentCleanup`).
  const [allowed, setAllowed] = useState(false)
  const { ref, near } = useNearViewport<HTMLDivElement>()
  // ⛔ THE SHELF'S PLACE IS HELD AS SOON AS THE HISTORY SAYS IT IS COMING (2026-11-03): at hydration, far from
  // the reader, rather than when the fetch answers, which can be under their eyes. It sits above the home's
  // other shelves and right above the footer on a PDP, so it arrived pushing whatever they were reading.
  const [expected, setExpected] = useState(false)
  const [answered, setAnswered] = useState(false)

  useEffect(() => {
    const sync = () => {
      const ok = personalizationAllowed()
      setAllowed(ok)
      if (!ok) setListings((prev) => (prev.length ? [] : prev))
      setExpected(ok && getViewedListingIds().filter((id) => id !== excludeId).length >= MIN_HISTORY_ITEMS)
    }
    sync()
    // Another tab's choice arrives as `storage`, not `eno:consent` (same filter as AnalyticsTags).
    const onStorage = (e: StorageEvent) => { if (e.key === null || e.key === CONSENT_V2_KEY) sync() }
    window.addEventListener('eno:consent', sync)
    window.addEventListener('storage', onStorage)
    return () => { window.removeEventListener('eno:consent', sync); window.removeEventListener('storage', onStorage) }
  }, [excludeId])

  useEffect(() => {
    // `allowed` is a dependency so a withdrawal also cancels a fetch still in flight (`off`).
    if (!near || !allowed) return
    let ids = getViewedListingIds()
    if (excludeId) ids = ids.filter((id) => id !== excludeId)
    ids = ids.slice(0, 12)
    if (ids.length < MIN_HISTORY_ITEMS) return
    let off = false
    setAnswered(false)
    fetch(`/api/listings?ids=${ids.join(',')}${lang !== 'en' && lang !== 'vi' ? `&lang=${lang}` : ''}`, { signal: fetchTimeLimit(10_000) })
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => { if (off) return; if (d?.listings) setListings(d.listings); setAnswered(true) })
      .catch(() => { if (!off) setAnswered(true) })
    return () => { off = true }
  }, [near, excludeId, lang, allowed])

  // Sentinel: the observer needs a node in the layout before there is data. It must be
  // OUT OF FLOW (absolute, zero-size): the home landing mounts this rail inside a space-y
  // container, where even a zero-height in-flow div earns a full spacing unit — doubling
  // the section gap whenever the rail self-hides. Absolute keeps its static position (IO
  // still fires; zero-area targets intersect at threshold 0) with no layout contribution.
  // NOT `hidden`/display:none — those never intersect and would silently kill the rail.
  if (allowed && expected && !answered && listings.length < MIN_HISTORY_ITEMS) {
    return (
      <div ref={ref} data-rv-loading="">
        <Shelf icon={History} title={tr('Recently viewed', 'Đã xem gần đây')} plain={!excludeId} sectionClassName={sectionClassName}>
          {Array.from({ length: RAIL_SKELETON_COUNT }).map((_, i) => <ListingCardSkeleton key={i} className={RAIL_CARD_W} />)}
        </Shelf>
      </div>
    )
  }
  if (!allowed || listings.length < MIN_HISTORY_ITEMS) return <div ref={ref} aria-hidden="true" className="absolute h-0 w-0" />

  return (
    <>
    <Shelf icon={History} title={tr('Recently viewed', 'Đã xem gần đây')} plain={!excludeId} sectionClassName={sectionClassName} watch={listings.length}>
      {listings.map((l) => (
        <div key={l.id} data-sid={l.sellerId} className={RAIL_CARD_W}>
          <ListingCard
            listing={l}
            onOpen={(x) => router.push(`/listings/${x.id}`)}
            // Locate→map only makes sense on the home explorer (it listens for the
            // event); the PDP usage passes excludeId, so skip it there.
            onLocate={excludeId ? undefined : () => window.dispatchEvent(new CustomEvent('eno:locate', { detail: { id: l.id, listing: l } }))}
          />
        </div>
      ))}
    </Shelf>
    {after}
    </>
  )
}
