'use client'

import { basemapStyle, basemapTileUrl, PREVIEW_STYLE } from '@/lib/basemap'
import { useResolvedTheme } from '@/context/theme-context'
import Image from 'next/image'
import { isMockImageUrl } from '@/lib/listing-image'
import { useEffect, useMemo, useRef, useState } from 'react'
import { flushSync } from 'react-dom'
import { toast } from 'sonner'
import { Heart, Info, LocateFixed } from '@/components/ui/icons'
import { scrollBehavior } from '@/lib/reduced-motion'
import { PartnerBadge } from './partner-badge'
import { ImageMark } from './image-mark'
import { MapTravel, MapsDirectionsButton } from './map-travel'
import type { LatLng } from '@/lib/travel'
import type { SerializedListingCard, BuildingPin } from '@/lib/types'
import { cardCompactAbove, formatMoneyFull, compactPrice, moneyLocale, type MoneyLocale } from '@/lib/vnd'
import { useCurrency } from '@/context/currency-context'
import { approxCurrency } from '@/lib/fx-band'
import { currencyMark } from '@/lib/currencies'
import { Price } from './price'
import { useLanguage } from '@/context/language-context'
import { PopupPlace } from './place-name'
import { useFavorites } from '@/context/favorites-context'
import { LocalizedText } from './listing-content'
import { mayHaveSavedRow } from '@/lib/i18n/mt-saved'
import { haversineKm, getListingCoordinates, hasRealCoords, wardAreaKey } from '@/lib/geo'
import { radiusBoundingBox } from '@/lib/geo-radius'
import { MAP_GLYPH_LABEL, MAP_GLYPH_PATH, mapGlyphFor, type MapGlyph } from '@/lib/listing-map-glyph'
import { MapBuildingCard } from './map-building-card'
import { inTurn, MapRow } from './map-row'
import { fillTemplate } from '@/lib/i18n/placeholders'
import { clusterPoints, denseBounds, MAX_AT, pointAt, parseAt, rowPlace, searchAreaOf, startsAt, type Cluster, type MapPoint } from '@/lib/map-points'
import type { Nearby } from './area-filter'
import { OSM_CREDIT, CARTO_CREDIT } from '@/lib/map-credit'
import { cn } from '@/lib/utils'
import { handleExternalClick } from '@/lib/native-browser'
import { EnoLoader } from '@/components/ui/eno-loader'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { isModifiedClick, isPlainClick } from '@/lib/plain-click'

// Compact price for map labels (Airbnb-style price pins). VND uses the shared
// compactPrice, which follows the viewer's language — "850K" / "51M" / "1.2B"
// for everyone else (the Vietnamese shorthand is opaque to the expat audience),
// native "500k" / "51tr" / "1,2 tỷ" for vi; the rare non-₫ listing keeps its
// symbol-prefixed format.
/** The listing's title as the card shows it: the authored Vietnamese for vi, the embedded machine
 *  translation for the nine others when the feed carried one, else the source title. */
function pinListingTitle(l: SerializedListingCard, uiLang: string): string {
  if (uiLang === 'vi') return l.titleVi || l.title
  if (uiLang !== 'en') return l.titleI18n?.[uiLang] || l.title
  return l.title
}

function pinLabel(l: SerializedListingCard, locale: MoneyLocale, currency?: string, rate?: number, zero?: { free: string; job: string }): string {
  // ⚠️ A ZERO PRICE IS A WORD, NOT "0" — the rule <Price> applies one tap later in the popup: a free
  // item reads "Free", and a price-0 JOB is not free at all (its pay is in the posting), so its pin
  // says what it is. compactPrice(0) printed a bare "0", which reads as a broken pin.
  // ⚠️ THE WORDS COME IN FROM THE COMPONENT'S tr() (`zero`). Choosing them by `locale` here printed
  // English "Free" / "Job" on the pins for all nine machine-translated languages; the restyle effect
  // below re-labels the pins when the translations land.
  // A caller that passes no words still gets the authored Vietnamese, never an English default.
  // i18n-invariant: the fallback only — both call sites pass tr()'d words.
  if (l.price === 0) return l.listingType === 'job' ? (zero?.job ?? (locale === 'vi' ? 'Việc làm' : 'Job')) : (zero?.free ?? (locale === 'vi' ? 'Miễn phí' : 'Free'))
  // ⚠️ A PIN MUST NOT SHOW A BARE ĐỒNG MAGNITUDE TO SOMEONE READING IN DOLLARS. This returned
  // `compactPrice(l.price, locale)` unconditionally for ₫ listings — a unit-less "51M" — while every
  // other surface honoured the viewer's display currency. A USD reader saw "51M" on the pin and
  // "$1,950" one tap later, on the same listing.
  // Mirrors price-range-filter.tsx's compactAmt: convert first, keep the vi shorthand only when the
  // viewer is actually reading đồng, and never emit a magnitude without its unit.
  // ⚠️ THE "FOREIGN" FIGURE IS THE POPUP'S "≈" CURRENCY — never a different one. The popup (and every card) reads
  // "51,000,000 đ ≈ €1,750" — đồng first, the viewer's pick as the estimate (dollars for a đồng viewer, or when the pick's
  // rate fails its band: lib/fx-band `approxCurrency`, which this pin and <Price native> both read). From 2026-09-13
  // to 2026-11-23 that estimate was dollars for everyone, so the pin was too; a pin in the pick beside a "≈ $" popup is
  // what four reviewers flagged then. A first pass switched pins to đồng-only, and reviewers flagged the unit-less "51M".
  if (l.currency === '₫') {
    const foreign = currency && currency !== 'VND' && currency !== '₫' && rate
    if (!foreign) return compactPrice(l.price, locale)
    const d = l.price * (rate as number)
    const sym = currencyMark(currency)
    if (d >= 1_000_000) return `${sym}${(d / 1_000_000).toFixed(d % 1_000_000 === 0 ? 0 : 1)}M`
    if (d >= 1_000) return `${sym}${(d / 1_000).toFixed(d % 1_000 === 0 ? 0 : 1)}k`
    return `${sym}${Math.round(d)}`
  }
  // Rare non-₫ listing: same canonical vnd.ts formatter the popup one tap away uses
  // (the old local formatPrice hardcoded Intl en-US — audit P1 #9; it's deleted).
  return formatMoneyFull(l.price, l.currency, locale)
}

// The popup's place line: place-name.tsx PopupPlace (with the other place-name rules, so it can be tested without a map).

type Props = {
  listings: SerializedListingCard[]
  activeDistrict: string
  onOpenListing: (l: SerializedListingCard) => void
  selectedId?: string | null
  onHover?: (id: string | null) => void
  focusId?: string | null
  // "Search near you" centre + radius — when set, the map flies to it and draws the
  // radius circle (the listings are already narrowed to this radius upstream).
  nearby?: Nearby | null
  // A pin was tapped and its popup card opened — lets the result list scroll
  // that card into view (hover sync alone must not scroll under the cursor).
  onPinOpen?: (id: string) => void
  // Map centre after each pan/zoom — feeds the nearest-first sort of the list.
  onMove?: (c: { lat: number; lng: number }) => void
  // Province/ward signature — when it changes, the map re-fits to the (now area-
  // filtered) listings even if the top result happens to be unchanged.
  areaKey?: string
  /**
   * BUILDING PINS — one per partner project, counted server-side across the whole filtered set.
   * ⛔ THESE REPLACE ONLY THE PINS OF LISTINGS THAT HAVE A `buildingKey`. Every other listing keeps
   * its own pin and its existing behaviour (popup height-sync, the touch two-step, hover-to-open).
   * A reviewer specifically warned against turning every pin into an aggregate: the ordinary pin
   * path is load-bearing and has nothing to do with this feature.
   * ⚠️ While a building is selected the map goes back to individual pins for that tower's units, so
   * the user can actually see and pick between them.
   */
  buildings?: BuildingPin[]
  selectedBuilding?: string | null
  onSelectBuilding?: (key: string | null) => void
  /**
   * The explorer's own feed query string, so the building card asks for units with the SAME filters
   * the pin's count and price range were computed under. Without it the card's header and its strip
   * answer different questions — see map-building-card.tsx.
   */
  feedParams?: string
  /**
   * The GeoJSON outline of the ward or district being browsed, or null when there is none to draw.
   * Fetched by the explorer (see /api/geo/boundary) rather than here, so the map stays a renderer
   * and the request is shared with react-query's cache.
   */
  boundary?: unknown
  /**
   * Every curated district's outline, for the pick-a-district-on-the-map layer below. Fetched by
   * the explorer (see /api/geo/boundaries) so this component stays a renderer.
   */
  districtShapes?: { slug: string; name: string; nameEn: string; geojson: unknown }[]
  /** Selecting a district by clicking its shape. Absent → the layer is not drawn at all. */
  onSelectDistrict?: (slug: string) => void
  /**
   * THE PDP'S "APPROXIMATE AREA" (owner, 2026-09-30, P-MAP): a listing with no stored coordinate,
   * only a district or city. Drawn as a non-interactive circle and fitted to; the host passes NO
   * listings with it, so there is no pin. Absent everywhere but the PDP (listing-detail-map.tsx).
   */
  approximate?: { lat: number; lng: number; radiusM: number } | null
  /**
   * The centres of the wards no hand point places (/api/geo/ward-areas, keyed by geo.ts wardAreaKey): a row with no stored
   * point is pinned in its ward instead of on its city's centre (owner 2026-12-10, a Hội An listing on the Đà Nẵng centre).
   */
  wardAreas?: Readonly<Record<string, { lat: number; lng: number }>> | null
  /** Follow the app's dark scheme with CARTO's dark basemap: the PDP and the explorer. */
  themedBasemap?: boolean
  /**
   * EVERY PLACE THE WHOLE RESULT SET STANDS ON (/api/listings/map, 2026-12-26), grouped here into count bubbles. The explorer's
   * map passes it: before it, the map pinned only the rows the list had loaded (12 of 5,502 rentals). `null` = on its way: what
   * is drawn stays. `undefined` = not this map (the PDP), or the answer failed: the rows it was given are pinned, as before.
   */
  points?: MapPoint[] | null
  /** Employers' logos by `logoKey`, from the same answer (jobs only). */
  logos?: Readonly<Record<string, string>>
  /** Search what the map shows (the list follows). Absent: the map does not offer it. */
  onSearchArea?: (area: Nearby | null) => void
}

/** What a pin or a bubble stands for: a place of the result set, or a partner's building. */
type MapItem = { lat: number; lng: number; n: number; point?: MapPoint; building?: BuildingPin }
/** The card a building pin opens, or the same card over the listings of a tapped place (`at`). */
type PlaceCard = BuildingPin & { at?: string[]; approx?: boolean }

/** Closer than this on screen, two places are one bubble. */
const CLUSTER_PX = 84
/** From here buildings and single listings stand side by side: a bubble that cannot be zoomed apart would hide one of them. */
const APART_ZOOM = 17

/**
 * A count, and under it what the group starts at or who is hiring, in ONE white shape like every other pin (blind test of 26 Dec
 * 2026, six of six judges: near-black discs with a tab hung under them crowded the centre and hid the place names). More listings:
 * larger figures, so the crowded part of a city still reads first.
 */
function clusterHtml(n: number, label: string, active: boolean, under = '', strong = false): string {
  const size = n < 50 ? 13 : n < 1000 ? 15 : 17
  const ink = active ? '#fff' : '#111827'
  // The busiest areas on the screen carry a light blue plate: where the homes are is read before any figure is (lap 6, 26 Dec 2026).
  return `<div style="transform:translate(-50%,-50%) scale(${active ? 1.06 : 1});display:flex;flex-direction:column;align-items:center;justify-content:center;gap:2px;width:max-content;min-width:32px;min-height:32px;padding:${under ? '5px 9px' : '4px 8px'};background:${active ? '#0060df' : strong ? '#dbeafe' : '#fff'};color:${ink};border:1px solid ${active ? '#0060df' : strong ? '#93c5fd' : 'rgba(17,24,39,.16)'};border-radius:${under ? 12 : 9999}px;font-size:${size}px;font-weight:700;line-height:1.1;box-shadow:0 2px 8px rgba(0,0,0,.22);transition:transform .12s ease, background .12s ease;">${escapeHtml(label)}${under && `<div style="display:flex;gap:3px;font-size:11px;font-weight:400;line-height:14px;white-space:nowrap;color:${active ? '#fff' : '#475569'};">${under}</div>`}</div>`
}
/** How much of the map's bottom is under the fold or the phone's bottom bar, in pixels; at most half of it. */
function underFold(map: { getContainer: () => HTMLElement }): number {
  const r = map.getContainer().getBoundingClientRect()
  return Math.max(0, Math.min(r.height / 2, r.bottom - (window.innerHeight - (window.innerWidth < 768 ? 72 : 0))))
}
/** What the row of cards takes from a phone's map (map-row.tsx: 100px, above the credits), and a count's second line above it. */
const ROW_ROOM = 180
/** The row's length, and how many of a group's buildings it asks for. */
const ROW_CARDS = 12, ROW_TOWERS = 3
/** From this many on a count says what it starts at: under it the label would be wider than the news. */
const PRICED_FROM = 10
/** Employers' logos as a count's second line: 2:1 tiles from /schools, on the white they were captured for. */
const logosHtml = (logos: readonly string[]) => logos.map((l) => `<img src="/schools/logos/${escapeHtml(l)}" alt="" width="40" height="20" style="display:block;flex:none;max-width:none;width:40px;height:20px;border-radius:4px;object-fit:cover">`).join('')

// SELF-HOSTED (public/vendor/leaflet, byte-verified against the npm 1.9.4 tarball) — was
// unpkg.com, which meant any unpkg compromise = arbitrary JS on eno.vn with full session
// access (script-src had to allowlist the whole CDN; no SRI on a dynamic <script>). First-
// party also removes a DNS+TLS round-trip before the map can render.
const LEAFLET_JS = '/vendor/leaflet/leaflet.js'
const LEAFLET_CSS = '/vendor/leaflet/leaflet.css'

function loadLeaflet(cb: () => void, onError?: () => void) {
  if (typeof window === 'undefined') return
  const w = window as unknown as { L?: unknown }
  if (w.L) { cb(); return }
  if (!document.getElementById('leaflet-css')) {
    // Warm the tile origin now that the map is actually loading (used to be a global
    // preconnect but wasted an early-connection slot on the homepage).
    for (const href of ['https://basemaps.cartocdn.com']) {
      const pc = document.createElement('link')
      pc.rel = 'preconnect'; pc.href = href; pc.crossOrigin = ''
      document.head.appendChild(pc)
    }
    const link = document.createElement('link')
    link.id = 'leaflet-css'; link.rel = 'stylesheet'; link.href = LEAFLET_CSS
    document.head.appendChild(link)
  }
  const existing = document.getElementById('leaflet-js') as HTMLScriptElement | null
  if (existing) {
    if (w.L) cb()
    else {
      existing.addEventListener('load', cb, { once: true })
      // The tag may already have failed (a 'load' listener would never fire) —
      // surface that; removing the dead tag lets a retry inject a fresh one.
      existing.addEventListener('error', () => { existing.remove(); onError?.() }, { once: true })
    }
    return
  }
  const s = document.createElement('script')
  s.id = 'leaflet-js'; s.src = LEAFLET_JS; s.async = true
  s.onload = () => cb()
  s.onerror = () => { s.remove(); onError?.() }
  document.head.appendChild(s)
}

/**
 * ⛔ THE ZOOM AT WHICH A BUILDING PIN EARNS ITS NAME. Below this the pin is a fixed-width
 * glyph+count chip; at or above it the project name is appended.
 *
 * This number IS the fix for the overlap. 30 buildings share ~31 coordinates, and at city zoom each
 * was drawing a variable-width `name + count` pill — "The Metropole Thủ Thiêm 67" next to "Masteri
 * Thảo Điền 106" — which cannot tile, so they piled into an unreadable stack. A glyph and a count
 * are fixed width, so they can.
 *
 * ⚠️ AND THE NAME COMES BACK RATHER THAN GOING AWAY, which is the correction both reviewers pushed
 * for and they were right: in Vietnamese property search the project name (Vinhomes, Masteri) IS the
 * spatial anchor people scan for, so a permanently anonymous chip would force blind clicking. 14 is
 * where a reader has committed to a neighbourhood and the pins are sparse enough to carry text.
 */
const LABEL_ZOOM = 14

/** The stroked pictogram inside a pin. `currentColor` so one colour flips the whole mark. */
function glyphMark(glyph: MapGlyph, px: number): string {
  return `<svg viewBox="0 0 24 24" width="${px}" height="${px}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style="display:block;flex:none;"><path d="${MAP_GLYPH_PATH[glyph]}"/></svg>`
}

const escapeHtml = (v: string) =>
  v.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

/**
 * A BUILDING pin: one marker standing in for the units grouped at a project's coordinate — Rever
 * geocodes the PROJECT, so 157 units land on one point and would otherwise render as one unreachable
 * pile. The glyph says what kind of place it is, the count says how many are available, and the name
 * appears once the map is zoomed in far enough for it to fit.
 *
 * ⛔ SAME ESCAPING RULE AS pinHtml, AND HERE IT IS NOT THEORETICAL. `pinHtml` only ever receives
 * formatter output (digits and a currency symbol); this receives a building NAME that came from a
 * third party's web page, so the escape is the actual boundary, not a precaution.
 */
function buildingPinHtml(name: string, count: number, active: boolean, glyph: MapGlyph, withName: boolean): string {
  const bg = active ? '#0060df' : '#111827'
  const scale = active ? 1.06 : 1
  const label = withName
    ? `<span style="max-width:13ch;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${escapeHtml(name)}</span>`
    : ''
  return `<div style="transform:translate(-50%,-50%) scale(${scale});display:inline-flex;align-items:center;gap:4px;background:${bg};color:#fff;border:1px solid rgba(255,255,255,.28);border-radius:9999px;padding:3px 7px;font-size:11px;font-weight:700;line-height:1;white-space:nowrap;box-shadow:0 2px 8px rgba(0,0,0,.3);transition:transform .12s ease, background .12s ease;">${glyphMark(glyph, 13)}${label}<span style="background:rgba(255,255,255,.22);border-radius:9999px;padding:1px 5px;font-size:10px;">${count}</span></div>`
}

/**
 * A single listing's pin: the type glyph and its compact price.
 *
 * ⚠️ THE PRICE STAYS AT EVERY ZOOM, and that is deliberate rather than an oversight of "make the
 * pins small". A price is already short and near-fixed width ("6.8M", "$258"), so it is not what
 * piled up — the variable-width building NAMES were. Dropping it would also throw away the currency
 * correctness `pinLabel` exists to guarantee, and leave a map of identical marks with nothing to
 * choose between. Smaller type and tighter padding is what "small" buys here.
 */
function pinHtml(label: string, active: boolean, glyph: MapGlyph): string {
  // INVARIANT: label is interpolated into raw HTML — escape it (audit P2). Today every
  // caller feeds formatter output (digits + currency), but the safety must not depend
  // on that staying true.
  const esc = escapeHtml(label)
  const bg = active ? '#0060df' : '#ffffff'
  const color = active ? '#ffffff' : '#1a202c'
  const border = active ? '#0060df' : '#d8dee6'
  const scale = active ? 1.08 : 1
  return `<div style="transform:translate(-50%,-50%) scale(${scale});display:inline-flex;align-items:center;gap:3px;background:${bg};color:${color};border:1px solid ${border};border-radius:9999px;padding:3px 7px;font-size:11px;font-weight:700;line-height:1;white-space:nowrap;box-shadow:0 1px 5px rgba(0,0,0,.22);transition:transform .12s ease, background .12s ease;">${glyphMark(glyph, 12)}<span>${esc}</span></div>`
}

/**
 * The basemap credit. A LICENCE OBLIGATION, not a design flourish.
 *
 * The tiles come from `basemaps.cartocdn.com` — CARTO's free basemaps, rendered from
 * OpenStreetMap data under the ODbL. We pay nothing for them and crediting both parties is the
 * condition of that. Both of this app's maps had `attributionControl: false` and passed no
 * `attribution` string, so a commercial marketplace was serving those tiles with no credit at all.
 *
 * ⚠️ HAND-ROLLED RATHER THAN LEAFLET'S CONTROL, deliberately. `L.control.attribution` renders an
 * unstyled `.leaflet-control-attribution` box (white, 11px, its own font stack) that conforms to
 * nothing in docs/design-language.md, and the only way to restyle it is a global selector —
 * globals.css is not this task's file, and a global override for two components is the wrong shape
 * anyway. The task sanctions a custom line for exactly this reason.
 *
 * ⚠️ `pointer-events-none` on the wrapper with `pointer-events-auto` on the links: the credit must
 * be clickable (a credit nobody can follow is decoration) while the ~2px of padding around it must
 * not swallow a map drag that happens to start there.
 *
 * ⚠️ The basemap is ALWAYS LIGHT — CARTO `light_all` does not follow the app theme — so this needs
 * a backdrop rather than a theme-coloured text token alone, or it becomes unreadable wherever the
 * tiles are pale. Same treatment as the trip map's legend and coverage notice.
 */
function MapCredit({ className }: { className?: string }) {
  const { tr } = useLanguage()
  return (
    <p
      className={cn(
        // `gap-1` separates the two credits instead of a whitespace text node: `jsx-no-literals`
        // rejects bare strings in JSX — including `{\' \'}` — and the rule is right to, because it
        // is what stops untranslated copy shipping. So the words go through `tr` and the spacing
        // is layout.
        // ⚠️ OPAQUE `bg-card`, not `bg-card/85`. The basemap is always light, so a translucent chip
        // composites toward WHITE — in dark mode that lightened the chip under light-grey `ink-4`
        // text and measured 4.19:1, under the 4.5:1 floor. Present-but-illegible does not discharge
        // a licence obligation. Opaque, the chip is the theme's own surface and the ratio is 5.9:1
        // (light) / 6.6:1 (dark) regardless of what the tiles are doing underneath. Both measured on a
        // production build, not derived — an earlier version of this comment claimed 12.6:1 for dark,
        // which was a guess written before the measurement and wrong.
        // z-800: below `.leaflet-bottom` (1000) so the zoom control stays on top, and below the
        // floating listing card (1100). It does NOT need to beat the popup pane's 700 — see the note
        // on OVERLAY_Z in trip-map.tsx: `.leaflet-map-pane`'s transform contains that whole ladder at
        // z-400. 800 is insurance for Leaflet's non-transform fallback, where it would not.
        // ⚠️ QUIETER, NOT GONE — see src/lib/map-credit.ts for why the second option does not
        // exist. The credit was a solid `bg-card` chip with underlined links, which on a pale
        // basemap read as a UI control the visitor was meant to use. It is a legal footnote, so
        // it should look like one: a translucent backdrop that only resolves against the tiles,
        // ink at the quietest step, and the underline held back until hover. It stays legible
        // (the blur keeps it readable over any tile) and stays clickable, which is what the
        // licence actually asks for.
        // ⚠️ THE CREDIT IS ALWAYS A SINGLE ⓘ, ON EVERY VIEWPORT. Owner, 2026-08-16: "on map remove
        // these on mobile so annoying", then "do collapse on desktop too". Removing it is not
        // available — src/lib/map-credit.ts says why, and it is a licence condition, not a style
        // choice — but collapsing it is: OSM's attribution guidance accepts a compact form provided
        // the credit stays reachable, which is exactly what Google Maps, Mapbox and Apple ship. The
        // ⓘ opens the same copyright page the sentence linked to, so the obligation is discharged
        // and ~250px of legal footnote stops competing with the map.
        // (One exception, and it is not this credit: on a home-to-rent listing page below md, the map PICTURE's credits
        // — listing-map-preview.tsx `look="sheet"` — show their wording on one quiet plate, owner-approved 2026-11-14, cook
        // r05 "rental-c". There that file is no longer this credit's twin; this live map, and the full-screen map the
        // picture opens, keep the ⓘ.)
        // ⚠️ THE REQUIRED WORDING IS THE LINK'S ACCESSIBLE NAME — `aria-label={OSM_CREDIT}` — and
        // there is exactly ONE link per provider. Two earlier attempts were both reviewer-refuted:
        // `hidden` on the text removed it from the accessibility tree entirely (display:none is not
        // "still in the DOM for readers", whatever the comment claimed), and `sr-only` alongside the
        // icon left FOUR focusable links, so a keyboard or screen-reader user met each credit twice.
        // One control, carrying the exact ODbL wording as its name, is both.
        // ⚠️ NO `tap-44` HERE, AND THE NUMBERS BELOW ARE THE REAL ONES. Each control is `size-5`
        // (20px) and `gap-1` puts 4px between them. That spacing is exactly why tap-44 is refused:
        // docs/design-language.md records that an UNPOSITIONED tap-44 expands over its positioned
        // ancestor, and two 44px hit areas 4px apart would also swallow each other. A footnote link
        // is not a primary control — the sentence it replaces was not 44px either, so nothing
        // regressed — but if these ever need proper targets, position them first.
        'pointer-events-none absolute z-[800] flex items-center gap-1 rounded-lg bg-card/70 px-1 py-px text-3xs leading-none text-ink-4/80 material backdrop-blur-[2px]',
        className,
      )}
    >
      {/* ⚠️ `handleExternalClick`, like every other third-party link in the app. Inside the
          Capacitor shell a bare target=_blank hands the URL to Safari/Chrome and LEAVES eno —
          src/lib/native-browser.ts calls that hard exit "the most jarring thing a wrapped app
          does". These are pure go-and-look destinations, so they belong in the in-app browser, one
          Done tap from the map. (The single documented exception is evisa.gov.vn, for reasons that
          do not apply here.) A credit the native app cannot follow is decoration. */}
      {/* ⛔ THE GLYPH'S OWN CIRCLE IS THE CIRCLE — there is no bordered ring around it any more
          (owner, 2026-08-18: "any icon with circle around either make them big so outline circle
          matches the button cirlce or find simple version without circle of icon itslef in solar
          pack"). These read as TWO concentric rings: a 20px `rounded-full border` box with a 10px
          ⓘ floating inside it, the glyph's own ring a third of the width of the one around it.
          ⚠️ THE SECOND OPTION IS NOT AVAILABLE AND I CHECKED BEFORE CHOOSING: Solar v2 Outline ships
          `info-circle` and `info-square` and no bare "i", so there is no circle-free info glyph to
          swap to. Growing the glyph to fill the box is the other half of the owner's instruction and
          it costs nothing — the control is the same 20px, the ring is the same ring, there is just
          one of it now and it is twice the size.
          ⚠️ THE CREDITS THEMSELVES ARE UNTOUCHABLE — OSM and CARTO attribution is a licence
          obligation, never translated, never removed. This is the ring around the link, not the
          link. */}
      <a
        className="pointer-events-auto flex size-5 items-center justify-center leading-none transition-colors hover:text-body"
        href="https://www.openstreetmap.org/copyright"
        onClick={handleExternalClick}
        target="_blank"
        rel="noreferrer"
        aria-label={OSM_CREDIT}
      >
        <Info className="size-5" />
      </a>
      {/* ⛔ CARTO GETS ITS OWN CONTROL. The first version of this collapse hid the CARTO link and
          pointed a single ⓘ at OpenStreetMap only — all three reviewers caught that it left CARTO's
          attribution unreachable, which is a worse licence position than the verbose credit it
          replaced. Two providers, two reachable credits; they are 16px each, so the clutter the
          owner objected to is still gone. */}
      <a
        className="pointer-events-auto flex size-5 items-center justify-center leading-none transition-colors hover:text-body"
        href="https://carto.com/attributions"
        onClick={handleExternalClick}
        target="_blank"
        rel="noreferrer"
        aria-label={CARTO_CREDIT}
      >
        <Info className="size-5" />
      </a>
    </p>
  )
}

export function ListingsMap({ listings, activeDistrict, onOpenListing, selectedId, onHover, focusId, nearby, areaKey, onPinOpen, onMove, buildings, selectedBuilding, onSelectBuilding, feedParams, boundary, districtShapes, onSelectDistrict, approximate = null, themedBasemap = false, wardAreas = null, points, logos, onSearchArea }: Props) {
  const pointMode = points !== undefined
  // Every pin, card and travel estimate reads a row's place through this: its stored point, else its ward's centre, else its city's.
  // …and a listing opened from a place (`points`) stands on that place, so its card opens over the pin that was tapped.
  const placedRef = useRef(new Map<string, { lat: number; lng: number }>())
  const coordsOf = (l: Parameters<typeof getListingCoordinates>[0]) => placedRef.current.get(l.id) ?? getListingCoordinates(l, wardAreas)
  const { lang: uiLang, tr } = useLanguage()
  const { isFavorite, toggle } = useFavorites()
  const { currency: shownCurrency, fromLanguage, rates: fxRates } = useCurrency()
  // The language's currency is not a pick: a pin has room for one figure, and that one is đồng (currency-context `fromLanguage`).
  const pickedCurrency = fromLanguage ? 'VND' : shownCurrency
  // A foreign pick → a pin in the popup's "≈" currency (see pinLabel): the pick, or dollars when its rate fails the band.
  // /api/fx publishes 'currency per 1 VND', so this multiplies; `approxCurrency` is the same check <Price native> uses, so a
  // pin never shows a figure the popup would refuse to. Undefined until the rates land (the pin then reads đồng).
  const foreignPick = !!pickedCurrency && pickedCurrency !== 'VND' && pickedCurrency !== '₫'
  const est = foreignPick ? approxCurrency(pickedCurrency, fxRates) : null
  const displayCurrency = foreignPick ? (est?.code ?? 'USD') : pickedCurrency
  const displayRate = est?.rate
  // Pin + card amounts follow the viewer's UI language from CONTEXT — a former
  // `lang` prop was a content-localization hint some hosts hardcoded (listing-
  // detail-map passed 'vi'), so it could never drive money formatting; it was
  // unused and has been removed.
  const locale = moneyLocale(uiLang)
  // The zero-price pin words (see pinLabel) and the pin-name nouns, resolved at RENDER: strings, so they can
  // sit in the restyle effect's deps and a translation that lands later (warm batch or lazy) re-labels the
  // pins. Computing them inside the effect would capture whatever tr returned when it last ran.
  const zeroFree = tr('Free', 'Miễn phí')
  const zeroJob = tr('Job', 'Việc làm')
  const glyphName = Object.fromEntries((Object.keys(MAP_GLYPH_LABEL) as MapGlyph[]).map((g) => {
    const viName = MAP_GLYPH_LABEL[g].vi
    return [g, tr(MAP_GLYPH_LABEL[g].en, viName.charAt(0).toUpperCase() + viName.slice(1))]
  })) as Record<MapGlyph, string>
  const glyphNamesKey = Object.values(glyphName).join('|')
  const mapRef = useRef<HTMLDivElement>(null)
  const mapInstanceRef = useRef<any>(null)
  // The basemap style follows the scheme only where the host opted in (the PDP); read in the init
  // effect through a ref so a theme flip swaps the tile URL (effect below) instead of rebuilding the map.
  const resolvedTheme = useResolvedTheme()
  const darkTiles = themedBasemap && resolvedTheme === 'dark'
  // The browse map wears the labelled street style (Voyager, the listing page's map picture): on the pale one the streets, the
  // water and the parks between the bubbles were hard to tell apart.
  const tileStyle = pointMode && !darkTiles ? PREVIEW_STYLE : basemapStyle(darkTiles)
  const tileStyleRef = useRef(tileStyle)
  tileStyleRef.current = tileStyle
  /** The basemap tiles' alt, read as each tile loads (the init effect below). */
  const tileAltRef = useRef('')
  tileAltRef.current = tr('Map', 'Bản đồ')
  const tileLayerRef = useRef<any>(null)
  const retinaRef = useRef<'@2x' | ''>('')
  const approxLayerRef = useRef<any>(null)
  /** True once the map is zoomed in far enough for building pins to carry their names. */
  const [labelled, setLabelled] = useState(false)
  const markersRef = useRef<Map<string, any>>(new Map())
  /**
   * ⛔ THE HTML EACH MARKER IS CURRENTLY SHOWING, so the restyle effect can skip the ones that did
   * not change. `setIcon` REPLACES the marker's DOM element, taking hover state, the `riseOnHover`
   * z-index and the element the touch two-step is mid-tap on with it. That effect now also runs on
   * `buildings` and `selectedBuilding`, so without this a building refetch — or selecting any
   * tower — would tear down and rebuild every unrelated pin on the map, which a reviewer flagged as
   * exactly the destruction the setIcon approach was chosen to avoid.
   */
  const markerHtmlRef = useRef<Map<string, string>>(new Map())
  /**
   * ⚠️ THE SELECT CALLBACK LIVES IN A REF, like `listings` below and for the same reason. Marker
   * click handlers are captured when the marker is built; putting the prop in this effect's deps
   * instead would rebuild every marker whenever the parent re-rendered with a fresh inline arrow —
   * which is what made clicking a building appear to do nothing and the map snap back.
   */
  const onSelectBuildingRef = useRef(onSelectBuilding)
  onSelectBuildingRef.current = onSelectBuilding
  const boundaryLayerRef = useRef<any>(null) // the ward/district outline layer
  const districtLayerRef = useRef<any>(null) // the pick-a-district hover/click layer
  const areaShapeRef = useRef<any>(null) // the area-search overlay — a RECTANGLE, see below
  const fitKeyRef = useRef<string>('') // last filter signature we auto-fit bounds for
  const fittedIdsRef = useRef<Set<string>>(new Set()) // the rows that fit was made for
  const wardFitRef = useRef(0) // of those, how many sat at their ward's centre when the view was last fitted (wardAreas)
  const userTouchedRef = useRef(false) // the reader has pressed, scrolled or keyed the map since that fit
  const [ready, setReady] = useState(false)
  // Leaflet script failed to load (offline / blocked) — without this the overlay
  // spinner spins forever. `loadTry` re-runs the loader effect on Retry.
  const [loadError, setLoadError] = useState(false)
  const [loadTry, setLoadTry] = useState(0)
  // Airbnb-style: a pin tap opens a small info card (not a direct navigation). The
  // ref mirrors the open card id so marker/map click handlers (captured in effects)
  // always see the current value without stale closures.
  const [card, setCard] = useState<SerializedListingCard | null>(null)
  /**
   * The building pin's own card. Separate state from `card` because the two are different objects
   * with different lifetimes — a listing card follows hover on desktop and the touch two-step on
   * mobile, while this one is opened by an explicit tap and dismissed explicitly.
   */
  const [buildingCard, setBuildingCard] = useState<PlaceCard | null>(null)
  const [buildingCardPos, setBuildingCardPos] = useState<{ x: number; y: number; above: boolean; centered?: boolean; ox?: number; oy?: number } | null>(null)
  // Card pops ABOVE the tapped pin (anchored to its screen position) — `above`
  // flips it below the pin when there isn't room near the top edge.
  const [cardPos, setCardPos] = useState<{ x: number; y: number; above: boolean; centered?: boolean } | null>(null)
  const cardIdRef = useRef<string | null>(null)

  // Viewer location for the popup's travel estimate. Reuse the "search near you"
  // location when it's already set (no re-prompt); otherwise the popup's button asks.
  const [geoLoc, setGeoLoc] = useState<LatLng | null>(null)
  const [locState, setLocState] = useState<'idle' | 'loading' | 'denied'>('idle')
  const userLoc: LatLng | null = geoLoc ?? (nearby && !nearby.wideKm ? { lat: nearby.lat, lng: nearby.lng } : null)
  const noLocation = () => {
    setLocState('denied')
    // The map's own button has no line to say it on, as a card's "Travel time" has.
    if (goHereRef.current) toast.error(tr('Could not get your location. Allow location access and try again.', 'Không lấy được vị trí. Hãy cho phép truy cập vị trí và thử lại.'))
    goHereRef.current = false
  }
  const requestLoc = () => {
    if (typeof navigator === 'undefined' || !navigator.geolocation) { noLocation(); return }
    setLocState('loading')
    navigator.geolocation.getCurrentPosition(
      (pos) => { setGeoLoc({ lat: pos.coords.latitude, lng: pos.coords.longitude }); setLocState('idle') },
      noLocation,
      { enableHighAccuracy: false, timeout: 8000, maximumAge: 5 * 60 * 1000 },
    )
  }
  // Mirror `listings` into a ref so the map/marker event handlers (captured once in
  // effects) read the current set without stale closures. Synced in an effect, not
  // during render (the handlers only fire on user interaction, well after commit).
  const listingsRef = useRef(listings)
  useEffect(() => { listingsRef.current = listings }, [listings])

  // Card sizes ADAPT to the map viewport: on a short map (e.g. the listing-detail
  // location map ~260px tall) we use a slim, image-less horizontal card so the popup
  // never dwarfs the map; on a full-screen map it's the tall Airbnb-style card.
  /** Breathing room above and below a centred card, and the gap that keeps the pin out from under it. */
  const CARD_MARGIN = 12
  // 40, not 26: the pin is a PILL CENTRED ON ITS ANCHOR (see pinHtml), so ~half its height sits above
  // the point we pan to, and a selected pin is scaled up on top of that. Measured at 26 the pin's top
  // edge still overlapped the card by ~5px on a tall map.
  const PIN_CLEARANCE = 40
  const cardDims = () => {
    const el = mapRef.current
    const mapW = el?.clientWidth ?? 360
    const mapH = el?.clientHeight ?? 500
    /**
     * ⛔ THE TALL CARD IS USED ONLY WHERE IT FITS, WHICH IS NOT THE SAME AS "the map is over 360px".
     * The tall card is `w + 118` ≈ 418px. A phone's map view is 60dvh — about 400px on a common
     * handset — so the old `mapH < 360` test happily chose the TALL card for a map that cannot hold
     * it: centred, it clipped at both edges and swallowed the pin underneath (astra, opus, measured
     * on exactly those numbers). The rule is now the honest one — take the tall card when the map has
     * room for it AND the margins around it; otherwise take the compact horizontal card, which is
     * 96px and fits anywhere.
     * ⚠️ `PIN_CLEARANCE` is what keeps the tapped pin OUT from under its own card: the pan puts the pin
     * half a card below centre plus this much, so the map must be able to give back that space too.
     */
    const MIN_TALL_W = 150
    const tallWBase = Math.round(Math.min(300, mapW - 24))
    /**
     * ⛔ ON TOUCH THE TALL CARD SHRINKS TO FIT — IT DOES NOT FALL BACK TO THE 44px THUMBNAIL.
     * Owner, 2026-09-24: "mobile map view show full cards centered rather than small since its hard
     * to see apartment pictures". The old rule asked "does the 300px card fit?" and, if not, dropped
     * to the compact horizontal card whose image is a 44px thumb — on a photo marketplace, for an
     * apartment. Measured on a 390x844 iPhone against production: the map is 366x506, the tall card
     * needs 522, and it LOST BY 16 PIXELS. Every phone of that size got the thumbnail.
     *
     * ⚠️ THE CLEARANCE INVARIANT IS NOT RELAXED TO DO THIS — it is inverted into a size. The rule
     * below still says a centred card plus the pin panned clear of it must fit the map twice over
     * (see `recenterOnPin`); solving that for the WIDTH instead of testing one fixed width gives 284px
     * on the same phone, so the picture goes from 44px to 284px with the pin just as visible as the
     * rule always demanded. Shrinking was always the better answer than a different card.
     * ⚠️ DESKTOP IS UNTOUCHED. It anchors the card above the pin rather than centring it, needs none
     * of this clearance, and a reviewer already caught one attempt to apply the touch rule there.
     */
    /**
     * ⛔ TWO TIERS, BECAUSE 506px WAS THE BEST CASE AND A REAL PHONE IS SMALLER. `60dvh` is the
     * DYNAMIC viewport: a 390x844 iPhone in Safari with the toolbar showing reports ~659 CSS px, so
     * the map is ~395px and grows to ~449px only once the URL bar collapses — and it changes LIVE,
     * mid-session. The 366x506 in the note above was measured in headless Chromium, which has no
     * browser chrome; an external reviewer caught that the whole sizing rule had been tuned on it.
     * At 395px the full-clearance budget is 173px, under the floor, so a single-tier rule handed the
     * 44px thumbnail back to exactly the readers who complained.
     *
     * So: keep the pin clear when the map can afford it, and when it cannot, keep the PICTURE and
     * let the pin sit tight under the card — the owner asked for the photo, and the reader just
     * tapped that pin, so it is the one thing on screen they already know the position of. Compact
     * is the last resort, not the second.
     */
    const capAt = (clearance: number) => Math.round(mapH - 2 * (clearance + CARD_MARGIN) - 118)
    /**
     * ⛔ PREFER FULL CLEARANCE; RELAX ONLY WHEN IT WOULD BE TOO SMALL TO BOTHER. The first cut wrote
     * `max(capAt(PIN_CLEARANCE), min(capAt(4), tallWBase))`, which two reviewers independently proved
     * is dead code: `capAt(4) > capAt(PIN_CLEARANCE)` always, so the max can never pick the clearance
     * tier and the card was ALWAYS sized to the relaxed budget. On a 506px map that gave 300px where
     * the clearance budget is 284 — the pin ended up under its own card on a map roomy enough to
     * avoid it, which is the regression the old compact test existed to prevent. Worse, my own
     * simulation printed the 300 and I read past it.
     */
    const touchCap = capAt(PIN_CLEARANCE) >= MIN_TALL_W ? capAt(PIN_CLEARANCE) : capAt(4)
    const tallW = isHoverable() ? tallWBase : Math.round(Math.min(tallWBase, touchCap))
    const tallH = Math.round(tallW + 118) // square image (= w tall) + content block (~92) + travel row (~26); keep in sync with the card render so the flip + recenter math is right
    /**
     * ⚠️ THE SPACE A CENTRED CARD NEEDS IS TWO-SIDED, and the first cut counted it once. A card centred
     * at H/2 only has H/2 below it, and the pin has to fit in what is left: ch/2 + PIN_CLEARANCE + a
     * margin. So the map must be at least ch + 2·(PIN_CLEARANCE + CARD_MARGIN) — 522px, not 482px. At
     * 482 the clamp squeezed the gap to 20px and the card swallowed the top of the pin, which is the
     * very bug this rule exists to prevent (astra and opus, with the same arithmetic).
     * ⚠️ AND THE RULE IS TOUCH-ONLY. Desktop ANCHORS the card above the pin instead of centring it, so
     * it needs none of this clearance; applying it there dropped every 360–521px desktop map to the
     * compact card for no reason (opus).
     */
    /**
     * ⚠️ THE FLOOR, not the fit test. Below this the card is too small to be worth the space it takes
     * from the map, and the compact horizontal row — which at least puts the price, title and travel
     * time on one line — is the honest answer.
     * ⛔ AN EARLIER VERSION OF THIS NOTE CLAIMED A ~384px MAP LANDS HERE. It did under the
     * single-tier rule; with the relaxed-clearance tier above, 384px yields 234px and stays TALL
     * (a reviewer caught the comment describing behaviour the code no longer has). Worked through:
     * the floor is only reached under roughly 300px of map, which no phone in portrait produces.
     * It is a guard against a freak viewport, not a routine branch.
     */
    const compact = mapH < 360 || (!isHoverable() && tallW < MIN_TALL_W)
    // Compact is a horizontal card (thumb + title/price/travel + trust + Maps FAB) — it needs
    // real width so the "~19 min · 7.1 km from you" line sits on ONE row instead of wrapping.
    const w = compact ? Math.round(Math.min(320, mapW - 24)) : tallW
    const h = compact ? 96 : tallH
    return { w, h, compact }
  }
  const placeCardFor = (l: SerializedListingCard) => {
    const map = mapInstanceRef.current, el = mapRef.current
    if (!map || !el) return
    const { w: cw, h: ch } = cardDims()
    const { lat, lng } = coordsOf(l)
    const pt = map.latLngToContainerPoint([lat, lng])
    const W = el.clientWidth
    /**
     * ⛔ ON TOUCH THE CARD SITS AT THE MAP'S CENTRE, FULL STOP (owner, 2026-09-16: "when in map mode
     * click on product on map it doest center the card instead shows under annoying make it center the
     * product card to the map center").
     * WHY IT DRIFTED: the anchored placement below flips the card BELOW the pin whenever it will not fit
     * above (`pt.y > ch + 24`). On a phone the map is 60dvh — roughly 400px — while the tall card is
     * w + 118 ≈ 418px, so it never fits above, always flipped under the pin, and then ran off the bottom
     * edge. Recentring could not save it: the pan shift is clamped to 40% of the map height, which on a
     * short map is less than half the card.
     * So on touch the card is centred on the map and the MAP moves under it (see recenterOnPin), which is
     * also the Airbnb/Grab pattern. Desktop keeps the anchored popup: with a cursor the tie between pin
     * and card is the whole affordance, and there the map is tall enough for it to fit.
     */
    if (!isHoverable()) { setCardPos({ x: W / 2, y: el.clientHeight / 2, above: false, centered: true }); return }
    const x = Math.max(cw / 2 + 8, Math.min(W - cw / 2 - 8, pt.x))
    setCardPos({ x, y: pt.y, above: pt.y > ch + 24 })
  }
  // Pan the map so the tapped pin sits a bit BELOW centre — leaving room for the card
  // that pops above it, so the whole card lands centred on screen instead of clipped at
  // an edge (the mobile annoyance). The `move` listener re-runs placeCardFor mid-pan so
  // the card glides to its final spot.
  const recenterOnPin = (l: SerializedListingCard) => {
    const map = mapInstanceRef.current, el = mapRef.current
    if (!map || !el) return
    const L = (window as any).L
    const { lat, lng } = coordsOf(l)
    const z = map.getZoom()
    const pt = map.project([lat, lng], z)
    // Push the pin BELOW centre by ~half the card height so the card — which pops ABOVE the
    // pin — lands vertically CENTRED on the map instead of clipped at the top edge. Clamp so
    // the pin never pans off the bottom on a short map.
    const { h: ch } = cardDims()
    const H = el.clientHeight
    /**
     * TOUCH: the card is pinned to the map's centre, so the PIN is panned to sit just below it — the
     * listing you tapped stays visible, under its own card, instead of being covered by it. Clamped to
     * the map's bottom edge so a short map still shows the pin.
     * DESKTOP: unchanged — push the pin below centre by half the card, so the card that pops ABOVE it
     * lands centred.
     */
    // Panning to `pt.y - shift` puts that point at the map's centre, so the PIN lands `shift` px BELOW
    // centre. Touch wants it clear of the centred card (half a card + a margin); desktop wants just
    // enough room for the card that opens above it.
    const shift = isHoverable()
      ? Math.min(ch / 2 + 10, H * 0.4)
      // cardDims() guarantees the room on touch (it drops to the compact card when the tall one would
      // not fit), so this clamp is a floor against a freak viewport rather than the usual path.
      : Math.min(ch / 2 + PIN_CLEARANCE, H / 2 - CARD_MARGIN)
    map.panTo(map.unproject(L.point(pt.x, pt.y - shift), z), { animate: true, duration: 0.25 })
  }
  /**
   * ⛔ THE MAP'S HEIGHT CHANGES UNDER A LIVE CARD, AND NOTHING USED TO NOTICE. `60dvh` is the dynamic
   * viewport, so on iOS the map grows and shrinks by ~50px as the Safari toolbar retracts — and a
   * reviewer found there is no resize/ResizeObserver/visualViewport listener anywhere in this file.
   * Two things were therefore stale the moment the toolbar moved: `cardDims()` reads `clientHeight`
   * live but only ever runs on a render, and `cardPos.y` is FROZEN at `clientHeight / 2` when the pin
   * was tapped — so an open card silently drifts off-centre, and the tall/compact choice keeps
   * whatever the old height implied.
   * ⚠️ rAF-COALESCED, AND THE CARDS ARE RE-PLACED ONLY WHEN ONE IS OPEN. The toolbar transition fires a
   * burst of resizes; re-placing on each would make the card jitter through it, and re-rendering a map
   * with no card open buys nothing. (Leaflet's own re-measure runs every time — see inside.)
   */
  useEffect(() => {
    const el = mapRef.current
    if (!el || typeof ResizeObserver === 'undefined') return
    let frame = 0
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(frame)
      frame = requestAnimationFrame(() => {
        /**
         * ⛔ AND LEAFLET IS TOLD ITS NEW SIZE FIRST (E-MAP, 2026-09-29). Leaflet re-measures only on a
         * WINDOW resize, and the desktop split map now changes height with the header (it ends 1rem
         * above the fold, its top follows the chrome — listings-explorer.tsx, `--map-top`). Without
         * this the strip it gains is grey until the next pan, and pixel→latlng is off by the change.
         * `pan: false` keeps the top-left fixed, so the map grows or shrinks at its bottom edge, the
         * way the box does, instead of re-centring under the reader. Before the card placement below,
         * which reads the new size through latLngToContainerPoint.
         */
        const m = mapInstanceRef.current
        // debounceMoveend: invalidateSize fires `moveend` on every call, and this observer calls it on every frame the
        // box resizes (the chrome above the map moving) — each one re-sorted the whole side list through onMove. Leaflet
        // then fires ONE moveend 200ms after the last resize (Emil audit, tier 4).
        if (m) m.invalidateSize({ pan: false, debounceMoveend: true })
        const open = openCardObjRef.current
        if (open) placeCardForRef.current(open)
        // The building card has no placement helper of its own — the move handler re-places it
        // inline, so do exactly what that does rather than inventing a second code path.
        const b = buildingCardRef.current
        const map = mapInstanceRef.current
        const el2 = mapRef.current
        if (b && map && el2) { const placed = buildingCardPlacement(map.latLngToContainerPoint([b.lat, b.lng]), el2); setBuildingCardPos((cur) => ({ ...placed, ox: cur?.ox, oy: cur?.oy })) }
      })
    })
    ro.observe(el)
    return () => { cancelAnimationFrame(frame); ro.disconnect() }
     
  }, [ready])

  /**
   * ⚠️ THROUGH A REF, BECAUSE THE OBSERVER ABOVE OUTLIVES THE RENDER IT WAS CREATED IN (reviewer).
   * Its effect depends only on `ready`, so a direct call would freeze whichever `placeCardFor` existed
   * when the map finished loading — the same stale-closure class the observer exists to fix. This is
   * the pattern the file already uses for `closeBuildingCardRef`.
   */
  const placeCardForRef = useRef(placeCardFor)
  placeCardForRef.current = placeCardFor

  const onMoveRef = useRef(onMove)
  useEffect(() => { onMoveRef.current = onMove }, [onMove])

  // Both gates are FUNCTIONS, read live at event time — never snapshotted into the
  // marker closures. The markers effect only re-runs on a listings/filter redraw, so a
  // captured value would survive a window resize or a mouse being plugged in, leaving
  // the handlers on the wrong branch until something unrelated forced a rebuild.
  const isHoverable = () =>
    typeof window !== 'undefined' && window.matchMedia('(hover: hover) and (pointer: fine)').matches
  // ⚠️ The two-step is gated on LAYOUT, not on pointer type. What makes scrolling the
  // feed destructive is *where the feed is*: listings-explorer stacks it BELOW the map
  // under lg and puts it BESIDE the map at lg+. Below → a scroll drags the page off the
  // map the user is reading; beside → it costs nothing. Gating on `hover:hover` instead
  // got this wrong in both directions: a touchscreen laptop took the desktop branch on a
  // finger tap, and a narrow desktop window took it while the list sat below the map —
  // i.e. exactly the bug the two-step exists to prevent. (Caught by cross-family review.)
  const listIsBeside = () =>
    typeof window !== 'undefined' && window.matchMedia('(min-width: 1024px)').matches

  // Touch two-step (user decision 2026-07-14): where the feed is stacked below, a pin
  // tap only opens the card; the FIRST tap on that card scrolls the feed to it, the
  // second opens the listing.
  const peekedRef = useRef<string | null>(null)
  /** The open listing card's object, which may have come from outside the current feed page. */
  const openCardObjRef = useRef<SerializedListingCard | null>(null)

  const openCard = (l: SerializedListingCard, center = false, scroll = listIsBeside()) => {
    if (cardIdRef.current !== l.id) peekedRef.current = null
    cardIdRef.current = l.id; setCard(l)
    /**
     * ⛔ THE OPEN CARD'S OWN OBJECT, because it is not always in `listings` (reviewer). A unit
     * opened from the building strip was fetched by that card, so `listingsRef.current.find(...)`
     * in the move handler misses it entirely and silently skips re-placing — the card then froze at
     * one pixel while the map moved under it, which is precisely the bug just fixed for the
     * building card.
     */
    openCardObjRef.current = l
    if (center) recenterOnPin(l)
    placeCardFor(l); onHover?.(l.id)
    if (scroll) onPinOpen?.(l.id)
  }
  // Tap/click on the popup card itself.
  /**
   * The pin's card opens the listing, so it is a LINK (owner, 2026-11-07: right-click "Open link in new tab", Cmd/Ctrl
   * and middle click): a plain click goes through activateCard as before (on a stacked layout its first tap brings the
   * feed card into view); any other click is the browser's new tab or window.
   */
  const activateCard = (l: SerializedListingCard) => {
    // No feed to scroll to (the listing-detail location map passes no onPinOpen), or the
    // feed is a side column that's already visible → never swallow the first tap.
    // Nor with every place on the map (`points`): most cards are of listings the list has not loaded, so there is nothing to
    // scroll to, and a first tap that sometimes opens and sometimes scrolls is a tap nobody can learn.
    if (pointMode || !onPinOpen || listIsBeside() || peekedRef.current === l.id) { onOpenListing(l); return }
    peekedRef.current = l.id
    onPinOpen(l.id) // first tap: bring its card into view in the feed below
  }
  /**
   * ⛔ (HISTORY) THIS FUNCTION USED TO ANCHOR THE CARD TO THE PIN, AND EVERY LINE OF IT WAS CLAMPING.
   * Kept because it is the argument FOR centring rather than an account of what the code does — two
   * reviewers rightly flagged the previous version of this block as describing an above/below choice
   * and a height threshold that no longer exist, which is exactly how the stale `400` constant rotted.
   * What it used to say, and why none of it is needed now:
   *   · it positioned from the marker's own latlng, not the click point, so the card would not drift
   *     between taps — moot once the card does not follow the pin at all;
   *   · it clamped BOTH axes, after a version that clamped only `x` and let the card run off the
   *     bottom of a short map with its carousel and button unreachable;
   *   · it chose above/below by whichever side had more room, after a version that used a fixed
   *     400px threshold — unsatisfiable on a shorter container, so the card could only ever be
   *     placed downward, i.e. always off the edge.
   * A centred card has no edge to hang off, so all of that machinery went with the anchoring.
   * ⚠️ WIDTH IS STILL BOUNDED, just not here: the card is rendered with
   * `width={Math.min(360, mapW - 24)}`, so it cannot outgrow a narrow map. Reviewers read the
   * deletion of this function's local `w` as removing horizontal containment; it never owned it.
   */
  const buildingCardPlacement = (_pt: { x: number; y: number }, el: HTMLElement) => {
    /**
     * ⛔ ALWAYS CENTRED ON THE MAP, NEVER ANCHORED TO THE PILL — owner, 2026-09-24: "center card to
     * map not the building pill". This is the same call already made for the listing card on touch
     * (2026-09-16, "center the product card to the map center"), now extended to the building card
     * on every input: a tower's card is a panel about a place, not a speech bubble pointing at a
     * dot, and anchoring it made its position jump around the viewport as the reader moved between
     * pins that happen to sit high or low.
     *
     * ⚠️ THIS DELETES A LOT OF CLAMPING, AND THAT IS THE POINT RATHER THAN A LOSS. The old branch
     * chose above/below by whichever side had more room and then pulled the card back inside the
     * container on both axes — machinery that existed ONLY to stop an anchored card hanging off an
     * edge (its history: the first version put the top edge off-screen for any pin in the upper
     * half, and a later one picked the side by a fixed threshold and clamped the card back over its
     * own pin). A centred card cannot hang off an edge, so none of it has anything left to do.
     * The height cap on the card itself is what keeps it inside a short map; see its `maxHeight`.
     * ⚠️ `_pt` IS KEPT so the callers — open, and the map-move re-place — do not change shape, and
     * so the pin's projected point is still the thing that decides the card is OFF the map and
     * should close (that check lives in the move handler, not here).
     */
    return { x: el.clientWidth / 2, y: el.clientHeight / 2, above: false, centered: true }
  }

  const openBuildingCard = (b: PlaceCard) => {
    const map = mapInstanceRef.current, el = mapRef.current
    setBuildingCard(b)
    if (!map || !el) return
    const pt = map.latLngToContainerPoint([b.lat, b.lng])
    /**
     * ⛔ CLAMPED INSIDE THE MAP, BOTH AXES. The first version placed the card above the pin whenever
     * `y > 260` and left x alone, which put its top edge off the top of the map for any pin in the
     * upper half — the header and hero were simply cut off. The card is ~360 wide and ~400 tall, so
     * it goes ABOVE only when that much room genuinely exists above the pin, and its centre is
     * pulled back inside the container so a pin near either edge cannot push it out of view.
     */
    // `ox`/`oy`: the TAPPED pin's offset from the card's centre — its transform-origin, so the
    // centred card grows out of the pin that was tapped. Taken ONCE, here: the tap also flies the map
    // to the tower, and the re-placements on every move (below, and the resize observer) keep this
    // value rather than tracking the pin, or the origin would slide under the entrance zoom.
    const placed = buildingCardPlacement(pt, el)
    setBuildingCardPos({ ...placed, ox: pt.x - placed.x, oy: pt.y - placed.y })
  }
  /** The building whose card is open, for the map handlers captured once at init. */
  /** The rendered building card, so its placement clamps against the height it actually has. */
  const buildingCardElRef = useRef<HTMLDivElement | null>(null)
  const buildingCardRef = useRef<PlaceCard | null>(null)
  buildingCardRef.current = buildingCard
  const openBuildingCardRef = useRef(openBuildingCard)
  openBuildingCardRef.current = openBuildingCard
  const closeBuildingCardRef = useRef<() => void>(() => {})
  /** With a zoom: only when it is further out than the row was opened for. */
  const closeRowRef = useRef<(zoom?: number) => void>(() => {})
  // ⚠️ DROP THE MEASURED ELEMENT TOO (reviewer): keeping it meant a 2-unit tower opened straight
  // after an 11-unit one was placed against the tall one's stale height.
  const closeBuildingCard = () => { buildingCardElRef.current = null; setBuildingCard(null); setBuildingCardPos(null) }
  closeBuildingCardRef.current = closeBuildingCard
  /**
   * Is a card open RIGHT NOW? Read by the district pick layer to tell "choose this area" from
   * "dismiss the card I just opened" — see the click handler there for why that matters. A ref,
   * not state: the layer's handlers are built once per shape set and would close over a stale value.
   */
  /** The building card is only ever opened by a deliberate click, so it always pins. */
  const buildingCardOpenRef = useRef(false)
  buildingCardOpenRef.current = buildingCard !== null
  /**
   * ⛔ WAS THE OPEN CARD PINNED BY A CLICK, OR IS IT JUST A HOVER PEEK? On desktop this map opens
   * the listing card on `mouseover` (see the marker handlers), so "a card is open" is the NORMAL
   * state whenever the cursor has passed a pin — and blocking district clicks on that alone meant a
   * reader whose cursor had just brushed a marker clicked a district and got nothing, silently.
   * A reviewer caught that the guard was right for click-to-dismiss and wrong for hover. Only a
   * card the reader deliberately opened makes the next click a dismissal.
   */
  const cardPinnedRef = useRef(false)

  const closeCard = () => { wantRef.current = ''; cardIdRef.current = null; peekedRef.current = null; openCardObjRef.current = null; cardPinnedRef.current = false; setCard(null); setCardPos(null); onHover?.(null) }
  // Desktop hover UX: keep the card open while the cursor is over the marker OR the
  // card, and close it gracefully a beat after the cursor leaves both — so it never
  // persists over the cards behind it (and the small grace period lets the cursor
  // travel from the pin onto the card without it vanishing).
  const closeTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const cancelClose = () => { if (closeTimer.current) { clearTimeout(closeTimer.current); closeTimer.current = null } }
  const scheduleClose = () => { cancelClose(); closeTimer.current = setTimeout(() => closeCard(), 220) }
  useEffect(() => () => cancelClose(), [])

  useEffect(() => {
    let cancelled = false
    loadLeaflet(
      () => { if (!cancelled) setReady(true) },
      () => { if (!cancelled) setLoadError(true) },
    )
    return () => { cancelled = true } // don't setReady after unmount (stale script 'load')
  }, [loadTry])

  // Init map once Leaflet is ready.
  useEffect(() => {
    if (!ready || !mapRef.current || mapInstanceRef.current) return
    const L = (window as any).L
    // Leaflet's own attribution control stays OFF — the credit is rendered by <MapCredit> below
    // so it can conform to the design language. Turning this on would double the credit.
    const map = L.map(mapRef.current, { zoomControl: true, attributionControl: false, scrollWheelZoom: true })
      .setView([10.7769, 106.7009], 12)
    // Keep +/- in the bottom-right — the info card pops centred ABOVE a tapped pin (upper
    // half of the map), so a top-left control would sit under it. Bottom corner stays clear.
    // …and at the top beside a list (a computer): its map runs past the fold on the first screen, and the buttons with it.
    map.zoomControl.setPosition(listIsBeside() ? 'topright' : 'bottomright')
    map.on('moveend', () => { const c = map.getCenter(); onMoveRef.current?.({ lat: c.lat, lng: c.lng }) })
    /**
     * ⚠️ ZOOM IS STATE SO THE PINS CAN RE-LABEL, and it is deliberately COARSE — only whether we
     * are at or above LABEL_ZOOM, never the number itself. Storing the raw zoom would re-run the
     * restyle effect on every one of the ~18 zoom levels; storing the boolean means it runs twice,
     * at the crossing, which is the only place the label actually changes.
     */
    map.on('zoomend', () => setLabelled(map.getZoom() >= LABEL_ZOOM))
    map.on('moveend', () => drawRef.current())
    // Dragged away: the row spoke of the area that was tapped.
    map.on('dragend', () => { setMoved(true); closeRowRef.current() })
    map.on('zoomend', () => { closeRowRef.current(map.getZoom()); if (userTouchedRef.current) setMoved(true) })
    setLabelled(map.getZoom() >= LABEL_ZOOM)
    queueMicrotask(() => { const c = map.getCenter(); onMoveRef.current?.({ lat: c.lat, lng: c.lng }) })
    // Tile weight: retina (@2x) tiles are ~4× the bytes and TIME OUT on slow mobile networks
    // (the cartocdn ERR_TIMED_OUT spam). Drop to 1× when the connection is slow or Save-Data
    // is on; keep crisp @2x on fast / unknown connections.
    const conn = (navigator as Navigator & { connection?: { effectiveType?: string; saveData?: boolean } }).connection
    const lightTiles = !!conn && (conn.saveData === true || (!!conn.effectiveType && conn.effectiveType !== '4g'))
    const retina = !lightTiles && L.Browser.retina ? '@2x' : ''
    retinaRef.current = retina
    tileLayerRef.current = L.tileLayer(basemapTileUrl(retina as '@2x' | '', tileStyleRef.current), {
      maxZoom: 19,
      keepBuffer: 1,        // hold fewer off-screen tiles → fewer requests on slow links
      updateWhenIdle: true, // defer tile fetches until a pan/zoom settles
    }).addTo(map)
    // ⚠️ Leaflet draws each tile as <img alt="" role="presentation">: right for a screen reader, but an image without alt to a
    // crawler (Seobility crawl 10: 13 listing pages, the map under the description). The pane is hidden from screen readers,
    // so nothing is read twice, and each tile carries the map's name (and loses role="presentation", which an image with an alt may
    // not carry; the hidden pane already keeps it from screen readers).
    map.getPane('tilePane')?.setAttribute('aria-hidden', 'true')
    tileLayerRef.current.on('tileloadstart', (e: { tile: HTMLImageElement }) => {
      e.tile.alt = tileAltRef.current
      e.tile.removeAttribute('role')
    })
    map.on('click', () => { closeCard(); closeBuildingCardRef.current(); closeRowRef.current() }) // tap the map background → close both cards
    // Keep the card glued to its pin while the map pans/zooms.
    map.on('move zoom', () => {
      const id = cardIdRef.current
      if (id) {
        const l = listingsRef.current.find((x) => x.id === id) ?? (openCardObjRef.current?.id === id ? openCardObjRef.current : undefined)
        if (l) placeCardFor(l)
      }
      /**
       * ⛔ THE BUILDING CARD FOLLOWS THE MAP TOO — both reviewers caught that it did not. Its
       * position was projected once at tap time and never again, so panning one screen left the
       * card floating over empty tiles, anchored to a pixel coordinate that no longer meant
       * anything. This is the very handler the listing card has for that reason; the building card
       * simply was not in it.
       */
      const b = buildingCardRef.current
      const el2 = mapRef.current
      if (b && el2) {
        const p2 = map.latLngToContainerPoint([b.lat, b.lng])
        /**
         * ⛔ OFF THE MAP MEANS CLOSED, NOT CLAMPED TO THE EDGE (reviewers). The placement function
         * pulls the card inside the container on both axes, which is right while the pin is
         * visible and wrong the moment it is not: panning two screens away left the card pasted to
         * the edge, still describing a tower nobody could see. A bounds check on the PIN is the
         * thing; the clamp only ever keeps a visible pin's card from overhanging.
         */
        if (p2.x < -40 || p2.y < -40 || p2.x > el2.clientWidth + 40 || p2.y > el2.clientHeight + 40) {
          closeBuildingCardRef.current()
        } else {
          const placed = buildingCardPlacement(p2, el2)
          setBuildingCardPos((cur) => ({ ...placed, ox: cur?.ox, oy: cur?.oy }))
        }
      }
    })
    mapInstanceRef.current = map
    // The reader's own hand on the map (a press, a wheel, a key) since the last fit: a late ward answer then never refits.
    const touchEl = mapRef.current
    const touched = () => { userTouchedRef.current = true }
    touchEl?.addEventListener('pointerdown', touched)
    touchEl?.addEventListener('wheel', touched, { passive: true })
    touchEl?.addEventListener('keydown', touched)
    const sizer = setTimeout(() => map.invalidateSize(), 80)
    // Destroy the map + its global listeners on unmount (e.g. toggling away from
    // map view) — otherwise each toggle leaks a Leaflet instance + DOM listeners.
    return () => {
      clearTimeout(sizer)
      touchEl?.removeEventListener('pointerdown', touched)
      touchEl?.removeEventListener('wheel', touched)
      touchEl?.removeEventListener('keydown', touched)
      // Halt any in-flight pan/zoom/fly animation BEFORE removing the map: an animation
      // frame that runs after remove() reads getPosition(_mapPane) on a deleted pane →
      // "Cannot read properties of undefined (reading '_leaflet_pos')". stop() cancels it.
      map.stop()
      map.off()
      map.remove()
      mapInstanceRef.current = null
      tileLayerRef.current = null
      approxLayerRef.current = null
      placeMarkersRef.current.clear()
      clustersRef.current = null
      placeFitRef.current = null
      markersRef.current.clear()
      // The html cache is keyed by marker id and those ids are reused across redraws, so it must
      // be dropped with the markers — otherwise a rebuilt pin matches a stale entry and skips its
      // first paint, leaving the previous listing's price on a marker that is now someone else's.
      markerHtmlRef.current.clear()
      areaShapeRef.current = null // removed with the map; drop the stale ref
    }
  }, [ready])

  /**
   * ⚠️ LEAFLET'S ZOOM BUTTONS CARRY ENGLISH `title` / `aria-label` ("Zoom in" / "Zoom out") in every
   * language. The control is built once with the map, so the names are written onto its anchors here
   * whenever the translation changes — including when a machine translation lands after first paint.
   */
  const zoomInLabel = tr('Zoom in', 'Phóng to')
  const zoomOutLabel = tr('Zoom out', 'Thu nhỏ')
  useEffect(() => {
    const el = mapRef.current
    if (!ready || !el) return
    for (const [sel, label] of [['.leaflet-control-zoom-in', zoomInLabel], ['.leaflet-control-zoom-out', zoomOutLabel]] as const) {
      const a = el.querySelector(sel)
      if (a) { a.setAttribute('title', label); a.setAttribute('aria-label', label) }
    }
  }, [ready, zoomInLabel, zoomOutLabel])


  /** The reader moved the map themselves: the area on screen is now worth searching (`onSearchArea`). */
  const [moved, setMoved] = useState(false)
  const namedArea = (activeDistrict !== 'all' && !!activeDistrict) || !!areaKey?.split('|').slice(0, 2).some(Boolean)
  const drawRef = useRef<() => void>(() => {})
  /** The places' markers, by what they stand for: the ones that stay are never touched, so a pan does not flicker. */
  const placeMarkersRef = useRef<Map<string, { marker: any; html: string }>>(new Map())
  const placeActionsRef = useRef<Map<string, { click: () => void; over?: () => void; tab?: () => void }>>(new Map())
  const clustersRef = useRef<{ zoom: number; items: MapItem[]; clusters: (Cluster<MapItem> & { beside?: boolean })[] } | null>(null)
  /** The place whose card is open (its pin stays blue). */
  const [picked, setPicked] = useState<string | null>(null)
  /** The tapped group's places while its row of cards is open (map-row.tsx), busiest first. */
  const [row, setRow] = useState<string[] | null>(null)
  /** How far the open row is lifted off the map's bottom (the part under the fold), and the zoom it was opened for. */
  const rowAtRef = useRef({ up: 0, zoom: 0 })
  /** The area this map asked for itself: the view is already on it, so it is not fitted again. */
  const ownAreaRef = useRef('')
  const searchHereRef = useRef<() => void>(() => {})
  const items = useMemo<MapItem[] | null>(
    () => points ? [...points.map((point) => ({ lat: point.lat, lng: point.lng, n: point.n, point })), ...(buildings ?? []).map((building) => ({ lat: building.lat, lng: building.lng, n: building.count, building }))] : null,
    [points, buildings],
  )
  // What a place's cards were asked under: other filters are another question.
  const cardsRef = useRef<Map<string, Promise<SerializedListingCard[]>>>(new Map())
  const placeUrl = (at: string[]) => `/api/listings/map?${feedParams ?? ''}${at.slice(0, MAX_AT).map((a) => `&at=${encodeURIComponent(a)}`).join('')}`
  /**
   * What a tapped group holds, for the row: its places, and its buildings (`b:<key>` — a tower's homes have no place of their own,
   * and a row without them showed five homes under a count of 520). In turn, so neither kind takes the whole row; one answer
   * that fails costs its own cards only.
   */
  const askRow = async (keys: string[]) => {
    const at = keys.filter((k) => !k.startsWith('b:'))
    const asks = [...(at.length ? [askPlace(at)] : []), ...keys.filter((k) => k.startsWith('b:')).slice(0, ROW_TOWERS).map(async (k) => {
      const qs = new URLSearchParams(feedParams ?? '')
      qs.set('building', k.slice(2)); qs.set('limit', String(ROW_CARDS))
      const r = await fetch(`/api/listings?${qs}`)
      if (!r.ok) throw new Error(String(r.status))
      return ((await r.json()) as { listings?: SerializedListingCard[] }).listings ?? []
    })]
    const got = await Promise.allSettled(asks)
    const lists = got.flatMap((g) => (g.status === 'fulfilled' ? [g.value] : []))
    if (!lists.length) throw new Error('row')
    return inTurn(lists, ROW_CARDS)
  }
  const askPlace = (at: string[]) => {
    const url = placeUrl(at)
    let p = cardsRef.current.get(url)
    if (!p) {
      p = fetch(url).then((r) => (r.ok ? r.json() : Promise.reject(new Error(String(r.status))))).then((d: { listings?: SerializedListingCard[] }) => d.listings ?? [])
      p.catch(() => cardsRef.current.delete(url)) // a failed answer is asked again
      cardsRef.current.set(url, p)
    }
    return p
  }
  const wantRef = useRef('')
  const openPoint = async (p: MapPoint, pinned: boolean) => {
    wantRef.current = p.at
    // Pinned from the click, not from the answer: a cursor that moves off while it loads must not call it off.
    if (pinned) { setPicked(p.at); cardPinnedRef.current = true; setRow(null) }
    const l = listingsRef.current.find((x) => x.id === p.id) ?? (await askPlace([p.at]).catch(() => []))[0]
    // The reader has moved on to another pin, or away, while it loaded.
    if (wantRef.current !== p.at || !mapInstanceRef.current) return
    // A hover's answer never takes over the card the click asked for.
    if (!pinned && cardPinnedRef.current) return
    if (!l) {
      if (pinned) cardPinnedRef.current = false
      // Offline, or sold since the map was read: a tap is never answered with nothing — the listing's own page says which.
      cardsRef.current.delete(placeUrl([p.at]))
      if (pinned && p.id) window.location.href = `/listings/${p.id}`
      return
    }
    placedRef.current.set(l.id, { lat: p.lat, lng: p.lng })
    if (pinned) closeBuildingCardRef.current()
    cardPinnedRef.current = pinned
    setPicked(p.at)
    openCard(l, pinned)
  }
  const openPlace = (at: MapPoint[]) => {
    wantRef.current = ''
    closeCard(); setRow(null)
    // Salaries stand apart from prices, unless it is all jobs.
    const priced = at.every((p) => p.job) ? at : at.filter((p) => !p.job)
    const low = priced.reduce<number | null>((m, p) => (p.min !== null && !p.cur ? Math.min(m ?? p.min, p.min) : m), null)
    const high = priced.reduce<number | null>((m, p) => (p.max !== null ? Math.max(m ?? p.max, p.max) : m), null)
    setPicked(at[0].at)
    openBuildingCard({
      key: `at:${at.map((p) => p.at).join(';')}`, name: '', hero: null, lat: at[0].lat, lng: at[0].lng, district: null,
      count: at.reduce((n, p) => n + p.n, 0), minPrice: low, maxPrice: high, glyph: at.every((p) => p.glyph === at[0].glyph) ? at[0].glyph : 'other',
      at: at.map((p) => p.at), approx: at.some((p) => p.approx),
    })
  }
  const countFmt = new Intl.NumberFormat(uiLang === 'vi' ? 'vi-VN' : 'en-US')
  const listingsWord = tr('listings', 'tin đăng')
  const fromTpl = tr('from {price}', 'từ {price}')
  const fromDayTpl = tr('from {price}/day', 'từ {price}/ngày')
  /** A count's second line: who is hiring, else what the group starts at. */
  const underHtml = (its: readonly MapItem[]): string => {
    const places = its.flatMap((i) => i.point ?? [])
    const logos = [...new Set([...places].sort((a, b) => b.n - a.n).flatMap((p) => p.logos ?? []))].slice(0, 2) // three ran into the next count
    // Where jobs are most of what is here: one job among 500 homes does not name the area.
    const jobs = places.reduce((n, p) => n + (p.job || p.logos ? p.n : 0), 0)
    if (logos.length && jobs * 2 >= its.reduce((n, i) => n + i.n, 0)) return logosHtml(logos)
    if (its.reduce((n, i) => n + i.n, 0) < PRICED_FROM) return ''
    const low = startsAt(places, its.flatMap((i) => i.building?.minPrice ?? []))
    if (!low) return ''
    const price = pinLabel({ price: low, currency: '₫', listingType: 'rent' } as SerializedListingCard, locale, displayCurrency, displayRate)
    // No "/mo" on every label: the price buttons above the map ("Under 5M") leave it out too.
    // A day's rent says so: 120K beside homes by the month is another kind of number.
    return escapeHtml(places.length && its.every((i) => !i.building) && places.every((p) => p.per === 'rent/day') ? fillTemplate(fromDayTpl, 'from {price}/day', { price }) : fillTemplate(fromTpl, 'from {price}', { price }))
  }
  closeRowRef.current = (zoom) => { if (zoom === undefined || zoom < rowAtRef.current.zoom) setRow(null) }
  drawRef.current = () => {
    const map = mapInstanceRef.current
    if (!pointMode || !map || !items) {
      // The places could not be read: the loaded rows' pins take over, and the last answer's bubbles go.
      if (!pointMode && placeMarkersRef.current.size) {
        for (const { marker } of placeMarkersRef.current.values()) { try { map?.removeLayer(marker) } catch { /* map gone */ } }
        placeMarkersRef.current.clear(); placeActionsRef.current.clear()
      }
      return
    }
    const L = (window as any).L
    const zoom = map.getZoom()
    if (clustersRef.current?.zoom !== zoom || clustersRef.current?.items !== items) {
      const project = (p: MapItem) => map.project([p.lat, p.lng], zoom)
      if (zoom < APART_ZOOM) clustersRef.current = { zoom, items, clusters: clusterPoints(items, project, CLUSTER_PX) }
      else {
        const towers = clusterPoints(items.filter((i) => i.building), project, 1)
        const taken = towers.map((t) => project(t.items[0]))
        const rest: (Cluster<MapItem> & { beside?: boolean })[] = clusterPoints(items.filter((i) => i.point), project, CLUSTER_PX / 2)
        for (const c of rest) { const at = project(c.items[0]); c.beside = taken.some((t) => Math.abs(t.x - at.x) < 60 && Math.abs(t.y - at.y) < 26) }
        clustersRef.current = { zoom, items, clusters: [...towers, ...rest] }
      }
    }
    const sel = selectedId ? listingsRef.current.find((l) => l.id === selectedId) : undefined
    const selPlace = sel && !sel.buildingKey ? rowPlace({ lat: sel.lat ?? null, lng: sel.lng ?? null, city: sel.city ?? null, district: sel.district ?? null }, wardAreas) : null
    const selAt = selPlace ? pointAt(selPlace.lat, selPlace.lng, selPlace.approx) : null
    const openAt = card || buildingCard ? picked : null
    const isActive = (i: MapItem) => i.building
      ? i.building.key === selectedBuilding || (!!sel?.buildingKey && i.building.key === sel.buildingKey)
      : !!i.point && (i.point.at === openAt || i.point.at === selAt)
    const view = map.getBounds().pad(0.25)
    const size = map.getSize(), beside = listIsBeside()
    const groups = clustersRef.current!.clusters.filter((c) => c.items.length > 1 && map.getBounds().contains([c.lat, c.lng])).map((c) => c.n).sort((a, b) => b - a)
    const strongFrom = groups.length > 3 ? groups[Math.floor(groups.length / 5)] : Infinity
    /**
     * A group's label stands at the middle of many places, so a few pixels inward cost it nothing, and at the map's edge or under the
     * zoom buttons it was cut in half ("fror", lap 6). Only a group: one listing's or one tower's pin never leaves its place.
     */
    const inward = (c: { lat: number; lng: number }): string => {
      const p = map.latLngToContainerPoint([c.lat, c.lng])
      if (p.x < -45 || p.y < -30 || p.x > size.x + 45 || p.y > size.y + 30) return ''
      const right = beside && p.y < 160 ? 92 : 40
      const dx = Math.round(Math.max(40, Math.min(size.x - right, p.x)) - p.x), dy = Math.round(Math.max(24, Math.min(size.y - 24, p.y)) - p.y)
      if (!dx && !dy) return ''
      // Straight inward, else a line up, down or further in: never onto a neighbour.
      const others = clustersRef.current!.clusters.filter((o) => o.lat !== c.lat || o.lng !== c.lng).map((o) => map.latLngToContainerPoint([o.lat, o.lng]))
      const to = [[dx, dy], [dx, dy + 40], [dx, dy - 40], [dx + Math.sign(dx) * 64, dy]].find(([x, y]) =>
        p.y + y >= 24 && p.y + y <= size.y - 24 && others.every((q) => Math.abs(q.x - p.x - x) >= 60 || Math.abs(q.y - p.y - y) >= 38))
      return to ? `left:${to[0]}px;top:${to[1]}px;` : ''
    }
    // Under an open row of cards nothing is drawn: counts cut in half by its edges read as a fault, and no finger could reach them.
    const rowEdge = size.y - rowAtRef.current.up - ROW_ROOM + 24
    const rowTop = row && !card && !buildingCard && rowEdge > 120 ? rowEdge : Infinity
    const seen = new Set<string>()
    placeActionsRef.current.clear()
    for (const c of clustersRef.current!.clusters) {
      if (!view.contains([c.lat, c.lng]) || map.latLngToContainerPoint([c.lat, c.lng]).y > rowTop) continue
      const one = c.items.length === 1 ? c.items[0] : null
      const key = one?.building ? `b:${one.building.key}` : one?.point ? `p:${one.point.at}` : `c:${zoom}:${c.lat},${c.lng}`
      seen.add(key)
      const active = c.items.some(isActive)
      let html: string, title: string, act: { click: () => void; over?: () => void; tab?: () => void }
      if (one?.building) {
        const b = one.building
        html = buildingPinHtml(b.name, b.count, active, b.glyph ?? 'other', zoom >= LABEL_ZOOM)
        title = `${b.name} — ${b.count} ${tr('available', 'căn còn trống')}`
        // As the building pins always did: the tower's card and its list together; the open tower's pin closes both.
        act = { click: () => {
          closeCard(); setPicked(null); setRow(null)
          if (buildingCardRef.current?.key === b.key) { onSelectBuildingRef.current?.(null); closeBuildingCardRef.current() }
          else { onSelectBuildingRef.current?.(b.key); openBuildingCardRef.current(b) }
        } }
      } else if (one?.point) {
        const p = one.point
        const label = pinLabel({ price: p.min ?? 0, currency: p.cur ?? '₫', listingType: p.job ? 'job' : 'sell' } as SerializedListingCard, locale, displayCurrency, displayRate, { free: zeroFree, job: zeroJob })
        if (p.id) {
          const id = p.id
          html = pinHtml(label, active, p.glyph)
          title = `${glyphName[p.glyph]} — ${label}`
          act = {
            click: () => { if (!isHoverable() && cardIdRef.current === id && openCardObjRef.current) onOpenListing(openCardObjRef.current); else void openPoint(p, true) },
            over: () => {
              if (cardPinnedRef.current || buildingCardRef.current) return
              // A cursor crossing the map is not asking: only a pin it rests on loads its card.
              wantRef.current = p.at
              setTimeout(() => { if (wantRef.current === p.at && !cardPinnedRef.current && !buildingCardRef.current) void openPoint(p, false) }, 120)
            },
            tab: () => window.open(`/listings/${id}`, '_blank', 'noopener'),
          }
        } else {
          // Several listings on one point: what they start at, and how many.
          html = p.min === null || p.approx ? clusterHtml(p.n, countFmt.format(p.n), active, underHtml([one])) : buildingPinHtml(`${label}+`, p.n, active, p.glyph, true)
          title = `${countFmt.format(p.n)} ${listingsWord}`
          act = { click: () => openPlace([p]) }
        }
      } else {
        html = clusterHtml(c.n, countFmt.format(c.n), active, underHtml(c.items), c.n >= strongFrom)
        const shift = inward(c)
        if (shift) html = `<div style="position:absolute;${shift}">${html}</div>`
        title = `${countFmt.format(c.n)} ${listingsWord}`
        act = { click: () => {
          const box = L.latLngBounds(c.items.map((i) => [i.lat, i.lng]))
          // The group lands in the part of the map that can be seen: above the fold, and above the row it opens.
          const under = Math.min(map.getSize().y / 2, underFold(map) + (beside ? 0 : ROW_ROOM))
          // Not past a street or two: deeper, the group is one address and its card says more than a rooftop.
          const to = Math.min(map.getBoundsZoom(box, false, L.point(56, 56)), 16)
          const places = c.items.flatMap((i) => i.point ?? [])
          closeCard(); closeBuildingCardRef.current()
          // A tower opens its own card, so a group with one in it is zoomed apart, never listed without the tower's units.
          const towers = places.length < c.items.length
          if (to > zoom || (towers && zoom < 19)) {
            userTouchedRef.current = true
            // The tap is the question "what is here?": the list and its count answer it as the map arrives.
            // Not while the reader has picked a district, a city or "near me": a closer look must not undo their filter.
            if (!namedArea && !(nearby && !nearby.wideKm)) map.once('moveend', () => searchHereRef.current())
            // Whole in the part that can be seen where a closer look allows it, else one step closer.
            const z = Math.max(Math.min(to, map.getBoundsZoom(box, false, L.point(56, 56 + under))), zoom + 1)
            // Beside a list the list answers; under it, a row of cards does at once (owner, 2026-12-26).
            rowAtRef.current = { up: underFold(map), zoom: z }
            const keys = [...c.items].sort((a, b) => b.n - a.n).slice(0, MAX_AT).flatMap((i) => (i.building ? `b:${i.building.key}` : i.point?.at ?? []))
            setRow(beside || !keys.length ? null : keys)
            map.setView(map.unproject(map.project(box.getCenter(), z).add([0, under / 2]), z), z)
          }
          else if (places.length) openPlace(places)
        } }
      }
      if (c.beside) html = `<div style="position:absolute;top:30px;">${html}</div>`
      placeActionsRef.current.set(key, act)
      const had = placeMarkersRef.current.get(key)
      if (!had) {
        const marker = L.marker([c.lat, c.lng], { icon: L.divIcon({ html, className: 'eno-pin', iconSize: [0, 0] }), riseOnHover: true, title }).addTo(map)
        // The handlers read the latest action by key, so a redraw never has to rebuild the pin under a finger.
        marker.on('click', (e: { originalEvent?: MouseEvent }) => {
          const a = placeActionsRef.current.get(key)
          if (e.originalEvent && isModifiedClick(e.originalEvent) && a?.tab) a.tab(); else a?.click()
        })
        marker.on('mouseover', () => { if (isHoverable()) { cancelClose(); placeActionsRef.current.get(key)?.over?.() } })
        marker.on('mouseout', () => { if (isHoverable() && placeActionsRef.current.get(key)?.over && !cardPinnedRef.current) { wantRef.current = ''; scheduleClose() } })
        marker.getElement()?.addEventListener('auxclick', (e: MouseEvent) => { const a = placeActionsRef.current.get(key); if (e.button === 1 && a?.tab) { e.preventDefault(); a.tab() } })
        placeMarkersRef.current.set(key, { marker, html })
        if (active) marker.setZIndexOffset(1000)
      } else {
        if (had.html !== html) { had.marker.setIcon(L.divIcon({ html, className: 'eno-pin', iconSize: [0, 0] })); had.html = html }
        had.marker.options.title = title
        const el = had.marker.getElement()
        if (el && el.getAttribute('title') !== title) el.setAttribute('title', title)
        had.marker.setZIndexOffset(active ? 1000 : 0)
      }
    }
    placeMarkersRef.current.forEach(({ marker }, key) => { if (!seen.has(key)) { map.removeLayer(marker); placeMarkersRef.current.delete(key) } })
  }
  useEffect(() => { if (ready) drawRef.current() }, [ready, pointMode, items, selectedId, selectedBuilding, picked, card, buildingCard, locale, displayCurrency, displayRate, zeroFree, zeroJob, glyphNamesKey, listingsWord, fromTpl, fromDayTpl, row])
  const rowShown = ready && !!row && !card && !buildingCard
  // New filters: a card of the old answer closes with it, and the view goes to where the new one is.
  const placeFilters = (feedParams ?? '').replace(/(^|&)sort=[^&]*/, '')
  const filtersRef = useRef(placeFilters)
  useEffect(() => {
    if (!pointMode || filtersRef.current === placeFilters) return
    filtersRef.current = placeFilters
    placedRef.current.clear(); cardsRef.current.clear(); wantRef.current = ''
    closeCard(); setRow(null); if (buildingCardRef.current?.at) closeBuildingCard()
  }, [placeFilters, pointMode])
  const placeFitRef = useRef<string | null>(null)
  const placeFitNearRef = useRef('')
  useEffect(() => {
    const map = mapInstanceRef.current
    const nearKey = nearby ? `${nearby.lat},${nearby.lng},${nearby.radiusKm}` : ''
    if (!ready || !map || !items || (placeFitRef.current === placeFilters && placeFitNearRef.current === nearKey)) return
    placeFitNearRef.current = nearKey
    const first = placeFitRef.current === null
    placeFitRef.current = placeFilters
    // A view somebody asked for stands: the listing or the tower being shown, or the area this map just searched.
    if ((first && focusId) || selectedBuilding) return
    if (nearby) {
      placeFitNearRef.current = nearKey
      if (ownAreaRef.current === `${nearby.lat},${nearby.lng},${nearby.radiusKm}`) return
      ownAreaRef.current = ''
      setMoved(false)
      const b = radiusBoundingBox(nearby)
      // An area searched on the map is as wide as that map was.
      const w = nearby.wideKm ? radiusBoundingBox({ ...nearby, radiusKm: nearby.wideKm }) : b
      userTouchedRef.current = false
      map.fitBounds([[b.minLat, w.minLng], [b.maxLat, w.maxLng]], { padding: nearby.wideKm ? [0, 0] : [30, 30] })
      return
    }
    // The view goes elsewhere: coming back to that area (Forward) has to bring the map back too.
    ownAreaRef.current = ''
    setMoved(false)
    const named = namedArea
    const sure = items.filter((i) => !i.point?.approx)
    const box = named ? (() => { const of = sure.length ? sure : items; return of.length ? of.map((i) => [i.lat, i.lng]) : null })() : denseBounds(items)
    if (!box) return
    userTouchedRef.current = false
    // Where only a city or a district is known, the streets around its centre say nothing: stay out where the area reads.
    // The part of the map under the fold or the phone's bottom bar is not where a pin may land on opening.
    // A phone's map opens with its row of cards (lap 6, 26 Dec 2026): homes with their prices on the first screen, not counts alone.
    // Not on a map too low for both (a phone held sideways): there the counts are the first screen.
    const opens = first && !listIsBeside() && !focusId && map.getSize().y - underFold(map) >= 320
    const under = underFold(map), maxZoom = sure.length * 2 > items.length || items.some((i) => i.building) ? 15 : 11
    if (opens) {
      rowAtRef.current = { up: under, zoom: 0 }
      setRow([...items].sort((a, b) => b.n - a.n).slice(0, MAX_AT).flatMap((i) => (i.building ? `b:${i.building.key}` : i.point?.at ?? [])))
      // As close as without the row, only higher: making room for it all lost a whole zoom level, and five counts read as none.
      // A handful of places is another matter: each of them has to be seen, so there the row's room is kept.
      const room = items.length <= 12 ? ROW_ROOM : 0
      const L = (window as any).L, b = L.latLngBounds(box), z = Math.min(maxZoom, map.getBoundsZoom(b, false, L.point(72, Math.min(72 + under + room, map.getSize().y * 0.7))))
      map.setView(map.unproject(map.project(b.getCenter(), z).add([0, (under + (room || ROW_ROOM / 2)) / 2]), z), z, { animate: false })
      return
    }
    const edge = Math.min(48, Math.round(map.getSize().y * 0.15))
    map.fitBounds(box, { paddingTopLeft: [48, edge], paddingBottomRight: [listIsBeside() ? 72 : 48, edge + under], maxZoom, animate: !first })
  }, [ready, items, placeFilters, nearby])
  // "My location": the map goes there and marks it. Asked only by the button, never on opening the map.
  const meRef = useRef<any>(null)
  const goHereRef = useRef(false)
  useEffect(() => {
    const map = mapInstanceRef.current
    if (!ready || !map || !geoLoc) return
    const L = (window as any).L
    if (meRef.current) map.removeLayer(meRef.current)
    meRef.current = L.circleMarker([geoLoc.lat, geoLoc.lng], { radius: 8, interactive: false, color: '#ffffff', weight: 3, fillColor: '#0060df', fillOpacity: 1 }).addTo(map)
    if (goHereRef.current) { goHereRef.current = false; userTouchedRef.current = true; map.setView([geoLoc.lat, geoLoc.lng], Math.max(map.getZoom(), 14)); setMoved(true) }
    return () => { if (meRef.current) { try { map.removeLayer(meRef.current) } catch { /* map gone */ } meRef.current = null } }
  }, [geoLoc, ready])
  /** The square this map would search now, or null when it shows more than a search can answer. */
  const searchHere = (byButton = false) => {
    const map = mapInstanceRef.current
    if (!map || !onSearchArea) return
    const b = map.getBounds(), c = map.getCenter()
    const area = searchAreaOf({ lat: c.lat, lng: c.lng, halfHeightKm: map.distance([b.getNorth(), c.lng], [b.getSouth(), c.lng]) / 2000, halfWidthKm: map.distance([c.lat, b.getWest()], [c.lat, b.getEast()]) / 2000 })
    if (!area) {
      if (byButton) {
        // Too wide to search: as close as a search can answer, then searched — one tap, not one per zoom step.
        const half = Math.max(map.distance([b.getNorth(), c.lng], [b.getSouth(), c.lng]), map.distance([c.lat, b.getWest()], [c.lat, b.getEast()])) / 2000
        userTouchedRef.current = true
        map.once('moveend', () => searchHereRef.current())
        map.setZoom(map.getZoom() + Math.max(1, Math.ceil(Math.log2(half / 24))))
      }
      // A tapped group too wide to search: the list goes back to the whole result set, never stays on the last area looked at.
      else if (nearby?.wideKm) { ownAreaRef.current = ''; setMoved(true); placeFitNearRef.current = ''; flushSync(() => onSearchArea(null)) }
      return
    }
    ownAreaRef.current = `${area.lat},${area.lng},${area.radiusKm}`
    setMoved(false)
    // ⚠️ AT ONCE: this also runs from Leaflet's `moveend`, where React would write the new view a moment after the explorer's
    // "this is a step" mark is gone — and Back then left the site instead of the area (26 Dec 2026).
    flushSync(() => onSearchArea(area))
  }
  searchHereRef.current = () => searchHere()

  // Draw / refresh markers when listings change.
  useEffect(() => {
    if (!ready || !mapInstanceRef.current) return
    const L = (window as any).L
    const map = mapInstanceRef.current

    markersRef.current.forEach((m) => map.removeLayer(m))
    markersRef.current.clear()
    markerHtmlRef.current.clear()
    // Keep the open card UNLESS its listing is gone (e.g. filtered out). A redraw
    // alone must NOT close it — otherwise it flickers shut right after opening.
    setCard((c) => {
      // Re-resolve to the FRESH row from the new set (price/status may have
      // changed on the redraw) — returning the stale `c` object would pin the
      // open card to outdated data.
      const fresh = c ? listings.find((l) => l.id === c.id) : null
      // …except a card opened from a place: its listing need not be among the loaded rows. New filters close it (below).
      if (!fresh && pointMode) return c
      if (!fresh) cardIdRef.current = null
      return fresh ?? null
    })

    // On hover-capable devices (desktop), HOVER reveals the card so the user can
    // browse pins fast; CLICK centres the pin and opens its card (same as touch) —
    // navigation happens by clicking the card, never straight off the pin.
    // isHoverable()/listIsBeside() are called INSIDE each handler, never hoisted here:
    // this effect re-runs only on a listings/filter redraw, so a hoisted value would
    // outlive a resize or an input-mode change.

    const bounds: [number, number][] = []

    /**
     * ⛔ BUILDING PINS STAND IN FOR GROUPED UNITS, AND ONLY FOR THOSE. Rever geocodes the project,
     * so 157 units land on one point and render as one unreachable pile — the whole reason this
     * exists. Drawing one pin per project fixes that, but every OTHER listing must keep its own
     * pin and its existing behaviour, which a reviewer flagged explicitly: the ordinary pin path
     * carries the popup height-sync and the touch two-step and has nothing to do with buildings.
     * ⚠️ WHILE A TOWER IS SELECTED WE GO BACK TO INDIVIDUAL PINS for its units — otherwise drilling
     * in would show one pin and no way to tell its units apart.
     */
    /**
     * ⛔ GROUPING STAYS ON WHILE A TOWER IS SELECTED, AND TURNING IT OFF WAS THE BUG. The first
     * version drew individual pins on drill-in — but every unit in a project shares ONE geocode, so
     * those 157 pins land on the same pixel and the map snaps back to the unreadable pile this
     * feature exists to remove. There is nothing to see per unit on a map; the units are read in
     * the list beside it. So the pins stay per-building and the selected one is highlighted.
     */
    const groupingOn = !pointMode && (buildings?.length ?? 0) > 0
    if (groupingOn) {
      buildings!.forEach((b) => {
        bounds.push([b.lat, b.lng])
        const active = selectedBuilding === b.key
        /**
         * ⚠️ `'other'`, NOT `'apartment'` (reviewer). `glyph` is optional on the wire, so a payload
         * without it is a real possibility — an in-flight response from the previous revision during
         * a deploy swap, or the edge-cached /api/listings/buildings JSON, which can outlive a deploy
         * by hours unless purged. Defaulting to the commonest kind would draw a residential tower on
         * an office-only project and look authoritative doing it; the neutral mark is what the
         * server itself returns when it cannot classify.
         */
        const bGlyph = b.glyph ?? 'other'
        const icon = L.divIcon({
          html: buildingPinHtml(b.name, b.count, active, bGlyph, map.getZoom() >= LABEL_ZOOM),
          className: 'eno-pin eno-pin-building',
          iconSize: [0, 0],
        })
        /**
         * ⚠️ `title` AS WELL AS `alt`. Below LABEL_ZOOM the chip carries no name, so a desktop
         * reader needs the identity BEFORE committing to a click — a reviewer's point, and the
         * native tooltip is the cheapest thing that cannot overlap or need its own layer.
         */
        const marker = L.marker([b.lat, b.lng], { icon, riseOnHover: true, title: `${b.name} — ${b.count} ${tr('available', 'căn còn trống')}` }).addTo(map)
        if (active) marker.setZIndexOffset(1000)
        /**
         * A building pin has no card of its own: it narrows the feed beside it, which is where the
         * units are readable. One tap on every input — there is nothing to two-step.
         * ⚠️ Tapping the SELECTED tower again clears it, so the pin is its own way back out and the
         * user is never stranded inside one building with only the list header to escape by.
         * ⚠️ Called through a ref: an inline callback prop changes identity every render, and this
         * effect's deps would then rebuild every marker constantly — which reads as "clicking does
         * nothing". Same reason `listings` is mirrored into a ref above.
         */
        marker.on('click', () => {
          /**
           * One tap does both halves of what a building pin is for: the card shows the project and
           * its units on the map, and the rail beside the map narrows to the same tower. Re-tapping
           * the ACTIVE pin clears both, so the pin stays its own way back out — the invariant the
           * original handler documented, now covering the card too.
           */
          /**
           * ⛔ DECIDED ON WHETHER THIS TOWER'S CARD IS OPEN, NOT ON `active` ALONE (reviewer). A tap
           * on the map background closes the card but deliberately leaves the rail narrowed — so
           * with `active` as the only test, the pin was still "active" and the next tap took the
           * clear branch instead of reopening. The card could never be got back without first
           * clearing and tapping twice: a one-shot pin. Reopening is the obvious meaning of tapping
           * a pin whose card is not showing, and the rail's own "All buildings" button remains the
           * way out of the filter.
           */
          if (buildingCardRef.current?.key === b.key) { onSelectBuildingRef.current?.(null); closeBuildingCardRef.current() }
          else { onSelectBuildingRef.current?.(b.key); openBuildingCardRef.current(b) }
        })
        markersRef.current.set(`building:${b.key}`, marker)
      })
    }

    // ⚠️ `groupingOn` HIDES ONLY THE UNITS A BUILDING PIN ALREADY REPRESENTS. A listing with no
    // buildingKey is not part of any group and must still get its own pin, or it vanishes from the
    // map entirely while remaining in the list beside it.
    /**
     * ⛔ ONLY HIDE A UNIT THAT A DRAWN PIN ACTUALLY REPRESENTS. This used to drop every listing with
     * ANY `buildingKey` as soon as one building pin existed — but the route drops keys missing from
     * the generated module, and the generator skips slugs with no coordinates. A unit in one of
     * those buildings then got no building pin AND no pin of its own: present in the list, absent
     * from the map, with nothing to indicate it. Checking against the keys actually drawn keeps the
     * two in step by construction. Found in review.
     */
    const drawnKeys = new Set((buildings ?? []).map((b) => b.key))
    const pinnedIndividually = pointMode ? [] : groupingOn
      ? listings.filter((l) => !l.buildingKey || !drawnKeys.has(l.buildingKey))
      : listings
    // ⚠️ With grouping on, a drilled-in tower contributes NO individual pins — its units are all at
    // the building's own coordinate and are read in the list, not on the map.
    pinnedIndividually.forEach((l) => {
      const { lat, lng } = coordsOf(l)
      bounds.push([lat, lng])
      const lGlyph = mapGlyphFor(l.subcategorySlug)
      // `eno-sid-<shop>` — the hidden-shops stylesheet (src/lib/hidden-sellers.ts) takes a blocked shop's pins off the map
      // too (App Store 1.2); a divIcon takes a class, not an attribute.
      const icon = L.divIcon({ html: pinHtml(pinLabel(l, locale, displayCurrency, displayRate, { free: zeroFree, job: zeroJob }), selectedId === l.id, lGlyph), className: `eno-pin eno-sid-${l.sellerId}`, iconSize: [0, 0] })
      // `alt` gives the pin an accessible name (the visible label is just a price
      // string); keyboard users close the popup card via Escape on the wrapper.
      /**
       * ⛔ `title`, NOT `alt` — AND THAT IS A LEAFLET FACT, NOT A PREFERENCE (reviewer). Leaflet
       * writes `alt` only when the icon element is an `<img>`; every pin here is an `L.divIcon`,
       * i.e. a `<div>`, so an `alt` option is silently dropped and never reaches the DOM. Since the
       * glyph `<svg>` is `aria-hidden` and the visible text is a bare price, an `alt` that never
       * lands would have left the pin's entire accessible name as "6.8M". `title` IS written (it is
       * also what gives the desktop hover tooltip), so it carries both jobs.
       * ⚠️ AND IT IS TRANSLATED. `.en` was hardcoded here at first, which on a Vietnamese-first
       * marketplace announced "Apartment — …" to a vi reader; MAP_GLYPH_LABEL carries both.
       */
      // The vi nouns are stored lowercase because they are counted ("157 căn hộ"); a tooltip is a
      // label, so it opens with a capital.
      const viName = MAP_GLYPH_LABEL[lGlyph].vi
      const glyphName = tr(MAP_GLYPH_LABEL[lGlyph].en, viName.charAt(0).toUpperCase() + viName.slice(1))
      const marker = L.marker([lat, lng], { icon, riseOnHover: true, title: `${glyphName} — ${pinListingTitle(l, uiLang)}` }).addTo(map)
      // A rebuild mid-selection must keep the selected pin on top — the styling
      // effect only runs on [selectedId, ready], not on a redraw.
      if (selectedId === l.id) marker.setZIndexOffset(1000)
      /**
       * Cmd/Ctrl, Shift or middle click on a pin opens the listing in a new tab, as on any listing link (owner, 2026-11-07).
       * A pin is a Leaflet marker, not an <a>, so this is done by hand: `click` carries the modifiers, and the middle button
       * fires only `auxclick`, on the marker's own element. The page itself does not move.
       */
      const openInNewTab = () => window.open(`/listings/${l.id}`, '_blank', 'noopener')
      marker.getElement()?.addEventListener('auxclick', (e) => { if (e.button === 1) { e.preventDefault(); openInNewTab() } })
      marker.on('click', (e: { originalEvent?: MouseEvent }) => {
        if (e.originalEvent && isModifiedClick(e.originalEvent)) { openInNewTab(); return }
        // Click = centre the pin + show the card on EVERY input (mobile pattern
        // everywhere, user decision 2026-07-06); the card itself opens the page.
        // The pin scrolls the feed ONLY when the feed is a side column — stacked
        // below, that would drag the page off the map (see the two-step note above)
        // and the card's first tap does it instead.
        if (!isHoverable() && cardIdRef.current === l.id) onOpenListing(l) // touch: 2nd tap on the pin still opens
        else { cardPinnedRef.current = true; openCard(l, true, listIsBeside()) }
      })
      // ⚠️ A HOVER-OPENED CARD IS NOT PINNED — see `cardPinnedRef`. Clearing it here is what keeps
      // a district click working for a reader whose cursor merely passed over a pin.
      marker.on('mouseover', () => { if (isHoverable()) { cancelClose(); cardPinnedRef.current = false; openCard(l) } else { onHover?.(l.id) } })
      marker.on('mouseout', () => { if (isHoverable()) { scheduleClose() } else { onHover?.(null) } })
      markersRef.current.set(l.id, marker)
    })

    // "Search near you" → draw / update the radius circle centred on the picked point
    // (listings are already narrowed to this radius upstream). Remove it when cleared.
    if (nearby && !nearby.wideKm) {
      /**
       * ⛔ A RECTANGLE, NOT A CIRCLE, BECAUSE A RECTANGLE IS WHAT THE DATABASE FILTERS. The area
       * search is a lat/lng range pair (src/lib/geo-radius.ts) — an exact circle would have meant
       * handing the feed an `id IN (…)` set of 28,224 ids at a 10 km radius, which is not a query
       * to hand Postgres. A box is ~27% larger than the circle it contains and reaches √2·r into
       * the corners, so a drawn circle over a box filter would put visible results OUTSIDE the ring
       * the reader was promised. Drawing the true shape is the honest option, and it is what
       * "search this area" means on every other map.
       */
      const b = radiusBoundingBox(nearby)
      const bounds: [[number, number], [number, number]] = [[b.minLat, b.minLng], [b.maxLat, b.maxLng]]
      if (areaShapeRef.current) {
        areaShapeRef.current.setBounds(bounds)
      } else {
        /**
         * ⛔ `interactive: false`, OR THE SEARCH AREA EATS EVERY PIN INSIDE IT. A filled Leaflet
         * vector is a click target across its whole fill, so this overlay sat on top of exactly the
         * pins the reader drew it around — the same trap the boundary outline below already guards
         * against, missed here because the shape predates that rule (the original L.circle had it
         * too). Confirmed from a live DOM: the path rendered with `class="leaflet-interactive"`.
         */
        areaShapeRef.current = L.rectangle(bounds, { interactive: false, color: '#0060df', weight: 1.5, fillColor: '#0060df', fillOpacity: 0.06 }).addTo(map)
      }
    } else if (areaShapeRef.current) {
      map.removeLayer(areaShapeRef.current)
      areaShapeRef.current = null
    }

    // Auto-fit when the FILTER context changes — district, AREA (province/ward via
    // areaKey), or the near-you centre/radius, or the result set being replaced (first
    // item changes) — NOT on infinite-scroll append (which keeps the same first item).
    const nearKey = nearby ? `${nearby.lat.toFixed(3)},${nearby.lng.toFixed(3)},${nearby.radiusKm}` : ''
    const fitKey = `${activeDistrict}|${areaKey ?? ''}|${nearKey}|${listings[0]?.id ?? ''}`
    /**
     * THE WARD CENTRES LANDING (wardAreas, 2026-12-10): a row's pin moves from its city's centre to its ward (Hội An is 24 km
     * from Đà Nẵng's), out of the view just fitted. The view fits once more when more of THE FITTED ROWS sit in their ward —
     * the rows the fit was made for, so an infinite-scroll append (above) never refits — and only while the reader has not
     * touched the map since that fit (`userTouchedRef`), so a pan or a zoom is never undone, however late the answer (Opus gate).
     */
    const inWard = (l: SerializedListingCard) => !!wardAreas && !hasRealCoords(l.lat, l.lng) && !!l.district && !!wardAreas[wardAreaKey(l.city, l.district)]
    const fitted = fitKeyRef.current === fitKey ? fittedIdsRef.current : new Set(listings.map((l) => l.id))
    const inWards = listings.reduce((n, l) => n + (fitted.has(l.id) && inWard(l) ? 1 : 0), 0)
    const wardsLanded = fitKeyRef.current === fitKey && !selectedBuilding && !userTouchedRef.current && inWards > wardFitRef.current
    /**
     * ⛔ DO NOT AUTO-FIT WHILE A BUILDING IS SELECTED. `fitKey` includes `listings[0].id`, so
     * drilling into a tower changes it and would fit to `bounds` — which holds EVERY building pin,
     * zooming the map out at the exact moment the reader asked to look at one tower. The dedicated
     * flyTo effect owns the viewport here. Both are effects and this one is declared first, so it
     * previously only "worked" by ordering; relying on that is how a refactor reintroduces it.
     * ⚠️ The key is still RECORDED, so clearing the selection does not then re-fit on stale state.
     */
    if (pointMode) {
      // The places own the view there (`points`, below).
    } else if (fitKeyRef.current !== fitKey && selectedBuilding) {
      fitKeyRef.current = fitKey
      // No fit here, so nothing for a ward answer to refit to (the flyTo owns the view): the reader's place stands.
      fittedIdsRef.current = fitted
      wardFitRef.current = inWards
      userTouchedRef.current = true
    } else if (fitKeyRef.current !== fitKey || wardsLanded) {
      if (fitKeyRef.current !== fitKey) { fittedIdsRef.current = fitted; userTouchedRef.current = false }
      fitKeyRef.current = fitKey
      wardFitRef.current = inWards
      if (nearby && areaShapeRef.current) {
        // Fly to the selected radius — show exactly the area the buyer chose.
        map.fitBounds(areaShapeRef.current.getBounds(), { padding: [30, 30] })
      } else if (bounds.length > 0) {
        map.fitBounds(bounds, { padding: [50, 50], maxZoom: 15 })
      }
    }
    // Guard + CLEAR this deferred resize: it re-runs on every filter change and fires on
    // unmount otherwise — invalidateSize() on a removed map reads the deleted _mapPane's
    // position → the '_leaflet_pos' crash. The ref check skips a map that's been torn down.
    const sizeT = setTimeout(() => { if (mapInstanceRef.current === map) map.invalidateSize() }, 80)
    return () => clearTimeout(sizeT)
  }, [listings, ready, activeDistrict, areaKey, nearby, locale, buildings, selectedBuilding, wardAreas, pointMode])

  // A theme flip swaps the basemap's URL in place — no new map, no lost viewport. A no-op for every
  // host that did not opt in (`tileStyle` is then always light_all).
  useEffect(() => {
    const layer = tileLayerRef.current
    if (!ready || !layer) return
    layer.setUrl(basemapTileUrl(retinaRef.current, tileStyle))
    /**
     * ⚠️ AND THE DARK TILES MUST NOT BE INVERTED. globals.css inverts `.leaflet-tile-pane` under
     * html.dark — the old trick for a light_all map on a dark page — and applied to dark_all tiles it
     * turns them back into a LIGHT map (measured: dark_all URLs, pale-grey pixels). An inline `none`
     * outranks that rule for this map only; '' hands the pane back to the stylesheet (light mode, and
     * every host that did not opt in).
     */
    const pane = mapInstanceRef.current?.getPane?.('tilePane') as HTMLElement | undefined
    if (pane) pane.style.filter = tileStyle === 'dark_all' ? 'none' : ''
  }, [ready, tileStyle])

  // The approximate AREA (PDP, no stored coordinate): one circle, not clickable, and the view fitted to
  // it. ⚠️ `interactive: false` for the reason the search rectangle above gives — a filled vector is a
  // click target across its whole fill. Keyed on the numbers, not the object, so a re-render with an
  // equal area does not redraw or re-fit a map the reader has since panned.
  const approxLat = approximate?.lat
  const approxLng = approximate?.lng
  const approxR = approximate?.radiusM
  useEffect(() => {
    const map = mapInstanceRef.current
    if (!ready || !map) return
    const L = (window as any).L
    if (approxLayerRef.current) { map.removeLayer(approxLayerRef.current); approxLayerRef.current = null }
    if (approxLat == null || approxLng == null || approxR == null) return
    approxLayerRef.current = L.circle([approxLat, approxLng], { radius: approxR, interactive: false, color: '#0060df', weight: 2, fillColor: '#0060df', fillOpacity: 0.15 }).addTo(map)
    map.fitBounds(approxLayerRef.current.getBounds(), { padding: [24, 24] })
  }, [ready, approxLat, approxLng, approxR])

  /**
   * ⛔ A CARD MUST NOT OUTLIVE ITS PIN (reviewer). Change a filter so the tower falls out of the
   * result set and the marker layer is rebuilt without it — but the card kept its own copy of the
   * building and stayed open, re-anchored on every pan to a coordinate with no pin under it. The
   * explorer already clears a SELECTION that is no longer in the refetched list ("a building filter
   * the user cannot see must not survive"); this is the same rule for the card.
   * ⚠️ `buildings === undefined` means not loaded yet, which is not the same as "gone" — only an
   * actual list that omits the key closes it.
   */
  useEffect(() => {
    if (!buildingCard || !buildings || buildingCard.at) return
    if (!buildings.some((b) => b.key === buildingCard.key)) closeBuildingCard()
     
  }, [buildings, buildingCard])

  /**
   * THE AREA OUTLINE. A separate layer from the markers on purpose: it changes when the reader picks
   * a different ward or district, which is far rarer than a listings redraw, and rebuilding a
   * 500-point polygon on every feed refetch would be visible.
   *
   * ⚠️ NON-INTERACTIVE, AND THAT IS LOAD-BEARING. A filled Leaflet polygon swallows clicks, so an
   * outline over the map would eat every pin tap inside the area it describes — i.e. exactly the
   * pins the reader came to press. `interactive: false` lets the taps through.
   */
  useEffect(() => {
    if (!ready) return
    const L = (window as any).L
    const map = mapInstanceRef.current
    if (!map) return
    if (boundaryLayerRef.current) { map.removeLayer(boundaryLayerRef.current); boundaryLayerRef.current = null }
    if (!boundary) return
    try {
      boundaryLayerRef.current = L.geoJSON(boundary, {
        interactive: false,
        style: { color: '#0060df', weight: 2, opacity: 0.85, fillColor: '#0060df', fillOpacity: 0.05, dashArray: '4 3' },
      }).addTo(map)
      // Under the markers: the outline is context, the pins are the content.
      boundaryLayerRef.current.bringToBack?.()
    } catch {
      // A malformed geometry must not take the map down — no outline is a fine outcome.
      boundaryLayerRef.current = null
    }
  }, [boundary, ready])

  /**
   * PICK A DISTRICT BY CLICKING THE MAP — owner, 2026-09-24: "on district mode user can click and
   * select dirstict on map show outlines on hover".
   *
   * ⛔ INVISIBLE UNTIL HOVERED, WHICH IS THE POINT AND NOT A COMPROMISE. Drawing twenty outlines at
   * once turns a map whose content is PINS into a net of lines with the merchandise underneath it —
   * the owner asked for the outline to appear on hover, so at rest each district is a transparent
   * hit area with no stroke and no fill, and only the one under the cursor draws itself.
   *
   * ⛔ THIS LAYER IS INTERACTIVE, UNLIKE EVERY OTHER SHAPE ON THIS MAP, so the note on the outline
   * above — a filled polygon swallows the taps meant for the pins inside it — applies here with
   * full force and is handled rather than avoided:
   *   · it sits at the BACK (`bringToBack`), under the marker pane, so a pin always wins the click;
   *   · a click is only treated as a district pick when it did NOT land on a marker, which Leaflet
   *     tells us by `originalEvent` propagation — markers stop it before it reaches the polygon;
   *   · and `fillOpacity: 0` still receives events in Leaflet (unlike CSS `pointer-events`), which
   *     is exactly why an invisible hit area works at all here.
   *
   * ⚠️ NOT DRAWN AT ALL WITHOUT `onSelectDistrict`. A hover highlight that cannot be clicked is a
   * map that looks interactive and is not, which is worse than a plain one.
   */
  useEffect(() => {
    if (!ready) return
    const L = (window as any).L
    const map = mapInstanceRef.current
    if (!map) return
    if (districtLayerRef.current) { map.removeLayer(districtLayerRef.current); districtLayerRef.current = null }
    if (!onSelectDistrict || !districtShapes?.length) return
    /**
     * ⛔ HOVER-CAPABLE POINTERS ONLY, AND THIS IS A CORRECTNESS GATE, NOT A NICETY. The affordance
     * the owner asked for is "show outlines on hover" — on touch there IS no hover, so the shapes
     * would be invisible hit areas with no feedback whatsoever, and the FIRST tap on any empty
     * patch of map would silently change the district filter and reset the feed. Worse, tapping the
     * map is the standard way to dismiss a Leaflet popup, so closing a listing card would re-filter
     * the page. An external reviewer caught this and it is the real defect in the first version:
     * an invisible control that fires on the gesture people use to cancel.
     */
    if (!window.matchMedia('(hover: hover) and (pointer: fine)').matches) return

    // At rest: a hit area only. On hover: the outline the owner asked for.
    const REST = { color: '#0060df', weight: 0, opacity: 0, fillColor: '#0060df', fillOpacity: 0 }
    const HOVER = { color: '#0060df', weight: 2, opacity: 0.9, fillColor: '#0060df', fillOpacity: 0.08 }

    try {
      const group = L.featureGroup()
      for (const d of districtShapes) {
        if (!d?.geojson) continue
        /**
         * ⚠️ `bubblingMouseEvents` LEFT AT ITS DEFAULT (true) ON PURPOSE. Setting it false stops the
         * event reaching the map container, which is what dragging, double-click zoom and the
         * map's own click handling all ride on — a reviewer flagged it as blocking panning across
         * the whole city, and a polygon that covers HCMC is exactly where that would hurt.
         */
        const layer = L.geoJSON(d.geojson, { interactive: true, style: REST })
        // The accessible/visible name for the hover affordance. `sticky` keeps it with the cursor
        // rather than pinned to the polygon's centroid, which for a long district is off screen.
        layer.bindTooltip(uiLang === 'vi' ? d.name : d.nameEn, { sticky: true, direction: 'top', opacity: 0.95 })
        layer.on('mouseover', () => layer.setStyle(HOVER))
        layer.on('mouseout', () => layer.setStyle(REST))
        /**
         * ⛔ A CLICK THAT DISMISSES A CARD IS NOT A DISTRICT PICK. This map's click-to-close is
         * `map.on('click', …)` above — "tap the map background → close both cards" — so a reader who
         * opens a listing card and clicks the map to get rid of it would otherwise ALSO land on the
         * transparent district under the cursor, re-filtering the page and resetting the feed to
         * page one. A reviewer found this and was right; the first fix guarded `map._popup`, which
         * is dead code here because this map binds no Leaflet popups at all (`bindPopup` appears
         * nowhere in this file) — it uses React cards. Guarding the actual card state is the fix.
         * ⚠️ THE ORDER IS WHAT MAKES IT WORK: Leaflet runs this layer's handler BEFORE the click
         * bubbles to the map's own, so the card is still open when this asks.
         *
         * ⚠️ AND IGNORE A TOUCH-ORIGIN CLICK EVEN HERE (reviewer). `(hover: hover)` describes the
         * PRIMARY pointer, so a touchscreen laptop with a mouse attached passes the gate above and
         * can still deliver a finger tap. `pointerType` is what the event itself says it was.
         */
        layer.on('click', (e: any) => {
          const oe = e?.originalEvent
          if (oe && oe.pointerType && oe.pointerType !== 'mouse') return
          // Only a PINNED card (click-opened, or a building card) makes this click a dismissal; a
          // hover peek must not swallow it. See `cardPinnedRef`.
          if (cardPinnedRef.current || buildingCardOpenRef.current) return
          onSelectDistrict(d.slug)
        })
        group.addLayer(layer)
      }
      districtLayerRef.current = group.addTo(map)
      // ⛔ BEHIND EVERYTHING. `bringToBack` is what keeps a pin's click a pin's click — measured:
      // the marker pane computes to z-index 600 against the overlay pane's 400, so a pin wins the
      // click at its own centre.
      // ⚠️ ORDER MATTERS AND THE FIRST VERSION HAD IT BACKWARDS (reviewer): whichever layer calls
      // `bringToBack` LAST ends up furthest back. Sending the active-area outline back first, then
      // this group, leaves the outline ABOVE the pick layer — which is what the intent was.
      boundaryLayerRef.current?.bringToBack?.()
      group.bringToBack?.()
    } catch {
      // A malformed geometry must not take the map down — no pick-layer is a fine outcome.
      districtLayerRef.current = null
    }
    // ⚠️ AN EXPLICIT CLEANUP, not just the removal at the top of the next run (reviewer). The two
    // are equivalent while this effect re-runs, and differ on UNMOUNT — which is the case that
    // leaves listeners and layers on a map instance nobody is looking at any more.
    return () => {
      if (districtLayerRef.current) {
        try { map.removeLayer(districtLayerRef.current) } catch { /* map already gone */ }
        districtLayerRef.current = null
      }
    }
  }, [districtShapes, onSelectDistrict, ready, uiLang, boundary])

  // Update marker styling on selection / hover (no full rebuild).
  useEffect(() => {
    if (!ready) return
    const L = (window as any).L
    /**
     * ⛔ THE LIVE ZOOM, NOT THE `labelled` STATE — a reviewer caught the race. The marker-BUILD
     * effect asks the map directly (`map.getZoom() >= LABEL_ZOOM`), so on a deep link that opens at
     * zoom 15 it correctly draws names; but `labelled` starts `false` and only becomes true after
     * the init effect's `setLabelled` commits. In that gap this effect ran with `false` and stripped
     * every name straight back off. Reading the map here means the two paths cannot disagree by
     * construction; `labelled` stays in the deps purely as the signal that a crossing happened.
     */
    const showNames = (mapInstanceRef.current?.getZoom() ?? 0) >= LABEL_ZOOM
    markersRef.current.forEach((marker, id) => {
      /**
       * ⛔ BUILDING MARKERS RE-LABEL THROUGH setIcon TOO, NEVER THROUGH A REBUILD. Crossing
       * LABEL_ZOOM changes what every building pin renders, and the obvious implementation — add
       * the zoom to the marker-BUILD effect's deps — would tear down and recreate every marker on
       * the crossing. That destroys the marker the reader is interacting with: the open card, the
       * touch two-step's `peeked` state and the captured click handlers all go with it, so a pin
       * tapped just before a pinch-zoom would silently stop responding. setIcon swaps only the
       * element. (This branch used to `return` on building keys, because `listings.find` cannot
       * match `building:<key>` — which is why they never restyled at all.)
       */
      if (id.startsWith('building:')) {
        const b = buildings?.find((x) => `building:${x.key}` === id)
        if (!b) return
        const active = selectedBuilding === b.key
        const html = buildingPinHtml(b.name, b.count, active, b.glyph ?? 'other', showNames)
        if (markerHtmlRef.current.get(id) !== html) {
          marker.setIcon(L.divIcon({ html, className: 'eno-pin eno-pin-building', iconSize: [0, 0] }))
          markerHtmlRef.current.set(id, html)
        }
        marker.setZIndexOffset(active ? 1000 : 0)
        return
      }
      const l = listings.find((x) => x.id === id)
      if (!l) return
      // The pin's name was written when the marker was BUILT — before a machine translation of the
      // glyph noun ("Listing", "Apartment") had landed — so it is refreshed here, like the label.
      const pinTitle = `${glyphName[mapGlyphFor(l.subcategorySlug)]} — ${pinListingTitle(l, uiLang)}`
      // ⚠️ options.title TOO, not only the element: setIcon below re-runs Leaflet's _initIcon, which writes
      // options.title back onto the pin — the build-time English — undoing a bare attribute write.
      marker.options.title = pinTitle
      const pinEl = marker.getElement?.()
      if (pinEl && pinEl.getAttribute('title') !== pinTitle) pinEl.setAttribute('title', pinTitle)
      const html = pinHtml(pinLabel(l, locale, displayCurrency, displayRate, { free: zeroFree, job: zeroJob }), selectedId === id, mapGlyphFor(l.subcategorySlug))
      if (markerHtmlRef.current.get(id) !== html) {
        marker.setIcon(L.divIcon({ html, className: `eno-pin eno-sid-${l.sellerId}`, iconSize: [0, 0] }))
        markerHtmlRef.current.set(id, html)
      }
      if (selectedId === id) marker.setZIndexOffset(1000)
      else marker.setZIndexOffset(0)
    })
    // ⚠️ currency/rate belong on THIS effect, not the marker-BUILD effect above. Rates arrive from
    // /api/fx a moment after first paint, and adding them to the build deps would tear down and
    // recreate every marker — and re-fit the bounds — the instant they land. This effect only
    // calls setIcon on markers that already exist, which is exactly what a re-label needs.
  }, [selectedId, ready, listings, locale, displayCurrency, displayRate, labelled, buildings, selectedBuilding, zeroFree, zeroJob, glyphNamesKey, uiLang])

  // Fly to a specific listing when requested ("locate on map").
  useEffect(() => {
    if (!ready || !focusId || !mapInstanceRef.current) return
    const l = listings.find((x) => x.id === focusId)
    if (!l) return
    const { lat, lng } = coordsOf(l)
    // A view the reader asked for: a late ward answer must not refit it away (Opus gate 2026-12-10).
    userTouchedRef.current = true
    const map = mapInstanceRef.current
    // The listing they asked to see on the map opens its card once the map is there, on the browse map (`points`).
    if (pointMode) map.once('moveend', () => { if (mapInstanceRef.current === map) { cardPinnedRef.current = true; openCard(l, true, false) } })
    map.flyTo([lat, lng], 15, { duration: 0.6 })
  }, [focusId, ready])

  /**
   * Centre on the tower the user just drilled into.
   * ⛔ WITHOUT THIS, SELECTING DID NOTHING VISIBLE. The pins are rebuilt with the selected one
   * highlighted, but the viewport does not move — and if the reader picked a pin near the edge, or
   * the list scrolled the map out of view, the only feedback was a list quietly changing behind
   * them. Flying makes the selection legible as a selection.
   * ⚠️ Deliberately NOT re-fitting bounds to the single building: the other towers stay on screen
   * so the reader can move between them, which is the whole point of keeping them drawn.
   */
  const flownToRef = useRef<string | null>(null)
  useEffect(() => {
    if (!ready || !selectedBuilding || !mapInstanceRef.current) {
      if (!selectedBuilding) flownToRef.current = null
      return
    }
    /**
     * ⛔ FLY ONCE PER SELECTION, NOT ONCE PER REFETCH. This used to depend on `buildings`, and
     * react-query hands back a new array on every refetch — on window refocus past the 60s
     * staleTime, and on any filter change. A reader who drilled in and then panned across the city
     * got yanked back to zoom 15 on the tower, repeatedly, for as long as it stayed selected.
     * The guard is the SELECTION, so panning is never overridden until the user picks another one.
     */
    if (flownToRef.current === selectedBuilding) return
    const b = buildings?.find((x) => x.key === selectedBuilding)
    if (!b) return
    flownToRef.current = selectedBuilding
    mapInstanceRef.current.flyTo([b.lat, b.lng], 15, { duration: 0.6 })
  }, [selectedBuilding, ready, buildings])

  return (
    // `isolate` keeps Leaflet's internal z-index (panes/controls up to ~1000)
    // contained so it can never render above modals/dialogs (which sit at z-50).
    // Escape closes the popup card (keyboard parity with the map-background tap);
    // the handler sits on the wrapper so it catches keys from both the Leaflet
    // container (focusable via its keyboard handler) and the card's controls.
    <div
      className="w-full h-full relative isolate bg-tint"
      onKeyDown={(e) => { if (e.key === 'Escape' && cardIdRef.current) { e.stopPropagation(); closeCard() } }}
    >
      {!ready && (
        <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-muted z-20 select-none">
          {loadError ? (
            <>
              <span className="text-3xs font-bold text-slate-700 uppercase tracking-wider">
                {tr('Map failed to load', 'Không tải được bản đồ')}
              </span>
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  // The dead tag would swallow the retry (its load/error already fired) —
                  // drop it so loadLeaflet injects a fresh script.
                  document.getElementById('leaflet-js')?.remove()
                  setLoadError(false); setLoadTry((t) => t + 1)
                }}
              >
                {tr('Retry', 'Thử lại')}
              </Button>
            </>
          ) : (
            /**
             * ⛔ A SKELETON OF THE MAP, NOT A SPINNER. This shipped a spinner and the words "Loading
             * map…" INSIDE THE FIRST HTML of every listing page — measured at byte 100,103 of the
             * PDP response — so the one placeholder a reader met on arrival was a rotating circle
             * that says nothing about what is coming. A spinner is the right control for work of
             * unknown shape; a map is a known shape, so the honest placeholder looks like a map.
             *
             * ⚠️ THE MOTION IS CONFINED TO THE PIN'S PILL, and it uses the house `.shimmer` sweep
             * rather than `animate-pulse` — which this codebase bans in four separate files because
             * it fades the whole SUBTREE to 50% opacity and drops small text below contrast. A
             * shimmering 260px slab would also be more distracting than the spinner it replaces;
             * one moving pill says "still working" without flashing the panel.
             *
             * `aria-busy` + a visually-hidden label keeps the announcement a screen reader used to
             * get from the visible "Loading map…" text.
             */
            <div className="absolute inset-0 select-none" aria-busy="true">
              {/* The faint grid a street map resolves into. */}
              <div
                aria-hidden="true"
                className="absolute inset-0 opacity-[0.35]"
                style={{
                  backgroundImage:
                    'linear-gradient(to right, var(--color-border) 1px, transparent 1px), linear-gradient(to bottom, var(--color-border) 1px, transparent 1px)',
                  backgroundSize: '48px 48px',
                }}
              />
              {/* ⚠️ THE BRANDED LOADER SITS WHERE THE PIN WILL BE (owner, 2026-09-24). The skeleton
                  carries the SHAPE of what is coming — grid, attribution strip — and the flip tile
                  says it is still being fetched; a skeleton alone reads as an empty map on a slow
                  link. The two are complementary, not alternatives. */}
              <EnoLoader className="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2" label={tr('Loading map…', 'Đang tải bản đồ...')} />
              {/* The attribution strip's own footprint, so nothing shifts when it arrives. */}
              <div aria-hidden="true" className="absolute bottom-1.5 left-1.5 h-4 w-14 rounded-lg bg-muted" />
            </div>
          )}
        </div>
      )}
      {/* `bg-transparent!` (owner, 2026-12-19: near-miss q41.4): Leaflet's own stylesheet paints the container #ddd until the tiles
          arrive, a grey off both the placeholder's field grey and the canon's; transparent shows the wrapper's bg-tint instead.
          Important because leaflet.css is unlayered and would beat a layered utility. */}
      {/* Under an open row the zoom buttons step aside: two fingers zoom, and the row needs the bottom edge. ⛔ Said on the box AROUND the
          map: Leaflet writes its own classes on the map's element, and a changed `className` there wipes them (a grey map). */}
      <div className={cn('h-full w-full [&_.leaflet-control-zoom]:overflow-hidden [&_.leaflet-control-zoom]:rounded-xl! [&_.leaflet-control-zoom]:border! [&_.leaflet-control-zoom]:border-line-strong! [&_.leaflet-control-zoom]:shadow-pop!', rowShown && '[&_.leaflet-control-zoom]:hidden')}><div ref={mapRef} className="h-full w-full bg-transparent!" /></div>

      {/* Gated on `ready` for the same reason as the trip map: no tiles, nothing to credit, and the
          loading/retry panel should not have a credit sitting over it.

          ⚠️ ONE BOUNDED CASE IS ACCEPTED, not overlooked: the floating listing card is z-[1100], so a
          card opened over a pin low and to the left CAN cover this chip. Hovering all 12 pins on the
          live explorer never reproduced it, but the geometry allows it. It is deliberately NOT fixed
          by out-ranking the card — the card is what the reader just asked for, and a credit painted
          over it would be worse. This is also exactly how stock Leaflet behaves: its own attribution
          control sits under an open popup. The map displays the credit; a transient overlay the user
          opened themselves does not undo that. */}
      {ready && <MapCredit className="bottom-1 left-2" />}

      {ready && onSearchArea && !card && !buildingCard && !rowShown && (
        <IconButton
          size="md"
          onClick={() => { goHereRef.current = true; requestLoc() }}
          aria-label={tr('My location', 'Vị trí của tôi')}
          aria-busy={locState === 'loading' || undefined}
          disabled={locState === 'loading'}
          className="absolute bottom-24 right-2.5 z-[1040] border border-line-strong bg-popover text-foreground shadow-pop lg:bottom-auto lg:top-24"
        >
          <LocateFixed className="size-5" />
        </IconButton>
      )}

      {rowShown && (
        <div
          data-map-row=""
          // A swipe on the row is the row's, never the map's (as on the building card above).
          ref={(node) => { const L = (window as any).L; if (node && L?.DomEvent) { L.DomEvent.disableScrollPropagation(node); L.DomEvent.disableClickPropagation(node) } }}
          // Above the credits, which stay readable (a licence condition).
          style={{ bottom: 32 + rowAtRef.current.up }}
          className="absolute inset-x-0 z-[1045] duration-150 ease-out animate-in fade-in slide-in-from-bottom-2"
        >
          <MapRow load={() => askRow(row!)} loadKey={`${feedParams ?? ''}|${row!.join('|')}`} logos={logos} onOpenListing={onOpenListing} onEmpty={() => setRow(null)} />
        </div>
      )}

      {ready && onSearchArea && moved && !selectedBuilding && !card && !buildingCard && (
        <Button
          variant="bare"
          size="none"
          data-map-search-area=""
          onClick={() => searchHere(true)}
          className="absolute left-1/2 top-3 z-[1050] h-10 -translate-x-1/2 rounded-full bg-popover px-4 text-sm font-semibold text-foreground shadow-pop"
        >
          {tr('Search this area', 'Tìm khu vực này')}
        </Button>
      )}

      {/* Airbnb-style info card — pops ON TOP of the tapped pin, magnifying out of it */}
      {/**
        * ⚠️ RENDERED BEFORE THE LISTING CARD so the listing card wins on z-order if both are ever
        * open at once — tapping a unit inside this card opens that unit's own card, and the one the
        * reader just asked for must be the one on top.
        */}
      {/**
        * ⛔ THE BUILDING CARD IS THE ONE APARTMENT HUNTERS ACTUALLY SEE, AND IT WAS CLIPPING OFF THE
        * MAP. Rentals are grouped into building pins, so on the default map a tapped apartment opens
        * THIS card, not the listing one — which is what the owner meant by "hard to see apartment
        * pictures". Measured on a 390-wide phone: it renders 342x423 with no height budget of any
        * kind, so at a 506px map it hung 23px past the bottom edge and at ~395px (iOS Safari with
        * the toolbar showing, where `60dvh` really lands) it was cut off at BOTH ends.
        * ⚠️ CAPPED, NOT SHRUNK. Its width drives the unit carousel's geometry, so squeezing that to
        * fit a short map would shrink the photos — the opposite of the ask. Bounding the HEIGHT to
        * the map and letting the body scroll keeps the picture full-size and the card on the map.
        * ⛔ AND THE CAP GOES ON THE INNER CARD, NOT THIS WRAPPER (reviewer). The wrapper is
        * `pointer-events-none` — it only positions — so making IT the scroll container produced a
        * card that was clipped with no way to reach the clipped part: the touch lands on the inner
        * element, and the gesture would be handed to the Leaflet map underneath instead of scrolling
        * anything. The scroll has to live on the element that actually receives the touch.
        */}
      {buildingCard && buildingCardPos && (
        <div
          className="absolute z-[1100] pointer-events-none"
          style={{
            left: buildingCardPos.x,
            top: buildingCardPos.centered
              ? buildingCardPos.y
              : buildingCardPos.above ? buildingCardPos.y - 14 : buildingCardPos.y + 14,
            transform: buildingCardPos.centered
              ? 'translate(-50%, -50%)'
              : buildingCardPos.above ? 'translate(-50%, -100%)' : 'translate(-50%, 0)',
          }}
        >
          <div
            /**
             * ⛔ THE SCROLL GESTURE HAS TO BE KEPT OFF THE MAP (reviewer). This card lives INSIDE the
             * Leaflet container, whose drag handler claims `touchmove` — so without this a swipe on
             * the card pans the map underneath and the clipped content stays unreachable, which
             * would make the maxHeight above a way of hiding content rather than a way of fitting it.
             * `disableScrollPropagation` is Leaflet's own answer; the ref callback is where the node
             * first exists, and it is idempotent.
             */
            ref={(node) => {
              buildingCardElRef.current = node
              const L = (window as any).L
              if (node && L?.DomEvent?.disableScrollPropagation) {
                L.DomEvent.disableScrollPropagation(node)
                L.DomEvent.disableClickPropagation?.(node)
              }
            }}
            // Grows FROM ITS PIN. The card is centred on the map (owner, 2026-09-24), so `origin-center`
            // grew it out of the middle of the map; the inline transform-origin below is the tapped
            // pin's offset from the card's centre, which the 95% → 100% zoom visibly comes out of.
            // (The anchored above/below branches are kept for the listing card's desktop placement.)
            className={cn(
              'pointer-events-auto overflow-y-auto overscroll-contain duration-150 ease-out animate-in fade-in zoom-in-95',
              buildingCardPos.centered ? 'origin-center' : buildingCardPos.above ? 'origin-bottom' : 'origin-top',
            )}
            /**
             * ⛔ PIXELS FROM THE LIVE MAP, NOT A PERCENTAGE. `calc(100% - 24px)` computed to `none`
             * and the card went on overflowing: the parent is absolutely positioned with no height of
             * its own, so a percentage max-height resolves against `auto` and is simply dropped.
             * Measured — 423px card in a 395px map, still clipped at both ends, `scrollHeight ===
             * clientHeight`. The map's own height is the real bound, and `cardDims()` already reads
             * it live; the ResizeObserver above re-places this card, so the value follows the iOS
             * toolbar rather than freezing at first paint.
             */
            style={{
              maxHeight: Math.max(200, (mapRef.current?.clientHeight ?? 0) - CARD_MARGIN * 2),
              transformOrigin: buildingCardPos.ox != null ? `calc(50% + ${buildingCardPos.ox}px) calc(50% + ${buildingCardPos.oy ?? 0}px)` : undefined,
            }}
          >
            <MapBuildingCard
              /**
               * ⛔ THE LIVE PIN, NOT THE SNAPSHOT TAKEN AT TAP TIME (reviewer). `buildingCard` holds
               * the BuildingPin as it was when tapped; change the price ceiling with the card open
               * and the strip refetches under the new filters while the header kept saying
               * "12 apartments · 3–8 tỷ" over three ≤5 tỷ units. The count and range belong to the
               * refreshed pin, so read them from `buildings` every render and fall back to the
               * snapshot only while that list is still in flight.
               */
              building={buildings?.find((b) => b.key === buildingCard.key) ?? buildingCard}
              // A tapped place: its own listings, and no building to name.
              unitsUrl={buildingCard.at ? placeUrl(buildingCard.at) : undefined}
              approx={buildingCard.approx}
              logos={logos}
              width={Math.min(360, (mapRef.current?.clientWidth ?? 360) - 24)}
              feedParams={feedParams}
              onOpenListing={(l) => { closeBuildingCard(); activateCard(l) }}
              onSeeAll={buildingCard.at
                // Everything on this place and up to 200 m around it, exact or an area's centre, in the list (map-area.ts); the map stays.
                ? (onSearchArea && buildingCard.count > 12 ? () => {
                  const at = buildingCard.at!.flatMap((a) => parseAt(a) ?? [])
                  const [n, so, e, w] = [Math.max(...at.map((p) => p.lat)), Math.min(...at.map((p) => p.lat)), Math.max(...at.map((p) => p.lng)), Math.min(...at.map((p) => p.lng))]
                  const c = { lat: (n + so) / 2, lng: (e + w) / 2 }
                  // The places' own box and 50 m around it, never under the search's 200 m.
                  const area = searchAreaOf({ ...c, halfHeightKm: haversineKm(c, { ...c, lat: n }) + 0.05, halfWidthKm: haversineKm(c, { ...c, lng: e }) + 0.05 })
                  if (!area) return
                  closeBuildingCard()
                  ownAreaRef.current = `${area.lat},${area.lng},${area.radiusKm}`
                  onSearchArea(area)
                  // On a phone the list is under the map.
                  if (!listIsBeside() && mapRef.current) window.scrollBy({ top: mapRef.current.getBoundingClientRect().bottom - 140, behavior: scrollBehavior() })
                } : undefined)
                : (id) => { closeBuildingCard(); if (id) onPinOpen?.(id) }}
            />
          </div>
        </div>
      )}
      {card && cardPos && (
        <div
          className="absolute z-[1100] pointer-events-none"
          style={{
            left: cardPos.x,
            top: cardPos.centered ? cardPos.y : cardPos.above ? cardPos.y - 14 : cardPos.y + 14,
            transform: cardPos.centered
              ? 'translate(-50%, -50%)'
              : cardPos.above
                ? 'translate(-50%, -100%)'
                : 'translate(-50%, 0)',
          }}
        >
          <div
            onMouseEnter={cancelClose}
            onMouseLeave={scheduleClose}
            className={cn(
              'pointer-events-auto relative overflow-hidden rounded-2xl bg-popover shadow-pop duration-150 ease-out animate-in fade-in zoom-in-95',
              cardPos.centered ? 'origin-center' : cardPos.above ? 'origin-bottom' : 'origin-top',
            )}
            style={{ width: cardDims().w }}
          >
            {cardDims().compact ? (
              // Short map (listing detail) → slim horizontal card: thumb + title + price
              // + a close ✕. Fits within a ~260px-tall map without dwarfing it.
              <div className="flex items-center gap-2.5 p-2">
                <Button asChild variant="bare" size="none" className="rounded-2xl flex min-w-0 flex-1 items-center justify-start gap-2.5 whitespace-normal text-left font-normal cursor-pointer active:scale-100">
                  <a href={`/listings/${card.id}`} draggable={false} onClick={(e) => { if (!isPlainClick(e)) return; e.preventDefault(); activateCard(card) }}>
                    <span className="relative h-11 w-11 shrink-0 overflow-hidden rounded-lg bg-tint">
                      {card.images[0] && (
                        <Image src={card.images[0]} alt="" fill sizes="44px" quality={60} unoptimized={isMockImageUrl(card.images[0]) || undefined} className="object-cover" />
                      )}
                    </span>
                    <span className="min-w-0 flex-1">
                      {/* Same order as <ListingCard>: price → one-line title (owner, 2026-09-13). */}
                      <Price native compact compactAbove={cardCompactAbove(card)} shortUnit price={card.price} currency={card.currency} priceUnit={card.priceUnit} listingType={card.listingType} linked={card.isPartnerBooking} className="block text-sm leading-tight" />
                      <span className="block truncate text-xs text-foreground"><LocalizedText text={card.title} vi={card.titleVi} i18n={card.titleI18n} fresh={mayHaveSavedRow(card.postedAt, card.sellerId)} /></span>
                      <span className="mt-0.5 block"><MapTravel to={coordsOf(card)} userLoc={userLoc} state={locState} onRequest={requestLoc} compact /></span>
                    </span>
                  </a>
                </Button>
                {/* No trust number on a browse surface (owner, 2026-11-10; listing-card.tsx has the note): the partner plate only. */}
                {card.seller.officialPartner && <PartnerBadge asLink={false} className="shrink-0" />}
                <MapsDirectionsButton to={coordsOf(card)} className="h-8 w-8 shrink-0" />
              </div>
            ) : (
              <>
                {/* Favorite only — no ✕. Desktop closes on hover-out; mobile closes on
                    a tap outside the card (map background → closeCard). */}
                <div className="absolute right-2 top-2 z-10 flex items-center gap-1.5">
                  <IconButton
                    size="sm"
                    variant="overlay"
                    tapTarget={false}
                    onClick={(e) => { e.stopPropagation(); toggle(card.id) }}
                    // Constant name + `aria-pressed` = the ARIA toggle pattern; see the note on
                    // listing-card.tsx's heart for why the label used to flip and no longer does.
                    aria-label={tr('Save listing', 'Lưu tin')}
                    aria-pressed={isFavorite(card.id)}
                    className="transition-transform hover:scale-110 active:scale-[0.96]"
                  >
                    {/* h-5 + the same overlay fill pair as the grid card's heart — one
                        save affordance, byte-identical across grid / map (icon ladder §4).
                        ⚠️ `aria-pressed` IS LOAD-BEARING, NOT JUST A11Y. The saved heart here used
                        to paint RED OUTLINE while every other card painted RED BOLD, on a
                        byte-identical className — because the Outline→Bold swap is a CSS rule in
                        globals.css keyed on the ANCESTOR control's selection state, and this button
                        declared none. So `.i-on` (the Bold layer) stayed at opacity 0 and
                        `text-destructive` merely recoloured the Outline layer underneath. The label
                        moved from state wording ("Saved") to action wording to match the other
                        hearts: with aria-pressed set, a state label reads as "Saved, pressed". */}
                    {/* ⚠️ `variant="overlay"` SUPPLIES THE PLATE AND THE INK — owner, 2026-08-29:
                        "images on the map too icons need plate". This heart sits on a listing photo
                        exactly as the grid card's does, and it previously relied on `text-white`
                        plus a shadow, which is invisible on a white product shot (measured on the
                        PDP: contrast 0). Since 2026-11-14 the plate is white with an ink glyph in both
                        themes (owner-approved, cook r05). Only the SAVED state keeps its own red,
                        `text-saved` (#d92d4a, 4.75:1 on the white plate; owner-approved 2026-11-14). */}
                    <Heart className={cn('icon-own-ink h-5 w-5 transition-colors', isFavorite(card.id)
              ? 'fill-current text-saved'
              : 'fill-none')} />
                  </IconButton>
                </div>
                <Button asChild variant="bare" size="none" className="rounded-2xl block w-full whitespace-normal text-left font-normal cursor-pointer active:scale-100">
                  <a href={`/listings/${card.id}`} draggable={false} onClick={(e) => { if (!isPlainClick(e)) return; e.preventDefault(); activateCard(card) }}>
                    <div className="relative aspect-square w-full bg-tint">
                      {card.images[0] && (
                        <Image src={card.images[0]} alt="" fill sizes="280px" quality={60} unoptimized={isMockImageUrl(card.images[0]) || undefined} className="object-cover" />
                      )}
                      <ImageMark src={card.images[0]} />
                    </div>
                    {/* Same shape as <ListingCard>: price → one-line title → location, with the trust
                        chip closing the location line (owner, 2026-09-13). The price is the STORED đồng
                        amount, as on the cards and the pin — see pinLabel. */}
                    <div className="flex flex-col gap-0.5 p-3 pb-1.5">
                      <Price native compact compactAbove={cardCompactAbove(card)} shortUnit price={card.price} currency={card.currency} priceUnit={card.priceUnit} listingType={card.listingType} linked={card.isPartnerBooking} className="text-lg leading-tight" />
                      <p className="truncate text-sm leading-snug text-foreground"><LocalizedText text={card.title} vi={card.titleVi} i18n={card.titleI18n} fresh={mayHaveSavedRow(card.postedAt, card.sellerId)} /></p>
                      <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
                        <span className="min-w-0 flex-1 truncate"><PopupPlace district={card.district} location={card.location} /></span>
                        {/* PARTNER REPLACES TRUST, as on the card — a partner must read the same one tap later.
                            And a REFERENCE listing (portal import, linked job) shows neither, as on the card:
                            eno.vn never rated its source. Since 2026-10-01 nor does any unrated storefront
                            (no owner, not a partner) — cardHidesTrust is the card's own rule. */}
                        {/* …and since 2026-11-10 no trust number on any browse surface (owner; listing-card.tsx has the note). */}
                        {card.seller.officialPartner && <PartnerBadge asLink={false} className="shrink-0" />}
                      </div>
                    </div>
                  </a>
                </Button>
                {/* Travel estimate — separate tap target, below the open-listing button.
                    The Google Maps directions FAB floats in the card's bottom-right corner
                    (opposite the favorite heart), clear of the short estimate text. */}
                <div className="px-3 pb-3 pr-12">
                  <MapTravel to={coordsOf(card)} userLoc={userLoc} state={locState} onRequest={requestLoc} />
                </div>
                <MapsDirectionsButton to={coordsOf(card)} className="absolute bottom-2.5 right-2.5 z-10 h-9 w-9" />
              </>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
