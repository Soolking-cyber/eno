'use client'

import { useEffect, useState, useSyncExternalStore } from 'react'
import dynamic from 'next/dynamic'
import type { SerializedListingCard } from '@/lib/types'
import { Tr } from '@/context/language-context'
import { Spinner } from '@/components/ui/spinner'
import { useNearViewport } from '@/hooks/use-near-viewport'
import { outlineArea } from '@/lib/geo-boundary'
import { ListingMapPreview } from './listing-map-preview'

// The one placeholder, shared by BOTH deferral stages below (pre-viewport, and
// next/dynamic's own chunk-loading window) so the tile never changes appearance as it
// hands off from one to the other — the user sees a single steady state until the map
// paints. It fills its parent, which fixes the height (h-[260px] on the PDP), so no
// stage of this can move the page.
function MapPlaceholder() {
  return (
    // ⚠️ No `animate-pulse` here, and ink-4 rather than muted-foreground. Both are contrast
    // fixes, and they only became visible once this placeholder started PERSISTING until the
    // map scrolls into view — before that it flashed for one chunk-load and axe never sampled
    // it. `animate-pulse` fades the whole subtree to 50% opacity, which lightened this 10px
    // bold label to #868686 on #f6f6f6 = 3.36:1, a serious axe failure (AA wants 4.5). The
    // Spinner already says "loading", so the pulse was redundant with it anyway; ink-4 is the
    // token documented as AA on both white and bg-tint for exactly this kind of small meta text.
    <div data-md-skip="" className="w-full h-full bg-tint flex flex-col items-center justify-center gap-2 select-none">
      <Spinner size="md" />
      <span className="text-3xs font-bold text-ink-4">
        <Tr text="Loading map…" />
      </span>
    </div>
  )
}

const ListingsMap = dynamic(() => import('./listings-map').then((m) => m.ListingsMap), {
  ssr: false,
  loading: () => <MapPlaceholder />,
})

type Props = {
  listings: SerializedListingCard[]
  activeDistrict: string
  /**
   * The listing has no stored coordinate, only a district or city: show THAT AREA and no pin (owner,
   * 2026-09-30, P-MAP). geo.ts approximateArea builds it; null keeps the ordinary pinned map.
   */
  approximate?: { lat: number; lng: number; radiusM: number } | null
  /**
   * The listing's ward when no hand point places it (geo.ts unplacedWard, checked against vn-units.json by the page): the
   * map asks /api/geo/boundary for its outline and draws the ward's own area instead of `approximate`, which is then only
   * the city's circle (owner 2026-12-10: a Hội An listing was drawn on the Đà Nẵng city centre). No outline (OSM has none,
   * a failure, a refusal) keeps `approximate`, as before.
   */
  ward?: { name: string; province: string } | null
  /** The touch preview's look (listing-map-preview.tsx): 'sheet' on the rental listing page's phone sheet (owner-approved
   *  2026-11-14, cook r05 "rental-c") — every class it adds is `max-md:`; the live map is the same for every look. */
  look?: 'default' | 'sheet'
}

/**
 * ⛔ TOUCH → A PICTURE AND AN "OPEN MAP" BUTTON; NO TOUCH → THE LIVE MAP (owner, 2026-09-25).
 * `(any-pointer: coarse)` asks whether ANY input is a finger. A phone or a tablet answers yes and gets
 * ListingMapPreview (listing-map-preview.tsx says why: the live map's `touch-action: none` swallowed
 * one-finger scrolls). So does a touchscreen laptop, deliberately: its primary pointer is the trackpad,
 * but a finger scrolling the page on its screen meets exactly the same trap (codex, twice). A desktop
 * with only a mouse or trackpad keeps the live map exactly as before.
 * ⚠️ SUBSCRIBED, not read once: a tablet that gains or loses a keyboard cover flips at runtime. The
 * SERVER snapshot is `null` ("not known yet"), so the server HTML and the hydration pass both render
 * the placeholder, and neither branch is committed until the client can actually answer.
 */
const COARSE = '(any-pointer: coarse)'
const subscribeCoarse = (cb: () => void) => {
  const mq = window.matchMedia?.(COARSE)
  if (!mq) return () => {}
  // Safari 13 and older expose only the legacy addListener; the modern call would be a silent no-op.
  if (typeof mq.addEventListener === 'function') {
    mq.addEventListener('change', cb)
    return () => mq.removeEventListener('change', cb)
  }
  mq.addListener(cb)
  return () => mq.removeListener(cb)
}
const coarseNow = () => window.matchMedia?.(COARSE).matches ?? false

/** The PDP's location map. Mounted only once it is ~a viewport away.
 *
 *  `ssr: false` alone was NOT enough: it defers to HYDRATION, not to the viewport, so
 *  every listing view pulled the Leaflet vendor chunk and started fetching CARTO tiles
 *  the moment the page became interactive — for a tile that sits far below the fold and
 *  that most visitors never scroll to. That competes with the gallery LCP image for
 *  bandwidth on exactly the mobile connections least able to spare it.
 *
 *  Gated with the same `useNearViewport` the explorer and the related-listings shelf
 *  already use, with a 200 px lead instead of a viewport's (below). The sentinel is the wrapper itself (not a zero-height element): the hook
 *  requires something present from FIRST render to observe, and the wrapper is already
 *  full-size, so it is the natural target. The hook fails open where IntersectionObserver
 *  is missing (old WebViews, jsdom) — there the map simply mounts as it does today.
 *  The touch preview rides the same gate, so its tiles are not fetched before the reader is near. */
export function ListingDetailMap({ listings, activeDistrict, approximate: cityArea = null, ward = null, look = 'default' }: Props) {
  // ⚠️ 200 px, NOT THE HOOK'S FULL VIEWPORT (SEO Site Checkup 2026-11-29): the map's heading sits ~1,400 px down a
  // 1366×900 PDP, inside a viewport's lead, so every desktop view fetched Leaflet and 16 CARTO PNG tiles (~270 KB, ~17
  // requests — the audit's "outdated image format" and "page objects") for a map most readers never scroll to. Now it mounts
  // once the reader scrolls to within 200 px of it.
  const { ref, near } = useNearViewport<HTMLDivElement>('200px 0px')
  const touch = useSyncExternalStore<boolean | null>(subscribeCoarse, coarseNow, () => null)
  // The ward's area, once asked (only when near, as the map itself): keyed by the ward, so a stale answer is never drawn.
  const wardKey = ward ? `${ward.province}|${ward.name}` : null
  const [wardArea, setWardArea] = useState<{ key: string; area: Props['approximate'] } | null>(null)
  useEffect(() => {
    if (!ward || !wardKey || !near) return
    // The FIRST answer is drawn and nothing after it: a late outline moving a circle already shown is the move this avoids.
    let done = false
    const settle = (area: Props['approximate']) => { if (!done) { done = true; setWardArea({ key: wardKey, area }) } }
    // A cold ward waits on OpenStreetMap (≤6 s at the route); past 10 s the city's area is drawn rather than a spinner. A
    // timer, not AbortSignal.timeout: iOS below 16 has no such call, and its readers would wait on the browser's own minute.
    const timer = setTimeout(() => settle(null), 10_000)
    const q = new URLSearchParams({ kind: 'ward', name: ward.name, province: ward.province })
    fetch(`/api/geo/boundary?${q}`)
      .then((r) => (r.ok ? r.json() : null))
      .then((d: { boundary?: unknown } | null) => settle(outlineArea(d?.boundary as Parameters<typeof outlineArea>[0])))
      .catch(() => settle(null))
    return () => { done = true; clearTimeout(timer) }
  }, [wardKey, near])
  // Until the ward's answer is in, the placeholder: drawing the city's circle first and then moving it is the wrong place
  // shown and taken back.
  const wardPending = wardKey !== null && wardArea?.key !== wardKey
  const approximate = wardKey !== null && wardArea?.key === wardKey ? (wardArea.area ?? cityArea) : cityArea
  const liveMap = () => (
    <ListingsMap
      /* No listings on an approximate map: every listing becomes a pin, and a pin is the claim being
         withdrawn. The area circle is drawn from `approximate` instead. */
      listings={approximate ? [] : listings}
      activeDistrict={activeDistrict}
      onOpenListing={() => {}}
      approximate={approximate}
      themedBasemap
    />
  )

  return (
    <div ref={ref} className="w-full h-full">
      {!near || touch === null || wardPending ? (
        <MapPlaceholder />
      ) : touch ? (
        // A PDP always passes its one listing; with none there is nothing to picture — and a
        // placeholder here would be a loading tile that never resolves.
        listings[0] ? <ListingMapPreview listing={listings[0]} liveMap={liveMap} approximate={approximate} look={look} /> : null
      ) : (
        liveMap()
      )}
    </div>
  )
}
