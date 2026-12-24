'use client'

import { memo, useCallback, useEffect, useRef, useState } from 'react'
import { useRouter } from 'next/navigation'
import { Sparkles, TrendingUp } from '@/components/ui/icons'
import type { SerializedListingCard } from '@/lib/types'
import { ListingCard } from './listing-card'
import { Shelf, RAIL_CARD_W, MIN_RAIL_ITEMS, RAIL_SKELETON_COUNT, LANE_CARD_W, LANE_CARD_SIZES, LANE_HEAD, type RailLook } from './shelf'
import { useLanguage } from '@/context/language-context'
import { personalizationAllowed } from '@/lib/consent'
import { CONSENT_V2_KEY } from '@/lib/consent-value'
import { getRecoSignals } from '@/lib/reco-signals'
import { ListingCardSkeletons } from './listing-card-skeleton'

const FILTER_KEYS = ['category', 'q', 'brand', 'subcategory', 'type', 'district', 'province', 'ward', 'condition', 'priceMin', 'priceMax']

/**
 * Two rails from one component (owner, 2026-11-30: "the trending jump still annoying make it trending and for you page move
 * below so it appears only for one who have info of prev website interaction", "desktop and mobile i dont need any gittery
 * swap actions on home page all smooth"):
 *   · TRENDING (the default) — "Trending now", exactly as the server drew it. ⛔ IT NEVER CHANGES ON THE CLIENT: no
 *     personalised answer, no inbound-terms answer, no title swap, no fade — a seeded rail asks nothing at all. (An unseeded
 *     one asks once for the history-free Trending answer and shows skeletons until it lands.) It used to turn into "For you"
 *     in place after load, which was the jump.
 *   · FOR YOU (`forYou`) — a separate rail the explorer puts BELOW the feed (listings-explorer.tsx, the discovery band). It
 *     draws NOTHING — no box, no heading, no skeleton — until an answer ranked from the visitor's stored history comes back
 *     (Personalization on, consent v2 `p`, and something viewed or searched here before); so a first visit never sees it, and
 *     a returning one sees it appear under the feed, below the screen. Withdrawing Personalization removes it at once.
 * Only on the default home view — hidden as soon as a filter/search is active — except where the explorer places Trending as
 * the `recovery` rail under a sparse answer (see the prop).
 */
/** A card's "show on map" from a rail: the explorer listens, and may inject the listing into its map. One identity, so the card's memo holds. */
export const locateFromRail = (l: SerializedListingCard) => { window.dispatchEvent(new CustomEvent('eno:locate', { detail: { id: l.id, listing: l } })) }

/** ⚠️ MEMO: the explorer above re-renders on its own state, and each pass re-rendered these cards in full (speed audit, 2026-11-03). */
export const ForYouRail = memo(function ForYouRail({ initial, recovery = false, look = 'rail', lead = false, lcpMedia, liveMedia, goods = false, forYou = false, sectionClassName }: {
  initial?: SerializedListingCard[]
  /** The separate "For you" rail (see the header): unseeded, drawn only once a history-ranked answer exists. */
  forYou?: boolean
  /** 'lane': the home page's phone lane (shelf.tsx LANE_*), inert from `sm`. */
  look?: RailLook
  /** The home page's lead lane: its heading the page's one display line on a phone (shelf.tsx LEAD_TITLE, owner-approved
   *  2026-11-15 (build 7), cook r07 home: "Trending leads"). */
  lead?: boolean
  /**
   * The home page's phone lane leads the page, so its first card is the phone's LCP: a media-scoped preload (ListingCard
   * `lcp` as a media query — listings-explorer.tsx passes the phone's). Omitted, no card here claims it.
   */
  lcpMedia?: string
  /**
   * ⛔ PERSONALIZE ONLY WHERE THIS COPY IS SHOWN. The home page renders this rail twice — the phone's lane above the feed
   * (hidden from `sm`) and the shelf under the feed (hidden below `sm`) — so each asks /api/recommendations only while its
   * media query matches at mount; the other keeps its seed and costs nothing. Omitted, it always asks (as before).
   */
  liveMedia?: string
  /**
   * The explorer renders this rail a SECOND way: under a searched/filtered feed that came back with
   * one to seven results (E-ZERO, 2026-09-29), as the thing to do next. The filtered-URL hide below
   * exists for the home placement, where a trending rail over filtered results is redundant — under
   * a sparse answer it is the point, so `recovery` switches that hide off. Default false: the home
   * placement is unchanged.
   */
  recovery?: boolean
  /**
   * ⛔ THE RECOVERY UNDER THE GOODS SEARCH ON A PHONE (owner-approved 2026-11-14, cook r06 goods; listings-explorer.tsx
   * `goodsLook`): the same two-column grid as the results above it (Shelf `phoneGrid="goods"`) of goods cards (ListingCard
   * `look`). From sm, and without it, the rail as before.
   */
  goods?: boolean
  sectionClassName?: string
}) {
  const { tr } = useLanguage()
  const router = useRouter()
  const openListing = useCallback((x: SerializedListingCard) => router.push(`/listings/${x.id}`), [router])
  // Perf Phase 1: the home landing passes the SERVER-KNOWN "Trending now" seed, so the
  // rail's geometry (including the thin-catalog empty → hidden case) is final at first
  // paint — the SSR'd skeletons collapsing on the client's empty answer was the
  // homepage's dominant CLS (0.15). ⛔ Nothing upgrades it in place any more (the header): Trending stays Trending.
  const [listings, setListings] = useState<SerializedListingCard[] | null>(forYou ? null : (initial ?? null))
  const [active, setActive] = useState(true) // default (unfiltered) home view?

  const seeded = !forYou && initial !== undefined
  // `gen` drops a response that a newer load or a withdrawal has overtaken — without it, a history request already in flight
  // when the visitor switched Personalization off would land afterwards and put the For you rail back (/privacy promises a
  // withdrawal takes effect on screen at once).
  const gen = useRef(0)
  const load = useCallback(() => {
    const my = ++gen.current
    const params = new URLSearchParams()
    if (forYou) {
      // ⛔ ONLY FROM THE STORED HISTORY, ONLY WITH PERSONALIZATION (consent v2 `p`): no history, no request, no rail.
      if (!personalizationAllowed()) return
      const s = getRecoSignals()
      if (s.terms.length + s.categories.length + s.brands.length === 0) return
      const terms = Array.from(new Set(s.terms.filter(Boolean))).slice(0, 6)
      if (terms.length) params.set('terms', terms.join(','))
      if (s.categories.length) params.set('cats', s.categories.join(','))
      if (s.brands.length) params.set('brands', s.brands.join(','))
    } else {
      // Trending: the server seed IS the answer — a seeded rail asks nothing and never changes (the header).
      if (seeded) return
      // The copy nobody sees at this width asks nothing (`liveMedia`, above).
      if (liveMedia && typeof window.matchMedia === 'function' && !window.matchMedia(liveMedia).matches) return
    }
    fetch(`/api/recommendations?${params.toString()}`)
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => {
        if (!d || my !== gen.current) return
        const next: SerializedListingCard[] = d.listings || []
        // For you: only a personalised answer of the floor or more draws the rail; anything else leaves it absent.
        if (forYou) { if (d.personalized && next.length >= MIN_RAIL_ITEMS) setListings(next); return }
        setListings(next)
      })
      .catch(() => {})
  }, [forYou, seeded, liveMedia])

  useEffect(() => {
    load()
    if (!forYou) return
    const onConsent = () => {
      // Withdrawn: the rail goes at once (and anything in flight was asked with the history); granted: it may come.
      if (!personalizationAllowed()) { gen.current++; setListings(null); return }
      load()
    }
    // `eno:consent` is same-tab; a withdrawal in ANOTHER tab arrives as `storage` (key null = cleared),
    // the same filter AnalyticsTags uses — /privacy promises the change takes effect at once on this device.
    const onStorage = (e: StorageEvent) => { if (e.key === null || e.key === CONSENT_V2_KEY) onConsent() }
    window.addEventListener('eno:consent', onConsent)
    window.addEventListener('storage', onStorage)
    return () => { window.removeEventListener('eno:consent', onConsent); window.removeEventListener('storage', onStorage) }
  }, [load, forYou])

  // Hide when the feed is filtered/searched (the explorer broadcasts 'eno:query' on
  // every URL change; it also covers popstate/deep-links).
  useEffect(() => {
    const check = () => {
      const p = new URLSearchParams(window.location.search)
      const filtered = FILTER_KEYS.some((k) => p.has(k)) || Array.from(p.keys()).some((k) => k.startsWith('attr_') || k.startsWith('range_'))
      setActive(!filtered)
    }
    check()
    window.addEventListener('eno:query', check)
    window.addEventListener('popstate', check)
    return () => { window.removeEventListener('eno:query', check); window.removeEventListener('popstate', check) }
  }, [])

  if (!active && !recovery) return null
  // For you: nothing at all until its answer is here — never a box, a heading or a skeleton (the header).
  if (forYou && listings === null) return null
  // Sparse-rail grace: below the floor a rail is two cards and a void — hide it and let
  // the feed grid (which shows everything) carry the page. `null` still means "loading".
  if (listings !== null && listings.length < MIN_RAIL_ITEMS) return null

  const lane = look === 'lane'
  const cardW = lane ? LANE_CARD_W : RAIL_CARD_W
  return (
    // Cards are PIXEL-IDENTICAL to the feed grid below (RAIL_CARD_W == one grid column) so
    // the rail reads as one family with the grid — or, as a home lane on a phone, 220px (shelf.tsx LANE_*).
    <Shelf
      icon={forYou ? Sparkles : TrendingUp}
      title={forYou ? tr('For you', 'Dành cho bạn') : tr('Trending now', 'Đang thịnh hành')}
      look={look}
      plain={!recovery}
      sectionClassName={sectionClassName}
      lead={lead}
      watch={listings?.length ?? 0}
      phoneGrid={goods ? 'goods' : undefined}
      // A phone lane sends its first cards only; the rest mount on touch or idle (shelf.tsx useLaneHead, 2026-11-29).
      // Not in the goods phone grid (commit gate): there the reader scrolls the page, not the row, so nothing would fill it.
      headCards={lane && !goods ? LANE_HEAD : undefined}
    >
      {listings === null
        ? // Un-seeded call sites only — the home landing passes `initial`, so this branch
          // never runs there. RAIL_SKELETON_COUNT (4) fills the widest row exactly; six
          // over-promised against the MIN_RAIL_ITEMS floor of three.
          <ListingCardSkeletons count={RAIL_SKELETON_COUNT} className={cardW} />
        : listings.map((l, i) => (
            <div key={l.id} data-sid={l.sellerId} className={cardW}>
              <ListingCard
                listing={l}
                onOpen={openListing}
                onLocate={locateFromRail}
                lane={lane}
                look={goods ? 'goods' : undefined}
                sizes={lane ? LANE_CARD_SIZES : undefined}
                // The phone's LCP, where this lane leads the page (`lcpMedia`); every other card is lazy, as before.
                {...(lcpMedia && i === 0 ? { priority: true, lcp: lcpMedia } : {})}
              />
            </div>
          ))}
    </Shelf>
  )
})
