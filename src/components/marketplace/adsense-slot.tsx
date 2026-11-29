'use client'

import { useCallback, useEffect, useRef, useState } from 'react'
import Link from 'next/link'
import { useLanguage } from '@/context/language-context'
import { IS_MARKETPLACE } from '@/lib/edition'
import { hasAdsenseConsent } from '@/lib/consent'
import { ADSENSE_CLIENT, ADSENSE_SCRIPT_SRC, ADSENSE_SLOTS, adsenseTestMode, type AdSenseSlotKind } from '@/lib/adsense'
import { cn } from '@/lib/utils'

/**
 * ONE GOOGLE ADSENSE SLOT (src/lib/adsense.ts has the owner's decisions and the account set-up).
 *
 * ⛔ THE BOX NEVER CHANGES SIZE. Its size is fixed per screen width in CSS before Google is asked (300×250 on a phone;
 * the feed row 468×60 from `md`, 728×90 from `xl`, the inline slot 336×280 from `sm`), and whatever fills it — nothing yet, eno's panel, or
 * Google's ad — fills that same box. So no slot can move the page (CLS), and the feed's full-width row keeps every
 * listing row full (E-ORPHAN, listings-explorer.tsx).
 *
 * ⛔ GOOGLE'S TAG LOADS ONLY WITH THE ADVERTISING "YES" GIVEN TO A CARD THAT NAMES ADS (hasAdsenseConsent). Without it —
 * and in the native apps, which force Advertising off, and on the server, which cannot know — the box shows eno's own
 * "Advertise on eno.vn" panel and no request leaves the page. A withdrawal (`eno:consent`) takes the ad out at once.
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
  interface Window { adsbygoogle?: unknown[]; __enoAdsenseLoaded?: boolean }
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

/** The label and the box's content — only after mount: they need the reader's language (useLanguage) and the device's consent. */
function SlotInner({ kind, onLabel }: { kind: AdSenseSlotKind; onLabel: (label: string) => void }) {
  const { tr } = useLanguage()
  const [state, setState] = useState<State>('pending')
  const toHouse = useCallback(() => setState('house'), [])
  const label = tr('Advertisement', 'Quảng cáo')
  useEffect(() => { onLabel(label) }, [label, onLabel])
  useEffect(() => {
    const decide = () => setState(hasAdsenseConsent() ? 'ads' : 'house')
    decide()
    window.addEventListener('eno:consent', decide)
    return () => window.removeEventListener('eno:consent', decide)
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
    // `native-app-hidden`: the apps show no ad slot at all (AdSense may not run in an app's web view; globals.css hides it
    // before paint). No `data-feed-card` / `data-sid` / `.card-root`: this is never a listing to the feed's own code.
    <aside aria-label={label} data-adsense-slot={kind} className={cn('native-app-hidden flex flex-col items-center gap-1.5', className)}>
      {mounted ? <SlotInner kind={kind} onLabel={setLabel} /> : (
        <>
          <div aria-hidden="true" className="h-4" />
          <div aria-hidden="true" className={BOX[kind]} />
        </>
      )}
    </aside>
  )
}
