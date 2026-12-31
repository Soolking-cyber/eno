'use client'

import { onUcpHost } from '@/lib/ucp-host'
import { cn } from '@/lib/utils'
import { fillTemplate } from '@/lib/i18n/placeholders'
import { useEffect, useState } from 'react'
import { usePathname } from 'next/navigation'
import { browserContext } from '@/lib/in-app-browser'
import { ArtImage } from '@/components/marketplace/art-image'
import { X } from '@/components/ui/icons'
import { useLanguage } from '@/context/language-context'
import { consentAnswered } from '@/lib/consent'
import { askHidden, askShown, mayAsk, notePageView } from '@/lib/page-asks'
import { isClassroomPath } from '@/lib/classroom/host'
import { isConciergeFramePath } from '@/lib/concierge/client'
import { publicPathname } from '@/lib/lang-variant'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'

// ⚠️ THE STORE LINKS MOVED TO src/lib/app-store-links.ts and this prompt now WAKES UP on Android as
// a side effect: it used to read an unset NEXT_PUBLIC_ANDROID_APP_URL and return early on every
// device, and the shared module falls back to the live Play listing (production v3, 2026-09-15). The
// engagement gate below is unchanged — a returning visitor after 4s, a first-timer after 75s dwell —
// so the prompt is still never a first-load banner. iOS asks too since its listing went live (2026-11-07).
import { ANDROID_APP_URL, IOS_APP_URL, storeOs } from '@/lib/app-store-links'
// ⚠️ BOTH EDITIONS, BY THE OWNER'S DECISION (2026-09-16: "put on both"), taken after they were told the
// published Android build renders eno.forum. The reasoning — and the real fix, an eno.vn build of the
// app — is written out in app-download.tsx; this prompt follows that decision rather than restating it.
const IOS_URL = IOS_APP_URL
const ANDROID_URL = ANDROID_APP_URL

const DISMISS_KEY = 'eno-app-hint-dismissed'
const VISITS_KEY = 'eno-visits'
const SESSION_KEY = 'eno-visit-counted'

/**
 * "Get the eno app" prompt — WEB ONLY, and only when we have a store link for the visitor's phone.
 *
 * Renders NOTHING inside the native Capacitor app (you already have it — window.Capacitor is
 * present) and NOTHING on desktop or when the matching store URL isn't configured yet. On mobile
 * web it points iOS visitors to the App Store and Android visitors to Google Play. Same engagement
 * gating the old add-to-home-screen hint used: returning visitors after a 4s settle, an engaged
 * first-timer after dwell — never a first-load banner. Dismiss (✕) sets a forever flag.
 */
export function InstallHint() {
  const { tr } = useLanguage()
  const [mode, setMode] = useState<'ios' | 'android' | null>(null)
  /**
   * ⛔ NEVER TWO ASKS IN ONE PAGE VIEW (UX3 J7f, 2026-10-05 — src/lib/page-asks.ts): when the timer
   * comes due while the "Join eno" prompt is up, or in a page view it appeared in, the card waits here
   * and shows on the next page the visitor opens. Nothing else about when it asks changes.
   */
  const [due, setDue] = useState<'ios' | 'android' | null>(null)
  const pathname = usePathname()
  /**
   * ⛔ NEVER IN eno CLASSROOM (2026-10-26, found by the 390px check): the classroom is its own app, and this card docked
   * over a practice session's Mic and End buttons. There it neither asks nor shows; a card already due simply waits for
   * the next marketplace page, and one already up comes back there.
   */
  // …nor inside the voice concierge's floating window (its own page in a frame, src/components/concierge).
  const inClassroom = isClassroomPath(pathname) || isConciergeFramePath(publicPathname(pathname))
  useEffect(() => {
    notePageView(pathname)
    if (!due || mode || inClassroom) return
    /**
     * ⛔ ONE INTERRUPTION PER VISIT (owner, 2026-10-18: "one per visit, no floaters" — src/lib/page-asks.ts). `mayAsk`
     * now also says no once the cookie bar or the "Join eno" prompt has had this session. And the card never asks
     * while the cookie consent is UNANSWERED: the bar is then due in this session (it arrives 4s in, the card's own
     * returning-visitor delay too), and the bar is the law's — it would show regardless, making two. A card that
     * cannot ask simply stays due; the next session is its turn.
     */
    let consented = false
    try { consented = consentAnswered() } catch { consented = false }
    if (!consented) return
    if (!mayAsk('install', pathname)) return
    askShown('install', pathname)
    setMode(due)
    setDue(null)
  }, [due, mode, pathname, inClassroom])
  // Off the screen when it goes, however it goes (dismissed, Get, or the provider unmounting).
  useEffect(() => { if (!mode) askHidden('install') }, [mode])
  useEffect(() => () => askHidden('install'), [])

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    try {
      // Inside the native app already — nothing to download. ⚠️ browserContext, not Capacitor alone: the native iOS tabs
      // (EnoNativeTabs) carry no Capacitor bridge, and with no App Store link this card never asked on iOS to find out.
      // …and the pre-paint `native` class too, which the app's page sheet (a frame with no bridge, src/lib/app-sheet.ts)
      // inherits — the same signal that hides the footer and the header's control there (review 2026-11-08, opus).
      if (browserContext() === 'native' || document.documentElement.classList.contains('native')) return
      if (localStorage.getItem(DISMISS_KEY)) return

      // Which store? A desktop has neither, so it gets no card — it has the header's QR panel. (This read
      // `isIOS() ? App Store : Play`, so every desktop was offered Google Play.)
      const os = storeOs(navigator.userAgent || '', navigator.platform || '', navigator.maxTouchPoints || 0)
      if (!os) return
      const ios = os === 'ios'

      // Engagement gate: returning visitor gets it quickly (4s settle); an engaged FIRST-timer
      // earns it by dwell (75s) — never a first-load banner, which burns the one-shot ask.
      let visits = parseInt(localStorage.getItem(VISITS_KEY) || '0', 10) || 0
      if (!sessionStorage.getItem(SESSION_KEY)) {
        visits += 1
        localStorage.setItem(VISITS_KEY, String(visits))
        sessionStorage.setItem(SESSION_KEY, '1')
      }
      const delay = visits >= 2 ? 4000 : 75_000
      timer = setTimeout(() => setDue(ios ? 'ios' : 'android'), delay)
    } catch {
      /* storage blocked — silently skip */
    }
    return () => { if (timer) clearTimeout(timer) }
  }, [])

  // Not on ucp.<base> (eno for business): a landing page for shops, not the app to install.
  if (!mode || inClassroom || onUcpHost()) return null
  const url = mode === 'ios' ? IOS_URL : ANDROID_URL

  const dismiss = () => {
    try { localStorage.setItem(DISMISS_KEY, '1') } catch { /* ignore */ }
    setMode(null)
  }

  const store = mode === 'ios' ? tr('the App Store', 'App Store') : tr('Google Play', 'Google Play')

  return (
    <div
      role="dialog"
      aria-label={tr('Get the eno app', 'Tải ứng dụng eno')}
      // 4.5rem tracks <BottomNavSpacer/> — the tab bar's footprint. At the stale 4rem this
      // sat half a rem too low and clipped behind the nav.
      // ⚠️ + 0.5rem AND A FLOATING CARD SINCE THE TAB BAR BECAME A PILL (2026-09-26). This card used to
      // dock flush on the full-width bar — square bottom corners, edge to edge — which read as one sheet
      // with it. Above a 12px-inset pill that shape is a detached slab 4px over it, so it now floats the
      // same way: 12px side gutters (`px-3`), all four corners rounded, the pill's own max-w-sm, and 5rem
      // + inset — the same clearance as the back-to-top / rental-check cluster, i.e. 12px over the pill
      // with no inset (with a home-indicator inset S > 12px the pill rests on S, so the gap is S).
      // `bg-popover`, not `bg-card`: a floating card wears the floating tier (canon §3b) — the pill's own
      // surface — where `--card` IS the canvas and left the card nothing but its shadow in dark mode.
      // `border-foreground/10`: the same 1px edge as the pill, so the two floating surfaces stacked here
      // read as one family — and the edge, not the shadow, is what separates either one on the canvas.
      /**
       * ⛔ (HISTORY) `z-[70]` — ABOVE EVERY FLOATING CONTROL ON A PHONE (owner, 2026-09-18: "make the get eno
       * app popup above all other icons in mobile"). The mobile ladder documented in
       * mobile-ladder.tsx is: header and tab bar at z-40, this hint and the toast at z-50, and the
       * back-to-top / support cluster at z-[60] — which is why a 44px round button was landing ON
       * this card. z-70 puts the card over that cluster while staying under modals, which own the
       * top of the ladder. If a new floating control appears, it goes BELOW this, not beside it.
       * ⛔ AND THE WRAPPER TAKES NO POINTER EVENTS. It is `inset-x-0` — full width — so above the cluster it
       * would swallow taps across the whole row at that height, including the back-to-top button
       * that lives in the same band at `right-4`. Two reviewers caught it: raising a layer is a
       * paint change, but a full-bleed wrapper also moves the hit test. The CARD re-enables them.
       * ⛔ z-[48]: UNDER MODALS, OVER EVERY FLOATING ICON (sweep, 2026-10-22). At z-[70] the card painted over open sheets
       * and dialogs (z-overlay, 50) and took their taps. 48 still clears what the owner asked it to clear on 2026-09-18 —
       * the back-to-top / support cluster now sits on z-fab (45) and the tab bar on z-40 — while every modal and its
       * scrim covers it, so it needs no stand-down for them. (The ladder note above predates z-fab; the numbers here win.)
       * ⛔ AND IT RISES ABOVE A STICKY ACTION BAR: on /post and /teachers/join it sat exactly on the Publish button, so a tap
       * on Publish landed on the card. ui/sticky-action-bar marks <html> while a bar is mounted and publishes its height
       * (design-lint: no document-level :has()); the card then floats over the bar — never hidden, so a listing page (its
       * Chat bar) still makes the app ask. The keyboard hides it, as it always did.
       */
      className={cn(
        'pointer-events-none fixed inset-x-0 bottom-[calc(5rem+env(safe-area-inset-bottom))] z-[48] px-3 pc:bottom-4 lg:px-4',
        // Clears the bar's TOP (its offset + height, published by the bar) — on a phone only: `pc` keeps its 1rem.
        '[html[data-sticky-action-bar]_&]:bottom-[calc(max(5rem,var(--sticky-action-bar-clear,9rem)+0.75rem)+env(safe-area-inset-bottom))]',
        'pc:[html[data-sticky-action-bar]_&]:bottom-4',
        '[html.kb-open_&]:hidden',
      )}
    >
      {/* `data-mascot-clear`: the walking helper stands above this card (concierge/mascot-helper-body.tsx BARS). */}
      <div data-mascot-clear="" className="pointer-events-auto mx-auto flex w-full max-w-sm items-center gap-3 rounded-2xl border border-foreground/10 bg-popover p-3.5 shadow-overlay animate-in fade-in slide-in-from-bottom-4 duration-300 ease-out-strong lg:max-w-md">
        {/* ⚠️ A FILE SIZED FOR THIS 40px BOX (3x), NOT /icon-192.png THROUGH next/image. The optimizer
            no longer reads public/ files (image-loader.ts `servedAsIs`), so the 7.9 KB 192px PNG would
            reach the phone as-is; this AVIF is 1,471 B (WebP twin 1,660 B for Safari < 16.4) — the
            size of the 1,437 B AVIF the optimizer used to send a DPR 2+ phone, and closer to the
            source. Regenerated by scripts/brand-icons.sh from the same 192px render.
            ⚠️ `?v=` IS THE CONTENT STAMP OF BOTH FILES (avifOf keeps it on the AVIF twin), and it is
            what buys the year-long `immutable` lane in next.config.ts STAMPABLE_STATIC — unstamped, the
            origin sends max-age=0 and Cloudflare's 4h floor applies, where the optimizer URL this
            replaced had 30 days. Redraw either file → bump it; src/lib/asset-stamps.test.ts fails
            until you do and prints the value. */}
        <ArtImage src="/brand/app-icon-120.webp?v=a2e769be" alt="" width={40} height={40} decoding="async" className="h-10 w-10 shrink-0 rounded-xl" />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-bold leading-tight text-foreground">
            {tr('Get the eno app', 'Tải ứng dụng eno')}
          </p>
          <p className="mt-0.5 text-xs leading-snug text-muted-foreground">
            {fillTemplate(tr('Faster, with notifications — on {store}', 'Nhanh hơn, có thông báo — trên {store}'), 'Faster, with notifications — on {store}', { store: String(store) })}
          </p>
        </div>
        <Button asChild variant="cta" size="sm" className="shrink-0">
          {/* External store link — new context; rel guards the opener. */}
          <a href={url} target="_blank" rel="noopener noreferrer" onClick={dismiss}>
            {tr('Get', 'Tải')}
          </a>
        </Button>
        <IconButton
          size="sm"
          type="button"
          aria-label={tr('Dismiss', 'Đóng')}
          onClick={dismiss}
          className="text-ink-4 transition-colors hover:bg-muted"
        >
          <X className="h-[33px] w-[33px] shrink-0" />
        </IconButton>
      </div>
    </div>
  )
}
