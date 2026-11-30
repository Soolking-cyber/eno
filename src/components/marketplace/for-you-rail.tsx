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
import { getRecoSignals, getInboundQuery } from '@/lib/reco-signals'
import { ListingCardSkeletons } from './listing-card-skeleton'

const FILTER_KEYS = ['category', 'q', 'brand', 'subcategory', 'type', 'district', 'province', 'ward', 'condition', 'priceMin', 'priceMax']

/** "For You" — a horizontal rail at the very top of the home feed. Personalized from
 *  the user's own on-site signals when they switched Personalization on (consent v2 `p`);
 *  otherwise Trending (plus the search terms they arrived with). Only shows on the default home view — hides as soon as a filter/search is
 *  active (it would be redundant over filtered results) — except where the explorer places it
 *  as the `recovery` rail under a sparse answer (see the prop). */
/** A card's "show on map" from a rail: the explorer listens, and may inject the listing into its map. One identity, so the card's memo holds. */
export const locateFromRail = (l: SerializedListingCard) => { window.dispatchEvent(new CustomEvent('eno:locate', { detail: { id: l.id, listing: l } })) }

/** ⚠️ MEMO: the explorer above re-renders on its own state, and each pass re-rendered these cards in full (speed audit, 2026-11-03). */
export const ForYouRail = memo(function ForYouRail({ initial, recovery = false, look = 'rail', lead = false, lcpMedia, liveMedia, goods = false }: {
  initial?: SerializedListingCard[]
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
}) {
  const { tr } = useLanguage()
  const router = useRouter()
  const openListing = useCallback((x: SerializedListingCard) => router.push(`/listings/${x.id}`), [router])
  // Perf Phase 1: the home landing passes the SERVER-KNOWN "Trending now" seed, so the
  // rail's geometry (including the thin-catalog empty → hidden case) is final at first
  // paint — the SSR'd skeletons collapsing on the client's empty answer was the
  // homepage's dominant CLS (0.15). Personalization then upgrades the CONTENT in place.
  const [listings, setListings] = useState<SerializedListingCard[] | null>(initial ?? null)
  const [personalized, setPersonalized] = useState(false)
  // ⛔ "For you" FADES IN WHERE "Trending now" STOOD (owner, 2026-11-30: "ui jumps on reload showing trending now for a split
  // then for you" → "Smooth swap, no blank"). The seed shows at once, as the server drew it (it is the phone's LCP), and the
  // personalized answer replaces it in the same box — a horizontal rail, so its height never changes — fading up
  // (globals.css `.reco-swap`, nothing under reduced motion) instead of snapping. Never hidden while it waits: a hidden seed
  // cost the returning visitor a blank row and the page its LCP (commit gate, 2026-11-30).
  const [swapped, setSwapped] = useState(false)
  const [active, setActive] = useState(true) // default (unfiltered) home view?

  const seeded = initial !== undefined
  // ⛔ WITHDRAWING PERSONALIZATION TAKES EFFECT ON SCREEN, NOT ON THE NEXT LOAD — /privacy promises
  // it. `fromHistory` marks content that was ranked from the visitor's stored history (it is NOT the
  // same as `personalized`: the server also says "personalized" for an answer built only from the
  // inbound search terms, which need no consent). `gen` drops a response that a newer load or a
  // withdrawal has overtaken — without it, a history request already in flight when the visitor
  // switched Personalization off would land afterwards and put the history-ranked rail back.
  const fromHistory = useRef(false)
  const gen = useRef(0)
  // Read through a ref so a parent that passes a fresh array each render cannot re-run the
  // effect below (and its fetch) on every render.
  const seed = useRef(initial)
  seed.current = initial
  const load = useCallback(() => {
    const my = ++gen.current
    const params = new URLSearchParams()
    const terms: string[] = []
    // Inbound intent (campaign/referrer query) is contextual — used even without
    // stored-history consent, since it's the explicit intent they arrived with.
    const inbound = getInboundQuery()
    if (inbound) terms.push(inbound)
    // Stored on-site history (searches + viewed categories/brands) — only with the
    // Personalization purpose. ⛔ NOT "on until declined" any more: that sent a visitor's
    // history to /api/recommendations before they had answered anything (consent v2).
    let withHistory = false
    if (personalizationAllowed()) {
      const s = getRecoSignals()
      terms.push(...s.terms)
      if (s.categories.length) params.set('cats', s.categories.join(','))
      if (s.brands.length) params.set('brands', s.brands.join(','))
      withHistory = s.terms.length + s.categories.length + s.brands.length > 0
    }
    const uniqTerms = Array.from(new Set(terms.filter(Boolean))).slice(0, 6)
    if (uniqTerms.length) params.set('terms', uniqTerms.join(','))
    // Seeded + signal-less: the server seed IS the trending answer — skip the fetch
    // entirely (one less cold-start request; a guest with no history gains nothing).
    if (seeded && !uniqTerms.length && !params.has('cats') && !params.has('brands')) return
    // The copy nobody sees at this width keeps its seed (`liveMedia`, above).
    if (liveMedia && typeof window.matchMedia === 'function' && !window.matchMedia(liveMedia).matches) return
    fetch(`/api/recommendations?${params.toString()}`)
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => {
        if (!d || my !== gen.current) return
        const next: SerializedListingCard[] = d.listings || []
        // Never collapse a rendered rail: an empty OR sub-floor personalized answer keeps
        // the current (seed/previous) content instead of yanking the section away — the
        // MIN_RAIL_ITEMS render gate below would hide the rail for a 1–2 item answer, so
        // adopting one would collapse a rail the seed had legitimately filled.
        setListings((prev) => (next.length >= MIN_RAIL_ITEMS ? next : seeded ? prev : next))
        if (next.length >= MIN_RAIL_ITEMS) {
          fromHistory.current = withHistory
          setPersonalized(!!d.personalized)
          setSwapped(!!d.personalized)
        }
      })
      .catch(() => {})
  }, [seeded, liveMedia])

  useEffect(() => {
    load()
    const onConsent = () => {
      // Withdrawn: put back what a visitor without Personalization sees — the server seed (or
      // nothing, which shows the skeletons until the history-free answer lands) — at once, then
      // let load() fetch that answer: without `p` it sends only the inbound terms, and for a
      // seeded rail with none it returns early, leaving the seed.
      if (!personalizationAllowed() && fromHistory.current) {
        gen.current++ // anything still in flight was asked with the history
        fromHistory.current = false
        setListings(seed.current ?? null)
        setPersonalized(false)
      }
      load() // granted: re-fetch personalized results the moment consent is given
    }
    // `eno:consent` is same-tab; a withdrawal in ANOTHER tab arrives as `storage` (key null = cleared),
    // the same filter AnalyticsTags uses — /privacy promises the change takes effect at once on this device.
    const onStorage = (e: StorageEvent) => { if (e.key === null || e.key === CONSENT_V2_KEY) onConsent() }
    window.addEventListener('eno:consent', onConsent)
    window.addEventListener('storage', onStorage)
    return () => { window.removeEventListener('eno:consent', onConsent); window.removeEventListener('storage', onStorage) }
  }, [load])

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
  // Sparse-rail grace: below the floor a rail is two cards and a void — hide it and let
  // the feed grid (which shows everything) carry the page. `null` still means "loading".
  if (listings !== null && listings.length < MIN_RAIL_ITEMS) return null

  const lane = look === 'lane'
  const cardW = lane ? LANE_CARD_W : RAIL_CARD_W
  return (
    // Cards are PIXEL-IDENTICAL to the feed grid below (RAIL_CARD_W == one grid column) so
    // the rail reads as one family with the grid — or, as a home lane on a phone, 220px (shelf.tsx LANE_*).
    <Shelf
      icon={personalized ? Sparkles : TrendingUp}
      title={personalized ? tr('For you', 'Dành cho bạn') : tr('Trending now', 'Đang thịnh hành')}
      sectionClassName={swapped ? 'reco-swap' : undefined}
      look={look}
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
