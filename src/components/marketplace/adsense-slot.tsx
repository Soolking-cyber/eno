'use client'

import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react'
import Link from 'next/link'
import { useLanguage } from '@/context/language-context'
import { Button } from '@/components/ui/button'
import { GoogleGDisc } from './google-g'
import { IS_MARKETPLACE } from '@/lib/edition'
import { hasAdsenseConsent, isNativeContext } from '@/lib/consent'
import { inAppSheetDocument } from '@/lib/app-review-gates'
import {
  ADSENSE_CLIENT, ADSENSE_NATIVE, ADSENSE_SCRIPT_SRC, ADSENSE_SLOTS, NATIVE_MIN_WIDTH, NO_ADS_EVENT, adsRemoved,
  adsenseTestMode, appShowsAds, isAdLabTool, rowBannerSize, watchNoAds, type NativeShape,
} from '@/lib/adsense'
import { askFavorite, askFavoriteInApp, FAVORITES_PATH, preloadPreferredSource, takeRedirectAnswer } from '@/lib/preferred-source'
import { cn } from '@/lib/utils'

/**
 * ONE GOOGLE ADSENSE SLOT (src/lib/adsense.ts has the owner's decisions and the account set-up).
 *
 * TWO KINDS:
 *   · `inline` — the display unit of the public content pages: on a phone the FULL WIDTH of the page's column at a fixed 280px (owner,
 *     2026-12-18: AdSense's "make your ads full-width on mobile" tip), 336×280 from `sm`, and ONE 728×90 BANNER on the text's own left
 *     edge where the column holds it (INLINE_BOX). Its label line takes the column's width, so "Remove ads" has room for its whole
 *     words; and `side`, the same unit at 300×600 beside a long article on a wide screen.
 *     ⛔ Full width by CSS at a FIXED height, never Google's `data-full-width-responsive` / `data-ad-format="auto"`: those let
 *     Google stretch the ad past the column and pick its height after load, so the page would move (CLS) under the reader.
 *   · `native` — the listing feeds' places (owner, 2026-11-30), in one of two shapes:
 *       `card` — Google's in-feed unit: two cells of a four-column grid (from `lg`), where the product cards beside it set its
 *                height; the whole row below that, with its own height (NATIVE_CARD_H) and, from `sm`, at most 600px wide;
 *       `row`  — a full-width row of a fixed height (the grid's row after page one, and the list view's rows) carrying the
 *                feed display unit as ONE STANDARD BANNER (src/lib/adsense.ts rowBannerSize: 728×90, 468×60 or 320×100;
 *                never 970×90, which went unfilled), centred in its box. ⛔ Never the in-feed unit: that ad is drawn as a card, and a row's box clipped
 *                it (owner's screenshots, 2026-11-30: a blank picture area over a cut-off text strip).
 *     The label line sits inside the slot, above the box; the box takes the rest. Before the push the slot MEASURES its box
 *     and writes the ad's width and height on the <ins> in px — a card's whole box (Google's rules for in-feed ads: the
 *     height is the page's to set, and a fixed-height parent without an explicit height on the <ins> distorts the ad), a
 *     row's banner size. A card under Google's 250px minimum, or a row narrower than a 320px banner, gets eno's panel and is
 *     never pushed.
 *
 * ⛔ THE BOX NEVER CHANGES SIZE. It is reserved in CSS before Google is asked — the inline unit's fixed size, a native row's
 * fixed height, a native card's grid cell — and whatever fills it (nothing yet, eno's panel, or Google's ad) fills that same
 * box. So no slot can move the page (CLS), and a feed's rows stay full (E-ORPHAN, listings-explorer.tsx). The server draws
 * the same space.
 *
 * ⛔ LAZY: GOOGLE'S TAG LOADS ONLY WHEN A SLOT COMES WITHIN ABOUT ONE SCREEN OF THE VIEWPORT (IntersectionObserver,
 * rootMargin 100%). mk1e3-7d measured adsbygoogle.js at ~1–1.3 s of main-thread blocking on the phone home when it loaded at
 * mount; a slot nobody scrolls to now costs nothing, and the ads that are requested are the ones seen (viewability, which
 * Google pays for).
 *
 * ⛔ EVERY WEBSITE VISITOR GETS GOOGLE'S ADS (owner, 2026-11-30: "no need to ask just serve everyone" — replacing
 * 2026-11-29's "Only with Advertising consent"). The Advertising "yes" given to a card that names ads (hasAdsenseConsent)
 * decides only PERSONALISATION: without it the page asks for non-personalised ads (`requestNonPersonalizedAds = 1`, set
 * once per page before the first push), which Google still serves with its own cookies (fraud, frequency, reporting —
 * /privacy says so). A withdrawal after personalised ads loaded reloads the page (src/lib/consent.ts setConsent); a grant
 * takes effect on the next full load.
 * ⛔ IN THE APPS ONLY THROUGH GOOGLE'S WebView API FOR ADS (owner, 2026-11-30: "Same slots as website"): a build that
 * registered its main web view with the Google Mobile Ads SDK says `EnoAds/1` in its user agent (src/lib/adsense.ts
 * appShowsAds); every other app context — older builds, a page sheet, the in-app browser — keeps the box empty, no request
 * leaves the page, and globals.css hides the slot before paint (`native-noads-hidden`); the feed does not draw its two-cell
 * cards there at all (useGoogleAdCells), since a hidden cell would leave a hole in a row. On the server, which cannot know,
 * the box is empty too. eno's "Advertise on eno.vn" panel fills the box only when Google answers `unfilled`, its tag fails
 * to load, the box is too narrow, or the reader is a robot (an automated browser, a lab tool).
 *
 * ⛔ ONE PUSH PER <ins>, EVER: a second push into a filled slot throws, and a request without a user action is invalid
 * traffic. The <ins> mounts once per slot and is never re-keyed by the feed (each ad has its own key there).
 * ⛔ NO TIMEOUT FALLBACK: hiding an <ins> that can still fill would be a hidden impression. eno's panel replaces it only
 * when Google answers `unfilled` or the script fails to load.
 */

/** ⛔ THREE SIZES, BY THE COLUMN'S OWN WIDTH (`@container` on the slot, never the screen's), all reserved before Google is asked (no CLS):
 *    · a phone: the column's full width (AdSense's full-width-on-mobile tip) at a fixed 280px;
 *    · from `sm`: 336×280;
 *    · a column of 728px or more: ONE 728×90 BANNER, its edge on the text's edge (owner, 2027-01-01, a desktop screenshot: "why ads are
 *      not placed nicely"). The 336×280 box stood centred in a 768px column, off every edge of the text, and its label line had no room
 *      for the whole "Remove ads: add eno.vn to Google favorites".
 *  ⛔ `--ad-w` AND `--ad-h` LOCK THE SIZE THE AD WAS REQUESTED AT (AdUnit, at the push) until the next full load: Google sizes an ad
 *  once, so a phone rotated to landscape (past `sm`) or a window resized after that keeps the box at the ad's own size instead of
 *  shrinking under it (commit gate, 2026-12-18); `max-w-full` + the box's `overflow-hidden` cover a column that narrows below it. */
const INLINE_BOX = 'w-[var(--ad-w,100%)] max-w-full h-[var(--ad-h,280px)] sm:w-[var(--ad-w,336px)] sm:@min-[728px]:w-[var(--ad-w,728px)] sm:@min-[728px]:h-[var(--ad-h,90px)]'
/** Its label line: the column's width, at most the widest ad's, so the button has room for its whole words beside a 336px ad too. */
const INLINE_LABEL_W = 'w-full max-w-[728px]'
/** Beside a long article on a wide screen (seo-article.tsx): Google's half page. */
const SIDE_BOX = 'w-[300px] h-[600px]'

/**
 * ⛔ 12px BETWEEN THE LABEL LINE (32px) AND GOOGLE'S BOX (owner's "Remove ads" sits on that line, 2026-12-01): AdSense's placement
 * policy and AdMob's guidance warn against buttons right next to an ad (accidental clicks are invalid clicks), so the button
 * keeps a real margin off the ad and its tap area never grows toward it. The label line (32px) and this gap make 44px.
 */
const LABEL_TO_BOX = 'gap-3'

/**
 * A native card's height on a phone, where it is the grid's whole row and no product card beside it sets one: a product row's
 * height (globals.css guesses a phone card at 50vw + 65px), and never under 294px — the label line's 44px and a 250px box, so
 * the unit can also take Google's 300×250 display ads ("display ads allowed"), its best-paying size on a phone. From `sm` to
 * `lg` (three columns) it is the whole row as well, so it has its own height there too; from `lg` the products set it.
 */
const NATIVE_CARD_H = 'max-sm:h-[max(294px,calc(50vw+65px))] sm:max-lg:h-[294px] lg:min-h-[294px]'

/** A native row's height: the label line's 44px over a box that holds the banner it gets — 320×100 on a phone, at most 90px
 *  tall from `sm`. Exported for the list's reserved rows (listings-explorer.tsx: the next page's reserve holds the rows its ads
 *  will take, at this same height). */
export const NATIVE_ROW_SLOT = 'h-[148px] sm:h-[136px]'
/** A native card's own height classes — exported for the grid's reserved ad card (listings-explorer.tsx: the next page's reserve
 *  holds the card it will bring as ONE placeholder of this same size, not two product cells). */
export const NATIVE_CARD_SLOT = NATIVE_CARD_H

/** The native slot's own reserved size (the label line and the box are laid inside it absolutely, so its content never
 *  sizes it: a card stretches to its grid row from `sm`, a row is exactly its height). */
const NATIVE_SLOT: Record<NativeShape, string> = {
  // `lg:min-h`: a floor if a grid ever gives the card a row of its own from `lg`: never a 0px box, never a label over the next row.
  card: NATIVE_CARD_SLOT,
  row: NATIVE_ROW_SLOT,
}

/** `gone`: Google had no ad and folded the slot away: nothing is drawn. */
type State = 'pending' | 'ads' | 'house' | 'gone'
type Variant = 'inline' | 'side' | NativeShape
/** A box of a fixed size, in CSS. */
const FIXED_BOX: Partial<Record<Variant, string>> = { inline: INLINE_BOX, side: SIDE_BOX }

declare global {
  interface Window {
    adsbygoogle?: unknown[] & { requestNonPersonalizedAds?: number }
    __enoAdsenseLoaded?: boolean
    /** This page asked for personalised ads (read by setConsent: only then does a withdrawal reload it). */
    __enoAdsensePersonalised?: boolean
  }
}

let scriptState: 'idle' | 'loading' | 'loaded' | 'failed' = 'idle'
const scriptWaiters: Array<(ok: boolean) => void> = []

/** Append Google's tag once per page; every slot waits on the same load. */
function loadAdsense(): Promise<boolean> {
  if (scriptState === 'loaded') return Promise.resolve(true)
  if (scriptState === 'failed') return Promise.resolve(false)
  return new Promise((resolve) => {
    scriptWaiters.push(resolve)
    if (scriptState === 'loading') return
    scriptState = 'loading'
    // Once per page, before the first push (Google's rule): personalised only with the Advertising "yes" to a card naming ads.
    const personalised = hasAdsenseConsent()
    const q = (window.adsbygoogle = window.adsbygoogle || [])
    if (!personalised) q.requestNonPersonalizedAds = 1
    window.__enoAdsensePersonalised = personalised
    const s = document.createElement('script')
    s.async = true
    s.src = ADSENSE_SCRIPT_SRC
    s.crossOrigin = 'anonymous'
    const done = (ok: boolean) => {
      scriptState = ok ? 'loaded' : 'failed'
      // Read by setConsent (src/lib/consent.ts): a withdrawal after this reloads the page, so the tag stops for good.
      if (ok) window.__enoAdsenseLoaded = true
      for (const w of scriptWaiters.splice(0)) w(ok)
    }
    s.onload = () => done(true)
    s.onerror = () => done(false)
    document.head.appendChild(s)
  })
}

/** Run `go` once `el` comes within about one screen of the viewport (at once where the browser has no IntersectionObserver). */
function whenNear(el: Element, go: () => void): () => void {
  if (typeof IntersectionObserver === 'undefined') { go(); return () => {} }
  let fired = false
  const io = new IntersectionObserver((entries) => {
    if (fired || !entries.some((e) => e.isIntersecting)) return
    fired = true
    io.disconnect()
    go()
  }, { rootMargin: '100% 0px' })
  io.observe(el)
  return () => io.disconnect()
}

/** Call `go` with the box's size once it has one (width and height above 0): the first ResizeObserver report that does. */
function whenSized(el: Element, go: (w: number, h: number) => void): () => void {
  const read = () => {
    const r = el.getBoundingClientRect()
    return { w: Math.floor(r.width), h: Math.floor(r.height) }
  }
  if (typeof ResizeObserver === 'undefined') {
    const { w, h } = read()
    if (w > 0 && h > 0) go(w, h)
    return () => {}
  }
  let fired = false
  const ro = new ResizeObserver(() => {
    if (fired) return
    const { w, h } = read()
    if (w <= 0 || h <= 0) return
    fired = true
    ro.disconnect()
    go(w, h)
  })
  ro.observe(el)
  return () => ro.disconnect()
}

/** Run `go` when the main thread is idle (within 3 s), or on the next task where the browser has no requestIdleCallback. */
function whenIdle(go: () => void): void {
  if (typeof window.requestIdleCallback === 'function') window.requestIdleCallback(() => go(), { timeout: 3000 })
  else setTimeout(go, 1)
}

function AdUnit({ variant, onHouse, onGone }: { variant: Variant; onHouse: () => void; onGone: () => void }) {
  const ref = useRef<HTMLModElement | null>(null)
  const pushed = useRef(false)
  const inFeed = variant === 'card'
  // A card's in-feed unit follows the theme at mount (light or dark; a later switch keeps the ad that is there).
  const [slot] = useState(() => (FIXED_BOX[variant] ? ADSENSE_SLOTS.inline : variant === 'row' ? ADSENSE_SLOTS.row : document.documentElement.classList.contains('dark') ? ADSENSE_NATIVE.dark : ADSENSE_NATIVE.light))

  useEffect(() => {
    const ins = ref.current
    const box = ins?.parentElement
    if (!ins || !box) return
    let alive = true
    const stops: Array<() => void> = []
    // Google marks the slot `data-ad-status="unfilled"` when it has no ad: eno's panel takes the box instead.
    // ⛔ `unfill-optimized` (support.google.com/adsense/answer/10762946): no ad either, and Google has already folded the slot away, out of
    // the reader's sight. The whole place goes then, never a label and a "Remove ads" button over nothing (owner's screenshot,
    // 2027-01-01: two of them on one page).
    const obs = new MutationObserver(() => {
      const status = ins.getAttribute('data-ad-status')
      if (status === 'unfilled') {
        // eno's panel fits any size: it follows the column again, never the size the ad was asked at.
        const aside = ins.closest<HTMLElement>('[data-adsense-slot]')
        for (const v of ['--ad-w', '--ad-h']) aside?.style.removeProperty(v)
        onHouse()
      }
      else if (status?.startsWith('unfill')) onGone()
    })
    obs.observe(ins, { attributes: true, attributeFilter: ['data-ad-status'] })
    const push = () => {
      loadAdsense().then((ok) => {
        if (!alive) return
        if (!ok) { onHouse(); return }
        if (pushed.current || ins.getAttribute('data-adsbygoogle-status') || adsRemoved()) return
        pushed.current = true
        // The inline slot keeps the width this ad is requested at (INLINE_BOX `--ad-w`): label line and box, on this page.
        if (variant === 'inline') {
          const { width, height } = ins.getBoundingClientRect()
          const w = Math.floor(width), h = Math.floor(height)
          const aside = ins.closest<HTMLElement>('[data-adsense-slot]')
          if (w > 0 && aside) {
            aside.style.setProperty('--ad-w', `${w}px`)
            if (h > 0) aside.style.setProperty('--ad-h', `${h}px`)
          }
        }
        // ⛔ `element`: THIS slot. A bare `push({})` fills the first waiting <ins> in the page's order, which may be another: one still a
        // screen away, or a phone-only row hidden on this width (listings-explorer.tsx adRowSpan), whose ad nobody would see.
        try { (window.adsbygoogle = window.adsbygoogle || []).push({ element: ins }) } catch { onHouse() }
        // "Remove ads" opens Google's one-tap confirmation inside the tap, so its code is ready by then: loaded once a real ad
        // was asked for (never for a robot or a lab tool, which get eno's panel), on the website only, when the page is idle.
        if (!isNativeContext()) whenIdle(preloadPreferredSource)
      })
    }
    stops.push(whenNear(box, () => {
      if (!alive) return
      if (FIXED_BOX[variant]) { push(); return }
      stops.push(whenSized(box, (w, h) => {
        if (!alive) return
        // A row: the widest standard banner its box holds, at that fixed size; none fits (under 320px) → eno's panel.
        // A card: its whole box, and under Google's 250px minimum the in-feed ad does not show → eno's panel. No request either way.
        const size = variant === 'row' ? rowBannerSize(w, h) : w >= NATIVE_MIN_WIDTH ? { w, h } : null
        if (!size) { onHouse(); return }
        ins.style.width = `${size.w}px`
        ins.style.height = `${size.h}px`
        push()
      }))
    }))
    return () => { alive = false; obs.disconnect(); for (const s of stops) s() }
  }, [variant, onHouse, onGone])

  if (inFeed) {
    return (
      <ins
        ref={ref}
        className="adsbygoogle"
        style={{ display: 'block' }}
        data-ad-format="fluid"
        data-ad-layout-key={ADSENSE_NATIVE.layoutKey}
        data-ad-client={ADSENSE_CLIENT}
        data-ad-slot={slot}
        data-adtest={adsenseTestMode(location.hostname) ? 'on' : undefined}
      />
    )
  }
  // A fixed-size display ad: the inline unit's size in CSS, a row's banner size written above before the push.
  return (
    <ins
      ref={ref}
      className={cn('adsbygoogle inline-block', FIXED_BOX[variant])}
      data-ad-client={ADSENSE_CLIENT}
      data-ad-slot={slot}
      data-adtest={adsenseTestMode(location.hostname) ? 'on' : undefined}
    />
  )
}

/** The inline box is a 90px banner where the column holds one (INLINE_BOX): the panel lies on its side there, as in a feed row. */
const PANEL_IN_BANNER = 'sm:@min-[728px]:flex-row sm:@min-[728px]:justify-between sm:@min-[728px]:px-4 sm:@min-[728px]:py-2 sm:@min-[728px]:text-left'

function HousePanel({ variant }: { variant: Variant }) {
  const { tr } = useLanguage()
  const row = variant === 'row'
  return (
    <div className={cn('flex items-center justify-center gap-3 rounded-lg bg-tint', FIXED_BOX[variant] ?? 'size-full', row ? 'justify-between px-4 py-2 text-left' : 'flex-col p-4 text-center', variant === 'inline' && PANEL_IN_BANNER)}>
      <div className="min-w-0">
        <p className="text-t-card font-semibold text-foreground">{tr('Advertise on eno.vn', 'Quảng cáo trên eno.vn')}</p>
        <p className="mt-1 text-t-meta text-muted-foreground">{tr('Reach expats and locals across Vietnam.', 'Tiếp cận người nước ngoài và người Việt trên khắp Việt Nam.')}</p>
      </div>
      <Link href="/dashboard/ads" className="shrink-0 text-t-meta font-semibold text-accent-foreground hover:underline">
        {tr('Create an ad', 'Tạo quảng cáo')}
      </Link>
    </div>
  )
}

/**
 * ⛔ "REMOVE ADS" BESIDE EVERY AD (owner, 2026-12-01: "remove from cookie and put next to every adsense ad and mobi ads in apps …
 * should support all our languages"; 2026-12-03: "make the remove ads button that will pop out nicely primary goal is to make users
 * to add us to google preference"). A brand pill with Google's G on a white disc (2026-12-08: "change the remove ads icon to
 * googles icon so it looks credible"); the apps' ads are these same slots, so one button serves both.
 *   · ON THE LABEL'S LINE, AT ITS END — never a line of its own: the server's Reserve draws the same 32px line, so nothing shifts.
 *     12px off Google's box (LABEL_TO_BOX); its tap area grows 8px UPWARD only, never toward the ad. ⛔ Nothing about it points
 *     at the ad (no arrow, no motion): Google bans drawing attention to ads.
 *   · ONE PILL, THE LONGEST PHRASE THE LINE HOLDS — THE SAME WORDS, SHORTER (owner, 2026-12-08: "make it shorter and fit in
 *     mobile as 1 button", then "'Remove ads via Google' is not the same do it Remove ads: add us to Google <3"):
 *     "Remove ads: add eno.vn to Google favorites" (a feed row, and an article's ad from `sm`), else "Remove ads: add us to Google ♡" (a
 *     phone), else the same in a smaller pill (a 360px phone; owner, 2027-01-01: "the heart version on mobile"), else without the
 *     heart, else "Remove ads" (the 300px side slot). MEASURED (PHRASES), so it holds in every language and at every
 *     width. The accessible name starts with the pill's own words; the title is the whole phrase wherever the pill is shorter.
 *   · ⛔ THE TAP ITSELF REMOVES NOTHING: it opens Google's one-tap confirmation, and the ads go when Google says eno.vn is in the
 *     reader's favorites (src/lib/preferred-source.ts). Google shows its own toast, so we show none.
 *   · Copy keyed `@google-ads` (src/lib/i18n/glossary.ts): "ads" also means listings on a classifieds site.
 */
const LABEL_GAP_PX = 8
const PILL = 'h-8 gap-1.5 px-3 text-t-meta'
const PILL_SMALL = 'h-8 gap-1 px-2 text-[12px] tracking-tight' // design-lint-allow: the whole phrase on a 360px phone (13px does not fit)
const pill = (p: { small?: boolean }) => (p.small ? PILL_SMALL : PILL)

function LabelRow({ label, state, variant }: { label: string; state: State; variant: Variant }) {
  const { tr } = useLanguage()
  const full = tr('Remove ads: add eno.vn to Google favorites', 'Tắt quảng cáo: thêm eno.vn vào mục yêu thích trên Google', 'google-ads')
  // The same words, shorter (owner 2026-12-08: "Remove ads: add us to Google <3 or something like this" — never another phrase
  // such as "via Google"). What the button offers, never a claim that it did it: the tap opens Google's confirmation.
  const us = tr('Remove ads: add us to Google', 'Tắt quảng cáo: thêm eno vào Google', 'google-ads')
  const heart = tr('Remove ads: add us to Google ♡', 'Tắt quảng cáo: thêm eno vào Google ♡', 'google-ads')
  const short = tr('Remove ads', 'Tắt quảng cáo', 'google-ads')
  /** Longest first; the last always fits (it truncates). Each name starts with the pill's own words (WCAG 2.5.3 Label in
   *  Name: the heart is a symbol, so "add us to Google" is the heart pill's name too). */
  const PHRASES = [
    { key: 'full', text: full, name: full },
    { key: 'heart', text: heart, name: us },
    // The heart's words in a smaller pill, for the narrowest phones (owner, 2027-01-01: "the heart version on mobile").
    { key: 'heart-small', text: heart, name: us, small: true },
    { key: 'us', text: us, name: us, small: true },
    { key: 'short', text: short, name: full },
  ] satisfies Array<{ key: string; text: string; name: string; small?: boolean }>
  const offer = state !== 'pending'
  const row = useRef<HTMLDivElement | null>(null)
  const name = useRef<HTMLParagraphElement | null>(null)
  /** The longer pills, measured off-screen (the last needs no measuring). */
  const wholes = useRef<Array<HTMLSpanElement | null>>([])
  const [pick, setPick] = useState(0)
  useLayoutEffect(() => {
    const r = row.current, n = name.current, ws = wholes.current.slice(0, PHRASES.length - 1)
    if (!offer || !r || !n || ws.length < PHRASES.length - 1 || ws.some((w) => !w)) return
    const measure = () => {
      const cs = getComputedStyle(r)
      const room = r.clientWidth - (parseFloat(cs.paddingLeft) || 0) - (parseFloat(cs.paddingRight) || 0)
      // A row with no width yet (hidden, not laid out) decides nothing.
      if (room <= 0) return
      const before = Math.ceil(n.getBoundingClientRect().width) + LABEL_GAP_PX
      const i = ws.findIndex((w) => before + Math.ceil(w!.getBoundingClientRect().width) <= room)
      setPick(i === -1 ? PHRASES.length - 1 : i)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    // The row (a rotation, a resize) and the phrases themselves (the web font arriving, a language swap).
    const ro = new ResizeObserver(measure)
    ro.observe(r)
    for (const w of ws) ro.observe(w!)
    return () => ro.disconnect()
    // `label` too: the words before the pill (a language swap, the ad vs eno's own panel) change the room it has.
  }, [offer, full, heart, us, label])
  const ask = () => {
    if (isNativeContext()) void askFavoriteInApp()
    // The library is not ready yet (a slow network): the page that asks, in a new tab. This tab hears its yes (watchNoAds).
    else if (!askFavorite()) window.open(FAVORITES_PATH, '_blank', 'noopener')
  }
  const shown = PHRASES[pick]
  return (
    <div ref={row} className={cn('relative flex h-8 shrink-0 items-center justify-between gap-2', variant === 'inline' && INLINE_LABEL_W, variant === 'side' && 'w-[300px]', variant === 'card' && 'sm:px-3')}>
      <p ref={name} data-adsense-state={state} className="shrink-0 text-t-meta leading-4 text-muted-foreground">{label}</p>
      {offer && (
        <>
          <Button
            variant="cta"
            size="none"
            onClick={ask}
            aria-label={shown.name}
            title={pick === 0 ? undefined : full}
            data-remove-ads=""
            data-remove-ads-phrase={shown.key}
            className={cn('relative min-w-0 shrink after:absolute after:inset-x-0 after:-top-2 after:bottom-0 after:content-[\'\']', pill(shown))}
          >
            <GoogleGDisc />
            <span className="truncate">{shown.text}</span>
          </Button>
          {/* The longer pills, measured off-screen in the button's own type (a zero box: it never widens the page). */}
          <span aria-hidden="true" className="pointer-events-none absolute size-0 overflow-hidden">
            {PHRASES.slice(0, -1).map((p, i) => (
              <span key={p.key} ref={(el) => { wholes.current[i] = el }} className={cn('inline-flex items-center whitespace-nowrap font-bold', pill(p))}>
                <span className="size-5 shrink-0" />{p.text}
              </span>
            ))}
          </span>
        </>
      )}
    </div>
  )
}

/** The label and the box's content — only after mount: they need the reader's language (useLanguage) and the app check. */
function SlotInner({ variant, onLabel, onGone }: { variant: Variant; onLabel: (label: string) => void; onGone: () => void }) {
  const { tr } = useLanguage()
  const [state, setState] = useState<State>('pending')
  const toHouse = useCallback(() => setState('house'), [])
  const toGone = useCallback(() => { setState('gone'); onGone() }, [onGone])
  const label = tr('Advertisement', 'Quảng cáo')
  useEffect(() => { onLabel(label) }, [label, onLabel])
  // An app context that has not registered this web view with Google (an older build, a sheet) stays 'pending' — an empty,
  // hidden box, and no request to Google. A registered build gets ads like the website, always non-personalised there.
  // ⛔ AN AUTOMATED BROWSER (Playwright e2e, capture scripts, our own checks: navigator.webdriver) OR A LAB TOOL (Lighthouse,
  // PageSpeed, WebPageTest, GTmetrix: src/lib/adsense.ts isAdLabTool) NEVER ASKS GOOGLE: since ads reach every visitor, any
  // such run against eno.vn would be invalid traffic on the account. eno's panel stands in.
  // ⛔ A PAGE THAT ASKED GOOGLE FOR PERSONALISED ADS KEEPS THAT SETTING UNTIL A FULL LOAD (commit gate 2026-11-30): after a
  // withdrawal made where no slot was showing (setConsent reloads only a page with slots) or in another tab, a new slot here
  // would still be personalised — eno's panel stands in until the next full load asks for non-personalised ads.
  useEffect(() => {
    const decide = () => {
      // ⛔ "Remove ads" chosen (src/lib/adsense.ts NO_ADS_KEY): an empty, hidden box (globals.css) and no request — and a tap
      // on this page takes every showing ad down at once.
      if (adsRemoved()) { setState('pending'); return }
      if (isNativeContext() && !appShowsAds(navigator.userAgent, inAppSheetDocument())) return
      if (navigator.webdriver || isAdLabTool(navigator.userAgent || '')) { setState('house'); return }
      setState(window.__enoAdsensePersonalised && !hasAdsenseConsent() ? 'house' : 'ads')
    }
    // A popup the browser blocked sent this tab to Google: its answer is in the hash, read before Google's library takes it.
    takeRedirectAnswer()
    decide()
    return subscribeNoAds(decide)
  }, [])
  const content = state === 'ads' ? <AdUnit variant={variant} onHouse={toHouse} onGone={toGone} /> : state === 'house' ? <HousePanel variant={variant} /> : null
  return (
    <>
      <LabelRow label={label} state={state} variant={variant} />
      {/* `overflow-hidden` (inline): a column that narrows below the ad's locked width (split screen) clips it rather than
          scrolling the page sideways. */}
      {FIXED_BOX[variant]
        ? <div className={cn('flex items-center justify-center', FIXED_BOX[variant], variant === 'inline' && 'overflow-hidden')}>{content}</div>
        : <div data-adsense-box="" className={cn('min-h-0 w-full flex-1 overflow-hidden', variant === 'row' && state === 'ads' && 'flex items-center justify-center')}>{content}</div>}
    </>
  )
}

/** The reserved space alone: what the server draws, and the first client render. */
function Reserve({ variant }: { variant: Variant }) {
  return (
    <>
      <div aria-hidden="true" className="h-8 shrink-0" />
      <div aria-hidden="true" className={FIXED_BOX[variant] ?? 'min-h-0 w-full flex-1'} />
    </>
  )
}

export type AdSenseSlotProps =
  | { kind: 'inline' | 'side'; className?: string }
  | { kind: 'native'; shape: NativeShape; className?: string }

export function AdSenseSlot(props: AdSenseSlotProps) {
  const { kind, className } = props
  const variant: Variant = props.kind === 'native' ? props.shape : props.kind
  // ⛔ THE SERVER DRAWS ONLY THE RESERVED SPACE (the label's line and the box), never words or a decision: the HTML is
  // edge-cached for every reader and language, and the box is the same size whatever fills it after mount.
  const [mounted, setMounted] = useState(false)
  const [label, setLabel] = useState<string | undefined>(undefined)
  const [gone, setGone] = useState(false)
  const onGone = useCallback(() => setGone(true), [])
  useEffect(() => setMounted(true), [])
  if (!IS_MARKETPLACE || gone) return null
  const inner = mounted ? <SlotInner variant={variant} onLabel={setLabel} onGone={onGone} /> : <Reserve variant={variant} />
  // `@container w-full` (inline): its box takes its size from the column (INLINE_BOX), and a size container needs a width of its own.
  // `native-noads-hidden`: hidden before paint in every app web view that has not registered with Google's WebView API
  // for Ads (globals.css: html.native without `native-ads`), and SlotInner never asks Google there. No `data-feed-card` /
  // `data-sid` / `.card-root`: this is never a listing to the feed's own code.
  if (variant === 'inline' || variant === 'side') {
    return (
      <aside aria-label={label} data-adsense-slot={kind} className={cn('native-noads-hidden flex flex-col', variant === 'inline' ? '@container w-full items-start' : 'items-center', LABEL_TO_BOX, className)}>
        {inner}
      </aside>
    )
  }
  return (
    // The label and the box are laid ABSOLUTELY inside a full-height wrapper: a card's content then never sizes its grid row
    // (the products beside it do), and the wrapper sits inside the slot's padding — the phone grid's padding back onto the
    // 12px gutter (`max-sm:[&>.col-span-full]:px-3`), which an `inset-0` on the slot itself would ignore.
    <aside aria-label={label} data-adsense-slot={kind} data-adsense-shape={variant} className={cn('native-noads-hidden', NATIVE_SLOT[variant], className)}>
      <div className="relative h-full">
        <div className={cn('absolute inset-0 flex flex-col', LABEL_TO_BOX, variant === 'card' && 'sm:max-lg:mx-auto sm:max-lg:max-w-[600px]')}>{inner}</div>
      </div>
    </aside>
  )
}

/** The ads went on this page (Google's yes), here or in another tab (watchNoAds). */
function subscribeNoAds(on: () => void): () => void {
  window.addEventListener(NO_ADS_EVENT, on)
  const unwatch = watchNoAds()
  return () => {
    window.removeEventListener(NO_ADS_EVENT, on)
    unwatch()
  }
}
/** Client: may this page show Google's ads at all? Not in an app web view that never registered with Google (src/lib/adsense.ts
 *  appShowsAds), nor where Google confirmed the reader added eno.vn (adsRemoved). Robots still get the cells (eno's panel fills them), so the
 *  layout is the same for every reader. */
function googleAdsHere(): boolean {
  return IS_MARKETPLACE && !adsRemoved() && (!isNativeContext() || appShowsAds(navigator.userAgent, inAppSheetDocument()))
}
const serverAdsHere = () => IS_MARKETPLACE

/**
 * May the feed draw Google's ad cells here? ⛔ The feed's two-cell ad cards would leave a hole in a row where the slot is
 * hidden (an app build without Google's WebView API for Ads), so the feed draws none there. useSyncExternalStore so the
 * hydrating render is the server's (which cannot know) and the client's answer follows at once; nothing it gates is in the
 * server's HTML but the full-width row after page one, which is hidden there anyway.
 */
export function useGoogleAdCells(): boolean {
  return useSyncExternalStore(subscribeNoAds, googleAdsHere, serverAdsHere)
}
