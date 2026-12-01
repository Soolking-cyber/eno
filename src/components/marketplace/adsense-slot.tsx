'use client'

import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from 'react'
import Link from 'next/link'
import { useLanguage } from '@/context/language-context'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { IS_MARKETPLACE } from '@/lib/edition'
import { hasAdsenseConsent, isNativeContext } from '@/lib/consent'
import { inAppSheetDocument } from '@/lib/app-review-gates'
import {
  ADSENSE_CLIENT, ADSENSE_NATIVE, ADSENSE_SCRIPT_SRC, ADSENSE_SLOTS, NATIVE_MIN_WIDTH, NO_ADS_EVENT, PREFERRED_SOURCE_URL, adsRemoved,
  adsenseTestMode, appShowsAds, isAdLabTool, removeAds, restoreAds, rowBannerSize, type NativeShape,
} from '@/lib/adsense'
import { addPreferredSourceNow, preloadPreferredSource } from '@/lib/preferred-source'
import { openExternal } from '@/lib/native-browser'
import { cn } from '@/lib/utils'

/**
 * ONE GOOGLE ADSENSE SLOT (src/lib/adsense.ts has the owner's decisions and the account set-up).
 *
 * TWO KINDS:
 *   · `inline` — the fixed-size display unit of the public content pages: 300×250 on a phone, 336×280 from `sm`.
 *   · `native` — the listing feeds' places (owner, 2026-11-30), in one of two shapes:
 *       `card` — Google's in-feed unit, a grid item two cells wide (`col-span-full sm:col-span-2` at the explorer): its grid
 *                row, whose height the product cards beside it set, gives it its height from `sm`; on a phone it is the whole
 *                row and has its own height, a product row's (NATIVE_CARD_PHONE_H);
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

const INLINE_BOX = 'w-[300px] h-[250px] sm:w-[336px] sm:h-[280px]'

/**
 * ⛔ 12px BETWEEN THE LABEL LINE AND GOOGLE'S BOX (owner's "Remove ads" sits on that line, 2026-12-01): AdSense's placement
 * policy and AdMob's guidance warn against buttons right next to an ad (accidental clicks are invalid clicks), so the button
 * keeps a real margin off the ad and its tap area never grows toward it. The label line (16px) and this gap make 28px.
 */
const LABEL_TO_BOX = 'gap-3'

/**
 * A native card's height on a phone, where it is the grid's whole row and no product card beside it sets one: a product row's
 * height (globals.css guesses a phone card at 50vw + 65px), and never under 278px — the label line's 28px and a 250px box, so
 * the unit can also take Google's 300×250 display ads ("display ads allowed"), its best-paying size on a phone.
 */
const NATIVE_CARD_PHONE_H = 'max-sm:h-[max(278px,calc(50vw+65px))]'

/** A native row's height: the label line's 28px over a box that holds the banner it gets — 320×100 on a phone, at most 90px
 *  tall from `sm`. Exported for the list's reserved rows (listings-explorer.tsx: the next page's reserve holds the rows its ads
 *  will take, at this same height). */
export const NATIVE_ROW_SLOT = 'h-[132px] sm:h-[120px]'
/** A native card's own height classes — exported for the grid's reserved ad card (listings-explorer.tsx: the next page's reserve
 *  holds the card it will bring as ONE placeholder of this same size, not two product cells). */
export const NATIVE_CARD_SLOT = `${NATIVE_CARD_PHONE_H} sm:min-h-[278px]`

/** The native slot's own reserved size (the label line and the box are laid inside it absolutely, so its content never
 *  sizes it: a card stretches to its grid row from `sm`, a row is exactly its height). */
const NATIVE_SLOT: Record<NativeShape, string> = {
  // `sm:min-h-[278px]`: a floor if a grid ever gives the card a row of its own from `sm` (every grid is 3+ columns there
  // today, so its neighbours set the height — commit gate 2026-11-30): never a 0px box, never a label over the next row.
  card: NATIVE_CARD_SLOT,
  row: NATIVE_ROW_SLOT,
}

type State = 'pending' | 'ads' | 'house'
type Variant = 'inline' | NativeShape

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

function AdUnit({ variant, onHouse }: { variant: Variant; onHouse: () => void }) {
  const ref = useRef<HTMLModElement | null>(null)
  const pushed = useRef(false)
  const inFeed = variant === 'card'
  // A card's in-feed unit follows the theme at mount (light or dark; a later switch keeps the ad that is there).
  const [slot] = useState(() => (variant === 'inline' ? ADSENSE_SLOTS.inline : variant === 'row' ? ADSENSE_SLOTS.row : document.documentElement.classList.contains('dark') ? ADSENSE_NATIVE.dark : ADSENSE_NATIVE.light))

  useEffect(() => {
    const ins = ref.current
    const box = ins?.parentElement
    if (!ins || !box) return
    let alive = true
    const stops: Array<() => void> = []
    // Google marks the slot `data-ad-status="unfilled"` when it has no ad: eno's panel takes the box instead.
    const obs = new MutationObserver(() => { if (ins.getAttribute('data-ad-status') === 'unfilled') onHouse() })
    obs.observe(ins, { attributes: true, attributeFilter: ['data-ad-status'] })
    const push = () => {
      loadAdsense().then((ok) => {
        if (!alive) return
        if (!ok) { onHouse(); return }
        if (pushed.current || ins.getAttribute('data-adsbygoogle-status') || adsRemoved()) return
        pushed.current = true
        try { (window.adsbygoogle = window.adsbygoogle || []).push({}) } catch { onHouse() }
        // "Remove ads" opens Google's one-tap confirmation inside the tap, so its code is ready by then: loaded once a real ad
        // was asked for (never for a robot or a lab tool, which get eno's panel), on the website only, when the page is idle.
        if (!isNativeContext()) whenIdle(preloadPreferredSource)
      })
    }
    stops.push(whenNear(box, () => {
      if (!alive) return
      if (variant === 'inline') { push(); return }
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
  }, [variant, onHouse])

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
      className={cn('adsbygoogle inline-block', variant === 'inline' && INLINE_BOX)}
      data-ad-client={ADSENSE_CLIENT}
      data-ad-slot={slot}
      data-adtest={adsenseTestMode(location.hostname) ? 'on' : undefined}
    />
  )
}

function HousePanel({ variant }: { variant: Variant }) {
  const { tr } = useLanguage()
  const row = variant === 'row'
  return (
    <div className={cn('flex items-center justify-center gap-3 rounded-lg bg-tint', variant === 'inline' ? INLINE_BOX : 'size-full', row ? 'justify-between px-4 py-2 text-left' : 'flex-col p-4 text-center')}>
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
 * ⛔ "REMOVE ADS" BESIDE EVERY AD (owner, 2026-12-01: "the tick in cookie that removes ad, remove from cookie and put next to
 * every adsense ad and mobi ads in apps as a button that says remove ads — prefer eno.vn on Google … professional looking …
 * should support all our languages"). It replaced the cookie card's "No ads" tick. The apps' ads are these same slots in the
 * registered web view, so one button serves both.
 *   · ON THE LABEL'S LINE, AT ITS END — never a line of its own: the server's Reserve draws the same 16px line, so nothing
 *     shifts. 12px off Google's box (LABEL_TO_BOX); its tap area grows to 24px UPWARD only (8px, into the feed's ≥12px row
 *     gap or the space above an inline slot), never toward the ad.
 *   · The whole phrase where the line holds it, "Remove ads" alone where it does not — MEASURED, not guessed, so it holds in
 *     every language and at every slot width (and anything longer still is cut with an ellipsis, never spilled). The
 *     accessible name is always the whole phrase.
 *   · One tap removes Google's ads in this browser or app at once (src/lib/adsense.ts removeAds — an honour system: Google
 *     reports nothing back) and opens Google's preferred-source flow for eno.vn: its own one-tap confirmation on the website
 *     (src/lib/preferred-source.ts; the reader stays on eno.vn), its page in the apps' in-app browser. A short "Ads removed ·
 *     Undo" toast takes back a tap made by mistake (restoreAds); there is no other way back but clearing the site's data.
 *   · Copy keyed `@google-ads` (src/lib/i18n/glossary.ts): "ads" also means listings on a classifieds site.
 */
const LABEL_GAP_PX = 12

function LabelRow({ label, state, variant }: { label: string; state: State; variant: Variant }) {
  const { tr } = useLanguage()
  const full = tr('Remove ads — prefer eno.vn on Google', 'Tắt quảng cáo — ưu tiên eno.vn trên Google', 'google-ads')
  const short = tr('Remove ads', 'Tắt quảng cáo', 'google-ads')
  const removed = tr('Ads removed', 'Đã tắt quảng cáo', 'google-ads')
  const undo = tr('Undo', 'Hoàn tác')
  const offer = state !== 'pending'
  const row = useRef<HTMLDivElement | null>(null)
  const name = useRef<HTMLParagraphElement | null>(null)
  const whole = useRef<HTMLSpanElement | null>(null)
  const [fits, setFits] = useState(true)
  useLayoutEffect(() => {
    const r = row.current, n = name.current, w = whole.current
    if (!offer || !r || !n || !w) return
    const measure = () => {
      const cs = getComputedStyle(r)
      const room = r.clientWidth - (parseFloat(cs.paddingLeft) || 0) - (parseFloat(cs.paddingRight) || 0)
      // A row with no width yet (hidden, not laid out) decides nothing.
      if (room <= 0) return
      setFits(Math.ceil(n.getBoundingClientRect().width) + LABEL_GAP_PX + Math.ceil(w.getBoundingClientRect().width) <= room)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    // The row (a rotation, a resize) and the phrase itself (the web font arriving, a language swap).
    const ro = new ResizeObserver(measure)
    ro.observe(r)
    ro.observe(w)
    return () => ro.disconnect()
  }, [offer, full])
  const remove = () => {
    removeAds()
    const native = isNativeContext()
    // Inside the tap: Google's one-tap confirmation on the website; its page otherwise (the apps: the in-app browser sheet).
    if (native || !addPreferredSourceNow()) void openExternal(PREFERRED_SOURCE_URL)
    // In the apps Google's page covers the screen while a timer would run out under it (commit gate 2026-12-01), so the toast
    // waits there until the reader closes it; on the website, 8 s.
    toast(removed, { action: { label: undo, onClick: restoreAds }, duration: native ? Infinity : 8000 })
  }
  return (
    <div ref={row} className={cn('relative flex h-4 shrink-0 items-center justify-between gap-3', variant === 'inline' && 'w-[300px] sm:w-[336px]', variant === 'card' && 'sm:px-3')}>
      <p ref={name} data-adsense-state={state} className="shrink-0 text-t-meta leading-4 text-muted-foreground">{label}</p>
      {offer && (
        <>
          <Button
            variant="bare"
            size="none"
            onClick={remove}
            aria-label={fits ? undefined : full}
            data-remove-ads=""
            className="relative min-w-0 shrink text-t-meta font-semibold leading-4 text-accent-foreground hover:underline after:absolute after:inset-x-0 after:-top-2 after:bottom-0 after:content-['']"
          >
            <span className="truncate">{fits ? full : short}</span>
          </Button>
          {/* The whole phrase, measured off-screen in the button's own type (a zero box: it never widens the page). */}
          <span aria-hidden="true" className="pointer-events-none absolute size-0 overflow-hidden">
            <span ref={whole} className="inline-block whitespace-nowrap text-t-meta font-semibold">{full}</span>
          </span>
        </>
      )}
    </div>
  )
}

/** The label and the box's content — only after mount: they need the reader's language (useLanguage) and the app check. */
function SlotInner({ variant, onLabel }: { variant: Variant; onLabel: (label: string) => void }) {
  const { tr } = useLanguage()
  const [state, setState] = useState<State>('pending')
  const toHouse = useCallback(() => setState('house'), [])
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
    decide()
    window.addEventListener(NO_ADS_EVENT, decide)
    return () => window.removeEventListener(NO_ADS_EVENT, decide)
  }, [])
  const content = state === 'ads' ? <AdUnit variant={variant} onHouse={toHouse} /> : state === 'house' ? <HousePanel variant={variant} /> : null
  return (
    <>
      <LabelRow label={label} state={state} variant={variant} />
      {variant === 'inline'
        ? <div className={cn('flex items-center justify-center', INLINE_BOX)}>{content}</div>
        : <div data-adsense-box="" className={cn('min-h-0 w-full flex-1 overflow-hidden', variant === 'row' && state === 'ads' && 'flex items-center justify-center')}>{content}</div>}
    </>
  )
}

/** The reserved space alone: what the server draws, and the first client render. */
function Reserve({ variant }: { variant: Variant }) {
  return (
    <>
      <div aria-hidden="true" className="h-4 shrink-0" />
      <div aria-hidden="true" className={variant === 'inline' ? INLINE_BOX : 'min-h-0 w-full flex-1'} />
    </>
  )
}

export type AdSenseSlotProps =
  | { kind: 'inline'; className?: string }
  | { kind: 'native'; shape: NativeShape; className?: string }

export function AdSenseSlot(props: AdSenseSlotProps) {
  const { kind, className } = props
  const variant: Variant = props.kind === 'native' ? props.shape : 'inline'
  // ⛔ THE SERVER DRAWS ONLY THE RESERVED SPACE (the label's line and the box), never words or a decision: the HTML is
  // edge-cached for every reader and language, and the box is the same size whatever fills it after mount.
  const [mounted, setMounted] = useState(false)
  const [label, setLabel] = useState<string | undefined>(undefined)
  useEffect(() => setMounted(true), [])
  if (!IS_MARKETPLACE) return null
  const inner = mounted ? <SlotInner variant={variant} onLabel={setLabel} /> : <Reserve variant={variant} />
  // `native-noads-hidden`: hidden before paint in every app web view that has not registered with Google's WebView API
  // for Ads (globals.css: html.native without `native-ads`), and SlotInner never asks Google there. No `data-feed-card` /
  // `data-sid` / `.card-root`: this is never a listing to the feed's own code.
  if (variant === 'inline') {
    return (
      <aside aria-label={label} data-adsense-slot={kind} className={cn('native-noads-hidden flex flex-col items-center', LABEL_TO_BOX, className)}>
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
        <div className={cn('absolute inset-0 flex flex-col', LABEL_TO_BOX)}>{inner}</div>
      </div>
    </aside>
  )
}

/** "Remove ads" tapped on this page (another tab's tap takes effect from this tab's next page load: adsense.ts pageNoAds). */
function subscribeNoAds(on: () => void): () => void {
  window.addEventListener(NO_ADS_EVENT, on)
  return () => window.removeEventListener(NO_ADS_EVENT, on)
}
/** Client: may this page show Google's ads at all? Not in an app web view that never registered with Google (src/lib/adsense.ts
 *  appShowsAds), nor where the reader tapped "Remove ads" (adsRemoved). Robots still get the cells (eno's panel fills them), so the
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
