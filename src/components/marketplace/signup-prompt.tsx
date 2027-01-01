'use client'

import { useEffect, useRef } from 'react'
import { onTeacherHost } from '@/lib/teachers/host'
import { usePathname } from 'next/navigation'
import { useAuth } from '@/context/auth-context'
import { trackSignupPrompt } from '@/lib/analytics'
import {
  AGAIN_AFTER_MS,
  ARTICLE_SELECTOR,
  DEVICE_KEY,
  FIRST_AFTER_MS,
  PROMPT_METHOD_EVENT,
  TAB_KEY,
  TEST_KEY,
  TIMED_ASK_ON,
  TICK_MS,
  afterDismissed,
  afterMethod,
  afterShown,
  afterSignedIn,
  creditTick,
  isDue,
  isExcludedPath,
  pageBusy,
  parseDevice,
  parseTab,
  parseTestOverride,
  type DeviceState,
  type SignupPromptCounterEvent,
  type TabState,
} from '@/lib/signup-prompt'
import { screenBusy } from './cookie-consent'
import { consentAnswered } from '@/lib/consent'
import { inAppHost } from '@/lib/in-app-browser'
import { askHidden, askShown, mayAsk, notePageView } from '@/lib/page-asks'
import { countPromptEvent } from '@/lib/signup-counters'

/**
 * ⛔ STORAGE CAN THROW OR BE MISSING (private windows, blocked site data, previews) — so every read and
 * write is wrapped, and the controller keeps its own copy in memory. Blocked storage costs the
 * cross-reload memory, never the prompt's correctness inside one page life (opus, plan review).
 */
function store(kind: 'local' | 'session'): Storage | null {
  try { return kind === 'local' ? window.localStorage : window.sessionStorage } catch { return null }
}
function readKey(kind: 'local' | 'session', key: string): string | null {
  try { return store(kind)?.getItem(key) ?? null } catch { return null }
}
function writeKey(kind: 'local' | 'session', key: string, value: string): void {
  try { store(kind)?.setItem(key, value) } catch { /* memory copy still holds it */ }
}

/** The in-memory copy — one object in a ref, so every effect and callback shares it. */
type Mem = { tab: TabState | null; device: DeviceState | null }
/** This tab's state. A fresh tab starts its first ask at the test override when one is set. */
function getTab(mem: Mem): TabState {
  if (!mem.tab) mem.tab = parseTab(readKey('session', TAB_KEY), parseTestOverride(readKey('local', TEST_KEY)) ?? FIRST_AFTER_MS)
  return mem.tab
}
function saveTab(mem: Mem, t: TabState): void { mem.tab = t; writeKey('session', TAB_KEY, JSON.stringify(t)) }
/** This device's state. Another tab may have changed it: the stored copy wins whenever there is one. */
function getDevice(mem: Mem): DeviceState {
  const raw = readKey('local', DEVICE_KEY)
  if (raw !== null) mem.device = parseDevice(raw)
  return mem.device ?? (mem.device = parseDevice(null))
}
function saveDevice(mem: Mem, d: DeviceState): void { mem.device = d; writeKey('local', DEVICE_KEY, JSON.stringify(d)) }

/**
 * ONE ANONYMOUS +1 ON TODAY'S TOTAL (POST /api/signup-prompt → src/lib/signup-prompt-counter.ts) — the
 * owner's week-one numbers (2026-10-01: "how many pressed x, bounced, and how many signed up").
 * ⚠️ NOT CONSENT-GATED, ON PURPOSE, AND THAT IS ONLY HONEST BECAUSE OF WHAT THE SERVER KEEPS: one integer
 * per (day, edition, event, coarse context class) — no IP, no id, no cookie, no user agent, no page — so
 * there is no personal data to ask consent for. The body is the event name and one of 24 fixed classes
 * (src/lib/signup-counters.ts; UX3 J1). /privacy says so. The GA events (trackSignupPrompt) are the
 * consent-gated half and stay that way.
 */
export function countSignupPrompt(event: SignupPromptCounterEvent): void {
  countPromptEvent(event)
}

/** How this document was loaded — a reload is not "moving on" after closing the prompt. */
function navigationType(): string {
  try { return (performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming | undefined)?.type ?? 'navigate' } catch { return 'navigate' }
}

/** The native iOS app's embedded web tabs: Google sign-in cannot run there at all (sign-in-form.tsx). */
const NATIVE_TABS_UA = /EnoNativeTabs/

/**
 * THE "JOIN ENO" PROMPT — the controller. Renders nothing: it counts visible browsing time and, when the
 * schedule in src/lib/signup-prompt.ts says so and the screen is calm, opens THE sign-in popup in its
 * join presentation (`openSignIn({ prompt })` — owner, 2026-08-28: "only 1 popup").
 *
 * Since 2027-01-01 it runs on ARTICLES only, after 18 seconds of reading (signup-prompt.ts ARTICLE_SELECTOR, FIRST_AFTER_MS).
 *
 * Owner, 2026-10-01: "after 1 minute browsing ask user to sign up with google … we need to boost
 * signups", and chose a prompt that is dismissible and returns — never a wall. So:
 * · signed-out visitors only — and never once anyone has signed in on this device;
 * · never for automation (`navigator.webdriver` — every e2e suite) or a crawler (bot-ua.ts, loaded only
 *   at the moment it would show), unless the test override (TEST_KEY) is set;
 * · never on an excluded route (sign-in, onboarding, legal pages, the post form, signed-in surfaces) or
 *   an error page, and never over anything else — the cookie bar, any dialog/sheet/menu, the keyboard,
 *   a focused field. It waits for the next calm second instead.
 * Since UX3 (2026-10-05): its minute starts only once the cookie consent has been answered (J7a); it
 * never opens on its own inside an in-app browser (J2); and never in a page view where the app-install
 * card is up or appeared (J7f, src/lib/page-asks.ts). The schedule, the copy and the modal are the
 * owner's 10-01 design, unchanged.
 * It also reports the owner's numbers: GA events through the consent-gated helper, and the anonymous
 * daily totals through `countSignupPrompt` — with `left_open` and a coarse context class since J1.
 *
 * ⚠️ MOUNTED ONCE, IN providers.tsx, UNDER THE ROOT LAYOUT THAT NEVER UNMOUNTS — which is what makes the
 * count survive client navigations; sessionStorage carries it across reloads in the same tab.
 */
export function SignupPrompt() {
  const { user, loading, openSignIn } = useAuth()
  const pathname = usePathname()
  /** Read by callbacks that outlive a render (the dialog's onDismiss) — always the current user. */
  const userRef = useRef(user)
  useEffect(() => { userRef.current = user }, [user])
  const memRef = useRef<Mem>({ tab: null, device: null })

  /**
   * A signed-in user on this device: never again here, sign-out included (they have an account) — and
   * if Google or email was chosen in the prompt within the hour, that sign-in is the prompt's:
   * `signup_completed`, counted once (afterSignedIn spends the mark).
   */
  useEffect(() => {
    if (!user) return
    const mem = memRef.current
    const d = getDevice(mem)
    if (d.member && d.methodAt === 0) return
    const { device, completed } = afterSignedIn(d, Date.now())
    saveDevice(mem, device)
    if (completed) countSignupPrompt('signup_completed')
  }, [user])

  /**
   * `dismissed_then_continued`: after a dismissal, the next page this tab opens — a client navigation,
   * or a new document that is not a reload of the same one. Once per dismissal (the flag is spent).
   * Bounce = dismissed − this.
   */
  const lastPath = useRef<string | null>(null)
  useEffect(() => {
    // UX3 J7f: every route change is a new page view for the one-ask-per-page-view rule (page-asks.ts).
    notePageView(pathname)
    const first = lastPath.current === null
    const moved = !first && lastPath.current !== pathname
    lastPath.current = pathname
    if (!first && !moved) return
    const mem = memRef.current
    const tab = getTab(mem)
    if (!tab.cont) return
    if (first && navigationType() === 'reload') return
    saveTab(mem, { ...tab, cont: 0 })
    // One continuation per dismissal still waiting — so bounce = dismissed − continued stays per dismissal.
    for (let i = 0; i < tab.cont; i++) countSignupPrompt('dismissed_then_continued')
  }, [pathname])

  useEffect(() => {
    // ⚠️ `loading` FIRST: before the session is known a signed-in visitor looks exactly like a guest.
    if (loading || user) return
    const mem = memRef.current
    const override = parseTestOverride(readKey('local', TEST_KEY))
    // The switch (signup-prompt.ts TIMED_ASK_ON): off, no clock runs at all. The effects above stay: they settle an ask an
    // earlier visit answered (`signup_completed`) and keep the page views the install card reads.
    if (!TIMED_ASK_ON && override === null) return
    let automated = true
    try { automated = navigator.webdriver === true || NATIVE_TABS_UA.test(navigator.userAgent || '') } catch { /* stays true */ }
    if (automated && override === null) return
    /**
     * ⛔ NEVER ON ITS OWN INSIDE AN IN-APP BROWSER (UX3 J2, 2026-10-05) — Facebook, Zalo, Instagram,
     * TikTok, the Google app, an Android WebView. There Google cannot finish (it refuses webviews), the
     * prompt led with a 9–11-screen hand-off and filled 71% of a Zalo screen, and week one cannot say it
     * converts there at all. The gates the visitor triggers (a heart, chat, an offer, save search, the
     * rental check) still open sign-in, with the emailed code first. ⚠️ This changes the owner's 10-01
     * design for in-app visitors — flagged in the UX3 plan (§R, J2 ⚠) for the owner's veto. The test
     * override does not lift it: it is a product rule, not an automation guard.
     */
    let inApp = false
    try { inApp = inAppHost() !== null } catch { inApp = false }
    if (inApp) return
    // ⛔ NEVER ON THE TEACHER HOST (owner, 2026-10-11): a sign-in started there returned to eno.vn's HOME page — the
    // form's public path there is '/' — and left the answers behind in that host's tab storage. No session can exist
    // there anyway (host-scoped cookies); the form hands its answers to eno.vn, which asks for sign-in in place.
    if (onTeacherHost()) return
    const againMs = override ?? AGAIN_AFTER_MS
    if (getDevice(mem).member) return

    let last = Date.now()
    /**
     * Was the page visible for the interval since `last`? Settled on every tick and on every
     * visibilitychange BEFORE it flips, so the second in which a tab is hidden is paid at the old state
     * and nothing after it is.
     */
    let wasVisible = document.visibilityState === 'visible'
    /**
     * ⛔ THE CLOCK STARTS ONCE THE COOKIE CONSENT HAS BEEN ANSWERED (UX3 J7a, 2026-10-05) — read, never
     * changed, from src/lib/consent.ts. Until then the consent bar is on screen (it arrives 4 s in and
     * stays until answered), and the prompt used to be free to open over it: two asks on one first
     * screen. Time before the answer is not credited, so the minute starts at the answer. Once answered
     * it stays answered for this page life.
     */
    let consentOk = false
    const consented = (): boolean => {
      if (!consentOk) { try { consentOk = consentAnswered() } catch { consentOk = false } }
      return consentOk
    }
    /** Articles only (owner, 2027-01-01). Asked of the page each time: the controller outlives every navigation. */
    const onArticle = (): boolean => override !== null || document.querySelector(ARTICLE_SELECTOR) !== null
    const credit = (): number => {
      const now = Date.now()
      saveTab(mem, creditTick(getTab(mem), now - last, wasVisible && onArticle() && consented()))
      last = now
      wasVisible = document.visibilityState === 'visible'
      return now
    }

    let stopped = false
    let inFlight = false
    /** Crawler verdict, decided once, lazily: bot-ua.ts is a server-side list and stays out of first load. */
    let isBot: boolean | null = override !== null ? false : null
    const eligible = (now: number) =>
      !stopped && !userRef.current
      && isDue(getTab(mem), getDevice(mem), now, againMs)
      && onArticle()
      && !isExcludedPath(window.location.pathname)
      && !screenBusy() && !pageBusy(document)
      // UX3 J7f: never two asks in one page view — not while the app-install card is up, nor in a page
      // view it appeared in. The prompt waits for a later page view; nothing else changes.
      && mayAsk('join', window.location.pathname)

    /**
     * The ask on screen right now, for `left_open` (UX3 J1): the page hidden or closed while it is still
     * open and unanswered, AT MOST ONCE PER SHOW. ⚠️ A bfcache restore keeps this closure, so a page
     * that goes into the back/forward cache (pagehide, persisted) and comes back still holds `left`:
     * hiding or closing it again sends nothing more.
     */
    let openAsk: { answered: boolean; closed: boolean; left: boolean } | null = null
    const leave = () => {
      const a = openAsk
      if (!a || a.left || a.answered || a.closed || userRef.current) return
      a.left = true
      countSignupPrompt('left_open')
    }

    const tryShow = async (now: number) => {
      if (inFlight || !eligible(now)) return
      inFlight = true
      try {
        if (isBot === null) {
          try { isBot = (await import('@/lib/bot-ua')).isBotUserAgent(navigator.userAgent || '') } catch { isBot = false }
        }
        if (isBot) { stopped = true; return }
        // The await gave the page a moment: everything is re-checked against now.
        const at = Date.now()
        if (!eligible(at)) return
        const shown = afterShown(getTab(mem), getDevice(mem), at, againMs)
        saveTab(mem, shown.tab)
        saveDevice(mem, shown.device)
        const count = shown.tab.shown
        trackSignupPrompt('shown', { count })
        countSignupPrompt('shown')
        askShown('join', window.location.pathname)
        /** A method was chosen in THIS ask — a close after that is the visitor answering, not a dismissal. */
        let answered = false
        const ask = { answered: false, closed: false, left: false }
        openAsk = ask
        openSignIn({
          prompt: {
            onMethod: (method) => {
              // ONE outcome per ask: a second press (email, then Google) must not count twice — the week-one
              // start rate adds the two as exclusive outcomes (codex, 2026-10-01).
              if (answered) return
              answered = true
              ask.answered = true
              trackSignupPrompt(method, { count })
              countSignupPrompt(PROMPT_METHOD_EVENT[method])
              saveDevice(mem, afterMethod(getDevice(mem), Date.now()))
            },
            // Another sign-in took the popup over before the visitor answered: no × and no answer to count,
            // but the ask is off the screen — no `left_open` for it, and the install card may have its turn.
            onReplaced: () => {
              ask.closed = true
              askHidden('join')
            },
            onDismiss: () => {
              // Off the screen, whatever closed it — the install card may have its page view (J7f).
              ask.closed = true
              askHidden('join')
              // A sign-in that closed it is not a dismissal (opus, plan review).
              if (userRef.current) return
              const tab = getTab(mem)
              if (answered) {
                // Not signed in yet (a magic link on its way, say): ask again on the usual schedule,
                // but this was an answer — it does not count toward the pause or as a ×.
                saveTab(mem, { ...tab, nextAt: tab.ms + againMs })
                return
              }
              const next = afterDismissed(tab, getDevice(mem), Date.now(), againMs)
              saveTab(mem, next.tab)
              saveDevice(mem, next.device)
              trackSignupPrompt('dismissed', { count })
              countSignupPrompt('dismissed')
            },
          },
        })
      } finally {
        inFlight = false
      }
    }

    const iv = window.setInterval(() => { void tryShow(credit()) }, TICK_MS)
    const settle = () => {
      credit()
      if (document.visibilityState === 'hidden') leave()
    }
    const pageHide = () => { credit(); leave() }
    document.addEventListener('visibilitychange', settle)
    window.addEventListener('pagehide', pageHide)
    return () => {
      stopped = true
      window.clearInterval(iv)
      document.removeEventListener('visibilitychange', settle)
      window.removeEventListener('pagehide', pageHide)
      credit()
      // A sign-in (or sign-out) re-runs this effect: whatever ask was up is no longer this page's.
      if (openAsk) askHidden('join')
    }
  }, [loading, user, openSignIn])

  return null
}
