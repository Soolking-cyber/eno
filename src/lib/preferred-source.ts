// ── Google favorites for "Remove ads" beside every ad (src/components/marketplace/adsense-slot.tsx) ───────────────────────
//
// ⛔ ADS GO ONLY WHEN GOOGLE SAYS THE READER ADDED eno.vn (owner, 2026-12-03: "if user clicks button and goes back without signing
// in to google to prefer or is not in the list put ads back on for that user … we should have way to tell"). Google renamed its
// "preferred sources" to "favorites" (developers.google.com/search/docs/appearance/preferred-sources). No script can tick its box:
// the choice lives in the reader's Google account. Google's publisher library, in MANUAL mode, opens its own one-tap confirmation
// in a popup that closes itself, so the reader never leaves eno.vn.
//
// ⛔ THE ANSWER. Google documents no callback, but the popup posts its result to our window, and the library (1.0.172, read
// 2026-12-03) shows its toast from that very message: { sentinel: '__ACTIVITIES__', cmd: 'result', payload: { code: 'ok', data:
// ['AddPreferredSourceResponse', status, site] } } from https://news.google.com — status 1 already added, 2 not possible for this
// account, 3 added. Measured in a signed-in Chrome that day (status 2, from a local page). A reader who closes the popup, or does
// not sign in, sends nothing: the ads stay. ⚠️ Undocumented: if Google changes it, no ads go, and every ad stays. We learn it at
// the tap only — a reader who later takes eno.vn off their favorites is not seen.
//
// ⚠️ IF THE BROWSER BLOCKS THE POPUP the library sends the whole tab to Google, and the answer comes back in this page's hash
// (`__WA_RES__`): takeRedirectAnswer, read before the library loads, which clears the hash itself.
//
// ⛔ LOADED ONCE A GOOGLE AD WAS ASKED FOR ON A WEBSITE PAGE (when the page is idle), NOT AT THE TAP: the popup must open inside
// the tap (a browser blocks one opened after an await). Never for a robot or a lab tool (they get eno's panel, never Google's
// ad), never in the app's own web view, where Google's sign-in is refused and a popup would go to Safari: the app opens
// /google-favorites in its in-app browser instead (askFavoriteInApp). Google receives the visitor's IP address, browser details and
// the page address with that request — /privacy says so in the "Remove ads" sentence.
import { adsRemoved, removeAds } from './adsense'
import { trackGoogleFavorite } from './analytics'

const PUBLISHER_JS = 'https://news.google.com/swg/js/v1/publisher.js'
const GOOGLE_ORIGIN = 'https://news.google.com'
/** The page that asks where the popup cannot open (the apps; the library not ready yet). It shows no ads. */
export const FAVORITES_PATH = '/google-favorites'
/** Google's own page for the same choice, where its library cannot load. It answers nobody, so the ads stay. */
export const GOOGLE_FAVORITES_URL = 'https://www.google.com/preferences/favorites?q=eno.vn'

export type FavoriteAnswer = 'added' | 'already' | 'ineligible'
const ANSWERS: Record<number, FavoriteAnswer> = { 1: 'already', 2: 'ineligible', 3: 'added' }
export const favoriteYes = (a: FavoriteAnswer): boolean => a !== 'ineligible'

interface PreferredSourceApi {
  init: (opts?: { theme?: 'light' | 'dark'; lang?: string }) => void
  addPreferredSource: () => void
}

declare global {
  interface Window {
    /** Google's queue: an array of callbacks before the library loads, its own `{ push, ready, api }` after. */
    PREFERRED_SOURCE?: { push: (...fns: Array<(api: PreferredSourceApi) => void>) => unknown }
  }
}

const fromData = (data: unknown): FavoriteAnswer | null =>
  Array.isArray(data) && data[0] === 'AddPreferredSourceResponse' && typeof data[1] === 'number' ? ANSWERS[data[1]] ?? null : null

/** The popup's answer in a window message, or null for every other message. Pure. */
export function favoriteAnswer(origin: string, data: unknown): FavoriteAnswer | null {
  if (origin !== GOOGLE_ORIGIN || !data || typeof data !== 'object') return null
  const m = data as { sentinel?: unknown; cmd?: unknown; payload?: { code?: unknown; data?: unknown } | null }
  return m.sentinel === '__ACTIVITIES__' && m.cmd === 'result' && m.payload?.code === 'ok' ? fromData(m.payload.data) : null
}

/** The answer a redirect brought back in the hash, or null. Pure. */
export function redirectAnswer(hash: string): FavoriteAnswer | null {
  const raw = new URLSearchParams(hash.replace(/^#/, '')).get('__WA_RES__')
  if (!raw) return null
  try {
    const r = JSON.parse(raw) as { requestId?: unknown; code?: unknown; data?: unknown }
    return r.requestId === 'addPreferredSource' && r.code === 'ok' ? fromData(r.data) : null
  } catch { return null }
}

// The tap on this tab, so a hash somebody typed or sent in a link is never taken for an answer.
const ASKED_KEY = 'eno:fav-asked'
const ASKED_MS = 30 * 60_000
const session = {
  get: (k: string): string | null => { try { return sessionStorage.getItem(k) } catch { return null } },
  set: (k: string, v: string) => { try { sessionStorage.setItem(k, v) } catch { /* blocked: this page only */ } },
  del: (k: string) => { try { sessionStorage.removeItem(k) } catch { /* blocked */ } },
}

let asked = false
const listeners = new Set<(a: FavoriteAnswer) => void>()
/** Hear Google's answer on this page (the favorites page shows it). */
export function onFavoriteAnswer(f: (a: FavoriteAnswer) => void): () => void {
  listeners.add(f)
  return () => { listeners.delete(f) }
}
function answered(a: FavoriteAnswer): void {
  asked = false
  session.del(ASKED_KEY)
  trackGoogleFavorite(a)
  if (favoriteYes(a)) removeAds()
  for (const f of listeners) f(a)
}

let tookRedirect = false
/** Once a page, before the library loads: the answer a redirect brought back to the page of the tap. */
export function takeRedirectAnswer(): void {
  if (tookRedirect) return
  tookRedirect = true
  if (!location.hash.includes('__WA_RES__')) return
  const at = Number(session.get(ASKED_KEY))
  let fromGoogle = false
  try { fromGoogle = /(?:^|\.)google\.com$/.test(new URL(document.referrer).hostname) } catch { /* no referrer */ }
  const a = redirectAnswer(location.hash)
  if (a && fromGoogle && at > 0 && Date.now() - at < ASKED_MS) answered(a)
}

let started = false
let api: PreferredSourceApi | null = null
const readyWaiters = new Set<() => void>()
/** Hear when Google's library is ready (now, if it already is): the favorites page's button waits for it. */
export function onFavoriteReady(f: () => void): () => void {
  if (api) { f(); return () => {} }
  readyWaiters.add(f)
  return () => { readyWaiters.delete(f) }
}

/** Load Google's library once per page, in manual mode (no button of Google's is drawn; we call it from our own). */
export function preloadPreferredSource(): void {
  if (started || typeof document === 'undefined') return
  started = true
  takeRedirectAnswer()
  window.addEventListener('message', (e) => {
    const a = asked ? favoriteAnswer(e.origin, e.data) : null
    if (a) answered(a)
  })
  const q = (window.PREFERRED_SOURCE = window.PREFERRED_SOURCE || ([] as unknown as NonNullable<Window['PREFERRED_SOURCE']>))
  // No init(): it only draws Google's own buttons, which this page has none of — addPreferredSource() starts its runtime
  // itself (publisher.js 1.0.172), so nothing of the library runs until the reader taps.
  q.push((a) => {
    api = a
    for (const f of [...readyWaiters]) f()
    readyWaiters.clear()
  })
  const s = document.createElement('script')
  s.async = true
  s.src = PUBLISHER_JS
  // Google's manual mode is read from this attribute on the script tag itself.
  s.setAttribute('preferred-sources-control', 'manual')
  document.head.appendChild(s)
}

/** Inside the tap: open Google's own one-tap confirmation. False when the library is not ready — the caller opens FAVORITES_PATH. */
export function askFavorite(): boolean {
  if (!api) return false
  asked = true
  session.set(ASKED_KEY, String(Date.now()))
  try { api.addPreferredSource(); return true } catch { asked = false; return false }
}

// ── The apps ──────────────────────────────────────────────────────────────────────────────────────────────────────────
// The page opens in the in-app browser (SFSafariViewController / a Custom Tab), whose storage is not the app's. On Google's yes it
// shows "Back to the eno app", a link to enovn://favorite-added with the one-time code this app made: the app takes it only with
// that code, so a link from anywhere else turns nothing off. (A tap, not a script: iOS drops a scripted jump to an app link.)
const CODE_KEY = 'eno:fav-code'

/** A one-time code. `crypto.randomUUID` needs iOS 15.4; getRandomValues does not. */
const oneTimeCode = (): string => [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('')

export async function askFavoriteInApp(): Promise<void> {
  const code = oneTimeCode()
  session.set(CODE_KEY, code)
  const { Browser } = await import('@capacitor/browser')
  // ⛔ Browser.open itself, never openExternal: an eno.vn address is ours there and would open as the app's page sheet, a frame of
  // this same web view. The fragment keeps the code out of every server log and out of what Google's library reports.
  await Browser.open({ url: `${location.origin}${FAVORITES_PATH}#app=${code}` })
}

/** The favorites page: the code the app opened it with, taken out of the address at once (kept for a redirect's return). */
export function takeAppCode(): string | null {
  const code = /^#app=([0-9a-f]{32})$/.exec(location.hash)?.[1]
  if (!code) return session.get(CODE_KEY)
  session.set(CODE_KEY, code)
  history.replaceState(history.state, '', location.pathname)
  return code
}

export const favoriteAppLink = (code: string): string => `enovn://favorite-added?code=${code}`

/** An app link from the favorites page: true when it is one (and the ads go when it carries this app's code). */
export function favoriteFromDeepLink(url: string): boolean {
  let u: URL
  try { u = new URL(url) } catch { return false }
  if (u.protocol !== 'enovn:' || u.host !== 'favorite-added') return false
  const code = session.get(CODE_KEY)
  if (code && u.searchParams.get('code') === code) {
    session.del(CODE_KEY)
    if (!adsRemoved()) removeAds()
  }
  return true
}
