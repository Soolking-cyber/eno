'use client'

import { useCallback, useEffect, useRef, useState } from 'react'
import Link from 'next/link'
import { useLanguage } from '@/context/language-context'
import { IS_MARKETPLACE } from '@/lib/edition'
import { hasAdsenseConsent, isNativeContext } from '@/lib/consent'
import { inAppSheetDocument } from '@/lib/app-review-gates'
import { ADSENSE_CLIENT, ADSENSE_SCRIPT_SRC, ADSENSE_SLOTS, adsenseTestMode, appShowsAds, type AdSenseSlotKind } from '@/lib/adsense'
import { cn } from '@/lib/utils'

/**
 * ONE GOOGLE ADSENSE SLOT (src/lib/adsense.ts has the owner's decisions and the account set-up).
 *
 * ⛔ THE BOX NEVER CHANGES SIZE. Its size is fixed per screen width in CSS before Google is asked (300×250 on a phone;
 * the feed row 468×60 from `md`, 728×90 from `xl`, the inline slot 336×280 from `sm`), and whatever fills it — nothing yet, eno's panel, or
 * Google's ad — fills that same box. So no slot can move the page (CLS), and the feed's full-width row keeps every
 * listing row full (E-ORPHAN, listings-explorer.tsx).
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
 * leaves the page, and globals.css hides the slot before paint (`native-noads-hidden`). On the server, which cannot know,
 * the box is empty too. eno's "Advertise on eno.vn" panel fills the box only when Google answers `unfilled`
 * or its tag fails to load.
 *
 * ⛔ ONE PUSH PER <ins>, EVER: a second push into a filled slot throws, and a request without a user action is invalid
 * traffic. The <ins> mounts once per slot and is never re-keyed by the feed (its row has its own key there).
 * ⛔ NO TIMEOUT FALLBACK: hiding an <ins> that can still fill would be a hidden impression. eno's panel replaces it only
 * when Google answers `unfilled` or the script fails to load.
 */

const BOX: Record<AdSenseSlotKind, string> = {
  // 468×60 from md, 728×90 only from xl: a category page's grid at 1024–1279px can be narrower than 728 (commit gate 2026-11-29).
  feed: 'w-[300px] h-[250px] md:w-[468px] md:h-[60px] xl:w-[728px] xl:h-[90px]',
  inline: 'w-[300px] h-[250px] sm:w-[336px] sm:h-[280px]',
}

type State = 'pending' | 'ads' | 'house'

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

function AdUnit({ kind, onHouse }: { kind: AdSenseSlotKind; onHouse: () => void }) {
  const ref = useRef<HTMLModElement | null>(null)
  const pushed = useRef(false)

  useEffect(() => {
    const ins = ref.current
    if (!ins) return
    let alive = true
    // Google marks the slot `data-ad-status="unfilled"` when it has no ad: eno's panel takes the box instead.
    const obs = new MutationObserver(() => { if (ins.getAttribute('data-ad-status') === 'unfilled') onHouse() })
    obs.observe(ins, { attributes: true, attributeFilter: ['data-ad-status'] })
    loadAdsense().then((ok) => {
      if (!alive) return
      if (!ok) { onHouse(); return }
      if (pushed.current || ins.getAttribute('data-adsbygoogle-status')) return
      pushed.current = true
      try { (window.adsbygoogle = window.adsbygoogle || []).push({}) } catch { onHouse() }
    })
    return () => { alive = false; obs.disconnect() }
  }, [onHouse])

  return (
    <ins
      ref={ref}
      className={cn('adsbygoogle inline-block', BOX[kind])}
      data-ad-client={ADSENSE_CLIENT}
      data-ad-slot={ADSENSE_SLOTS[kind]}
      data-adtest={typeof location !== 'undefined' && adsenseTestMode(location.hostname) ? 'on' : undefined}
    />
  )
}

function HousePanel({ kind }: { kind: AdSenseSlotKind }) {
  const { tr } = useLanguage()
  return (
    <div className={cn('flex items-center justify-center gap-3 rounded-lg bg-tint text-center', BOX[kind], kind === 'feed' ? 'flex-col p-4 md:flex-row md:px-4 md:py-2 md:text-left' : 'flex-col p-4')}>
      <div className="min-w-0">
        <p className="text-t-card font-semibold text-foreground">{tr('Advertise on eno.vn', 'Quảng cáo trên eno.vn')}</p>
        {/* Not in the 60px-high feed box (md to xl): one line of title and the link fit there, two lines of text do not. */}
        <p className={cn('mt-1 text-t-meta text-muted-foreground', kind === 'feed' && 'md:hidden xl:block')}>{tr('Reach expats and locals across Vietnam.', 'Tiếp cận người nước ngoài và người Việt trên khắp Việt Nam.')}</p>
      </div>
      <Link href="/dashboard/ads" className="shrink-0 text-t-meta font-semibold text-accent-foreground hover:underline">
        {tr('Create an ad', 'Tạo quảng cáo')}
      </Link>
    </div>
  )
}

/** The label and the box's content — only after mount: they need the reader's language (useLanguage) and the app check. */
function SlotInner({ kind, onLabel }: { kind: AdSenseSlotKind; onLabel: (label: string) => void }) {
  const { tr } = useLanguage()
  const [state, setState] = useState<State>('pending')
  const toHouse = useCallback(() => setState('house'), [])
  const label = tr('Advertisement', 'Quảng cáo')
  useEffect(() => { onLabel(label) }, [label, onLabel])
  // An app context that has not registered this web view with Google (an older build, a sheet) stays 'pending' — an empty,
  // hidden box, and no request to Google. A registered build gets ads like the website, always non-personalised there.
  // ⛔ AN AUTOMATED BROWSER (Playwright e2e, capture scripts, our own checks: navigator.webdriver) NEVER ASKS GOOGLE: since ads
  // reach every visitor, any such run against eno.vn would be invalid traffic on the account. eno's panel stands in.
  // ⛔ A PAGE THAT ASKED GOOGLE FOR PERSONALISED ADS KEEPS THAT SETTING UNTIL A FULL LOAD (commit gate 2026-11-30): after a
  // withdrawal made where no slot was showing (setConsent reloads only a page with slots) or in another tab, a new slot here
  // would still be personalised — eno's panel stands in until the next full load asks for non-personalised ads.
  useEffect(() => {
    if (isNativeContext() && !appShowsAds(navigator.userAgent, inAppSheetDocument())) return
    if (typeof navigator !== 'undefined' && navigator.webdriver) { setState('house'); return }
    setState(window.__enoAdsensePersonalised && !hasAdsenseConsent() ? 'house' : 'ads')
  }, [])
  return (
    <>
      <p data-adsense-state={state} className="h-4 text-t-meta leading-4 text-muted-foreground">{label}</p>
      <div className={cn('flex items-center justify-center', BOX[kind])}>
        {state === 'ads' ? <AdUnit kind={kind} onHouse={toHouse} /> : state === 'house' ? <HousePanel kind={kind} /> : null}
      </div>
    </>
  )
}

export function AdSenseSlot({ kind, className }: { kind: AdSenseSlotKind; className?: string }) {
  // ⛔ THE SERVER DRAWS ONLY THE RESERVED SPACE (the label's line and the box), never words or a decision: the HTML is
  // edge-cached for every reader and language, and the box is the same size whatever fills it after mount.
  const [mounted, setMounted] = useState(false)
  const [label, setLabel] = useState<string | undefined>(undefined)
  useEffect(() => setMounted(true), [])
  if (!IS_MARKETPLACE) return null
  return (
    // `native-noads-hidden`: hidden before paint in every app web view that has not registered with Google's WebView API
    // for Ads (globals.css: html.native without `native-ads`), and SlotInner never asks Google there. No `data-feed-card` / `data-sid` / `.card-root`: this is never a listing to the feed's own code.
    <aside aria-label={label} data-adsense-slot={kind} className={cn('native-noads-hidden flex flex-col items-center gap-1.5', className)}>
      {mounted ? <SlotInner kind={kind} onLabel={setLabel} /> : (
        <>
          <div aria-hidden="true" className="h-4" />
          <div aria-hidden="true" className={BOX[kind]} />
        </>
      )}
    </aside>
  )
}
