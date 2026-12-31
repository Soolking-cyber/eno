'use client'

import { useCallback, useEffect, useRef, useState } from 'react'
import { usePathname, useRouter } from 'next/navigation'
import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { useAuth } from '@/context/auth-context'
import { useLanguage } from '@/context/language-context'
import { CloseButton } from '@/components/ui/close-button'
import { publicPathname } from '@/lib/lang-variant'
import { isNativeAppClient, isNativeVoiceClient } from '@/lib/app-review-gates'
import { subscribeAiConsent } from '@/lib/ai-consent'
import { CONCIERGE_FRAME_ATTR } from '@/lib/concierge/frame-head'
import { IS_SERVICES } from '@/lib/edition'
import { moveInPlace } from '@/lib/concierge/move'
import { guideAgain, watchWriting, writingDone } from '@/lib/concierge/stale-page'
import { clearanceStyle, useConsentClearance } from '@/lib/consent-clearance'
import {
  CONCIERGE_ASK_EVENT, CONCIERGE_FRAME_PATH, CONCIERGE_OPEN_EVENT, conciergeAvailable, dropGuideLink, guideLinkAsked,
  helpIsWaiting, isConciergeHiddenPath, openConcierge, resetConciergeKnown, safeConciergeHref, setConciergeAvailable, takePendingOpen, useConciergeAvailable,
  voiceAgreedHere, type ConciergeMessage,
} from '@/lib/concierge/client'

/** How often the page may ask again whether this account may open the window (the server checks every turn anyway). */
const CONFIG_EVERY_MS = 5 * 60_000

/**
 * An app binary built before the guide reached the apps (no `EnoVoice`: no microphone permission or purpose string for it,
 * app-review-gates.ts) — the ✨ stays the text assistant there, without asking. The server refuses it too (config.ts).
 */
const appCannotHear = () => isNativeAppClient() && !isNativeVoiceClient()

// A fixed corner follows the layout viewport. Pinch zoom exposes only part
// of it. Track that smaller rectangle on the open window alone and let CSS
// own normal resizes, display cutouts, the keyboard and the consent bar.
function followZoom(node: HTMLDivElement | null) {
  const view = window.visualViewport
  if (!node || !view) return
  const sync = () => {
    if (view.scale <= 1) {
      if (node.hasAttribute('data-zoomed')) {
        delete node.dataset.zoomed
        for (const key of ['width', 'height', 'right', 'bottom']) node.style.removeProperty(`--zoom-${key}`)
      }
      return
    }
    const { width, height, offsetLeft, offsetTop } = view
    const right = Math.max(0, window.innerWidth - width - offsetLeft)
    const bottom = Math.max(0, window.innerHeight - height - offsetTop)
    if (!node.hasAttribute('data-zoomed')) node.dataset.zoomed = ''
    node.style.setProperty('--zoom-width', `${width}px`)
    node.style.setProperty('--zoom-height', `${height}px`)
    node.style.setProperty('--zoom-right', `${right}px`)
    node.style.setProperty('--zoom-bottom', `${bottom}px`)
  }
  sync()
  view.addEventListener('resize', sync)
  view.addEventListener('scroll', sync)
  return () => {
    view.removeEventListener('resize', sync)
    view.removeEventListener('scroll', sync)
  }
}

/**
 * THE VOICE CONCIERGE'S FLOATING WINDOW — the host, mounted once in providers.tsx (owner, 2026-10-27: "a small square
 * floating window with close button … navigate through app seamlessly"). Tiny on purpose: it ships with every page.
 *
 * The microphone, live listening, audio player and animated portrait run in a same-origin frame (/concierge).
 * Removing it ends their lifetime. The marketplace only loads the small walking sprite and Blood motion module.
 * ⛔ THE FRAME NEVER TOUCHES THIS PAGE: it posts `go` (a path the SERVER built from a validated action) and the host moves
 * the app — the explorer through its own events (it does not watch the URL), any other page through the router. A message
 * counts only from THIS host's frame, from this origin, in the expected shape, and the path is checked again here.
 * Opened by the ✨ "Ask eno AI" buttons for the accounts the switch admits (GET /api/concierge/config); every other account keeps
 * the text assistant, and signed out the mascot offers the sign-in (client.ts askForHelp). Closed by ✕, Escape, an account change, or a page the window never floats over.
 */
export function ConciergeHost() {
  const clearance = useConsentClearance() // the consent bar's reach, on this window only (src/lib/consent-clearance.ts)
  const { user, loading, identityLoaded, accountType, openSignIn } = useAuth()
  const userId = user?.id ?? null
  const pathname = usePathname()
  const router = useRouter()
  const { tr, lang } = useLanguage()
  const [open, setOpen] = useState(false)
  /** The guide is talking: the window's edge lights (globals.css `[data-concierge-popup][data-speaking]`). */
  const [speaking, setSpeaking] = useState(false)
  const frame = useRef<HTMLIFrameElement>(null)
  useEffect(() => { if (!open) setSpeaking(false) }, [open])

  // May this account open it? Asked once after the page settles, and again when the tab comes back to the front — at most
  // every CONFIG_EVERY_MS (review, opus: a phone that switches apps asked on every return). Never on eno.forum, which has
  // no guide (config.ts), nor in an app binary that cannot hear (appCannotHear): there ✨ stays the text assistant.
  const undecided = loading && !userId
  useEffect(() => {
    if (undecided) return // not "nobody signed in": a tap meanwhile waits (client.ts askForHelp)
    // Decided without asking: nobody signed in (the bird offers the sign-in), eno.forum, an app binary without the guide (the text).
    if (!userId || IS_SERVICES || appCannotHear()) { setConciergeAvailable(false, !userId); return }
    // This account's answer is not known until it is asked (a ✨ tapped meanwhile waits for it — client.ts askForHelp).
    resetConciergeKnown()
    let cancelled = false
    let asked = 0
    const ask = () => {
      if (asked && Date.now() - asked < CONFIG_EVERY_MS) return
      asked = Date.now()
      void fetch(`/api/concierge/config?lang=${encodeURIComponent(lang)}`, { cache: 'no-store' })
        .then((r) => (r.ok ? (r.json() as Promise<{ open?: boolean }>) : null))
        // The server answers with this client's user agent (config.ts); an app binary without the guide is refused here too.
        // In the apps that may, the person agrees before the window opens (client.ts askForHelp).
        .then((b) => { if (!cancelled) setConciergeAvailable(!!b?.open && !appCannotHear()) })
        // A blip is not "closed" (the next look decides) — but it is an answer for now: a ✨ tapped meanwhile does not wait
        // 2 s for nothing (commit review round 3, opus).
        .catch(() => { asked = 0; if (!cancelled) setConciergeAvailable(conciergeAvailable()) })
    }
    const onVisible = () => { if (document.visibilityState === 'visible') ask() }
    document.addEventListener('visibilitychange', onVisible)
    // A ✨ tapped before the first look (client.ts askForHelp waits for the answer): asked now.
    window.addEventListener(CONCIERGE_ASK_EVENT, ask)
    const t = window.setTimeout(ask, helpIsWaiting() ? 0 : 1_500)
    return () => {
      cancelled = true
      window.clearTimeout(t)
      document.removeEventListener('visibilitychange', onVisible)
      window.removeEventListener(CONCIERGE_ASK_EVENT, ask)
      // ⛔ Another account, or none: the window (and its microphone) goes with the old one.
      setConciergeAvailable(false)
      setOpen(false)
    }
    // The language too: the guide speaks the app's (a switch re-asks, and a window open in the old language closes).
  }, [undecided, userId, lang])

  /**
   * ⛔ THE WINDOW OPENS ONLY WHILE voiceAgreedHere HOLDS — the host is the one place the apps' "yes" is enforced (commit
   * review round 5, codex + opus): every open (the ✨'s event, an open carried from the messenger) checks it at the moment
   * of opening, whatever asked for it, and the effect below closes the window the moment it stops holding. The website:
   * always true.
   */
  useEffect(() => {
    const onOpen = () => { if (!isConciergeHiddenPath(publicPathname(window.location.pathname)) && voiceAgreedHere(userId)) setOpen(true) }
    window.addEventListener(CONCIERGE_OPEN_EVENT, onOpen)
    return () => window.removeEventListener(CONCIERGE_OPEN_EVENT, onOpen)
  }, [userId])

  // A page the window never floats over CLOSES it — a running microphone is never just hidden.
  const path = publicPathname(pathname)
  useEffect(() => { if (open && isConciergeHiddenPath(path)) setOpen(false) }, [open, path])
  // Help asked for in the messenger (client.ts askForHelp): the app moved to the explorer, and the window opens there.
  // Taken on the page it was asked for, available or not (client.ts takePendingOpen), opened only if this account may.
  useEffect(() => {
    if (!open && takePendingOpen(path) && conciergeAvailable() && !isConciergeHiddenPath(path) && voiceAgreedHere(userId)) setOpen(true)
  }, [open, path, userId])

  /**
   * `?guide=1` (client.ts): the guide, without hunting for its icon. Signed out, the sign-in popup asks first; every way out
   * of it returns to this address, the link included (sign-in-form.tsx signInNextPath), so the guide opens after it, also in
   * the phone's own browser after a Facebook in-app hand-off. Closing the popup answers the link: the explorer stays.
   * ⛔ An account with no type yet is on its way to /onboard (auth-context.tsx), and that keeps this query for the way back:
   * it waits, or the first visit of every new account would drop the link and open nothing.
   * ⛔ A LINK IS NOT A TAP, SO IT IS NOT askForHelp (commit review, codex + opus): that flow holds one lock for its wait and
   * falls to the text chat, which took a real tap's lock on a slow phone and could move someone browsing into a chat they did
   * not ask for. This holds nothing: it opens when the host's answer says it may, and until then the link stays in the
   * address, so a closed answer or a page left behind costs nothing and a tap on the icon works as ever.
   * Read on arrival, from the address: a link arrives as a new document or on the way back from /onboard, and nothing in the
   * app links to it, so a query-only move on a mounted explorer is not a way in (commit review, codex: why no useSearchParams).
   */
  const mayOpen = useConciergeAvailable()
  const signInAsked = useRef(false)
  useEffect(() => {
    if (loading || (path !== '/' && path !== '/vi') || !guideLinkAsked(window.location.search)) return
    if (IS_SERVICES || isNativeAppClient()) { dropGuideLink(); return }
    if (!userId) {
      if (signInAsked.current) return
      signInAsked.current = true
      openSignIn({ note: tr('Sign in to talk to the eno guide. It is free.', 'Đăng nhập để nói chuyện với trợ lý eno. Miễn phí.'), onDismiss: () => { signInAsked.current = false; dropGuideLink() } })
      return
    }
    signInAsked.current = false
    if (!identityLoaded || !accountType) return
    // Now, not at the host's first look 1.5 s in: this page was opened for the guide. `mayOpen` only re-runs this when the
    // answer lands; the live read is the rule (this render's copy can be the previous account's, commit review, opus).
    if (!conciergeAvailable()) { window.dispatchEvent(new Event(CONCIERGE_ASK_EVENT)); return }
    dropGuideLink()
    openConcierge()
  }, [loading, path, userId, identityLoaded, accountType, mayOpen, openSignIn, tr])

  // Loaded again for the guide (stale-page.ts): it opens by itself as soon as this account's answer is known.
  /** Until when that opening may still come: a late answer opens nothing. */
  const again = useRef(0)
  useEffect(() => { if (guideAgain.take()) again.current = Date.now() + 15_000; return watchWriting(document) }, [])
  // Closed by hand or by a goodbye: nothing brings it back (a document that goes away runs no cleanup).
  useEffect(() => { if (open) return () => guideAgain.moved() }, [open])
  const lastPath = useRef(path)
  useEffect(() => { if (lastPath.current !== path) { lastPath.current = path; writingDone() } }, [path])
  useEffect(() => {
    if (Date.now() > again.current || !userId) return
    if (!conciergeAvailable()) { window.dispatchEvent(new Event(CONCIERGE_ASK_EVENT)); return }
    again.current = 0
    openConcierge()
  }, [userId, mayOpen])
  /** The window is up. A page of an older build is loaded again now, before anything is said. */
  const onFrame = () => {
    setSpeaking(false)
    // No Start tap on a window that is about to go.
    if (guideAgain.check(document, frame.current?.contentDocument) && frame.current) frame.current.style.pointerEvents = 'none'
  }

  /**
   * ⛔ IN THE APPS, THE WINDOW NEVER OUTLIVES THE PERSON'S YES OR THE APP'S FOREGROUND (owner, 2026-10-29). The voice guide's
   * answer turned off in Settings (another tab or this one) closes it at once, microphone and all. So does the app going to
   * the background — told by the app itself, in this page (the window's own hidden-document close is the web's, and a
   * frame's events are not a phone's): iOS `pause`, Android `appStateChange` inactive. Never iOS `appStateChange`: it fires
   * for the microphone permission alert itself (map review, 2026-10-29). Android's fires from Activity.onStop at depth 0
   * (BridgeActivity.java), never onPause, so its own microphone dialog — a translucent activity — does not close the window
   * (commit review round 2, opus asked). And this page going hidden closes it too.
   */
  useEffect(() => {
    if (!open || !isNativeAppClient()) return
    let gone = false
    const close = () => { if (!gone) setOpen(false) }
    // Now, as well as on every change: an account switched under an open window, or an answer taken back while it was
    // opening, closes it at once (commit review round 5, opus).
    if (!voiceAgreedHere(userId)) { close(); return }
    const unsubscribe = subscribeAiConsent(() => { if (!voiceAgreedHere(userId)) close() })
    const onHidden = () => { if (document.visibilityState === 'hidden') close() }
    document.addEventListener('visibilitychange', onHidden)
    const handles: { remove: () => unknown }[] = []
    const C = (window as { Capacitor?: { isNativePlatform?: () => boolean; getPlatform?: () => string } }).Capacitor
    if (C?.isNativePlatform?.()) {
      const ios = C.getPlatform?.() === 'ios'
      void import('@capacitor/app').then(async ({ App }) => {
        const h = ios
          ? await App.addListener('pause', close)
          : await App.addListener('appStateChange', ({ isActive }) => { if (!isActive) close() })
        if (gone) void h.remove()
        else handles.push(h)
      }).catch(() => { /* no plugin: the page's own hidden event above still closes it */ })
    }
    return () => {
      gone = true
      unsubscribe()
      document.removeEventListener('visibilitychange', onHidden)
      for (const h of handles) void h.remove()
    }
  }, [open, userId])

  // While it is open the floating support / back-to-top cluster steps aside (back-to-top.tsx reads this attribute).
  useEffect(() => {
    if (!open) return
    document.documentElement.dataset.concierge = ''
    return () => { delete document.documentElement.dataset.concierge }
  }, [open])

  const go = useCallback((href: string) => {
    const u = new URL(href, window.location.origin)
    // On the explorer (same language), its own events: no navigation.
    if (moveInPlace(u)) return
    guideAgain.moving()
    router.push(`${u.pathname}${u.search}`)
  }, [router])

  useEffect(() => {
    if (!open) return
    const onMessage = (e: MessageEvent) => {
      if (e.origin !== window.location.origin || !frame.current || e.source !== frame.current.contentWindow) return
      const m = e.data as ConciergeMessage | null
      if (!m || typeof m !== 'object') return
      if (m.type === 'eno-concierge:close') { setOpen(false); return }
      if (m.type === 'eno-concierge:chat') { setOpen(false); router.push('/messages/ai'); return }
      if (m.type === 'eno-concierge:speaking') { setSpeaking(m.on === true); return }
      if (m.type !== 'eno-concierge:go') return
      const href = safeConciergeHref(m.href)
      if (!href) return
      go(href)
      // A page the window cannot live on (/post, /messages, /teachers/join): the app goes there, the window closes.
      if (m.closes === true) setOpen(false)
    }
    window.addEventListener('message', onMessage)
    return () => window.removeEventListener('message', onMessage)
  }, [go, open, router])

  if (!open || !userId) return null
  const name = tr('eno guide', 'Trợ lý eno')
  return (
    <DialogPrimitive.Root open modal={false} disablePointerDismissal onOpenChange={(o) => { if (!o) setOpen(false) }}>
      <DialogPrimitive.Portal>
        {/* globals.css keeps the complete window inside the visible area. The guide
            stays mounted across rotations and zoom so speech and focus continue. */}
        <DialogPrimitive.Popup
          ref={followZoom}
          aria-label={name}
          style={clearanceStyle(clearance)}
          data-concierge-popup=""
          data-speaking={speaking ? '' : undefined}
          className="fixed z-fab w-48 overflow-hidden rounded-2xl border border-border bg-brand-50 shadow-overlay transition-[border-color,box-shadow] duration-150 ease-out-strong dark:bg-brand-deeper pc:w-64"
        >
          <DialogPrimitive.Title className="sr-only">{name}</DialogPrimitive.Title>
          {/* A frame that (re)loads starts quiet: an unload with no goodbye never leaves the edge lit (commit review). */}
          {/* data-clarity-mask: Microsoft Clarity can read a same-origin frame from this page; the guide's words stay hidden (src/lib/clarity.ts). */}
          <iframe ref={frame} src={CONCIERGE_FRAME_PATH} title={name} allow="microphone; autoplay" data-clarity-mask="true" className="size-full border-0" onLoad={onFrame} {...{ [CONCIERGE_FRAME_ATTR]: '' }} />
          <DialogPrimitive.Close
            render={<CloseButton size="sm" variant="overlay" label={tr('Close the guide', 'Đóng trợ lý')} className="absolute right-2 top-2" />}
          />
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}
