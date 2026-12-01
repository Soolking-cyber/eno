// ── Google's preferred-sources flow for "Remove ads" beside every ad (src/components/marketplace/adsense-slot.tsx) ──────────
//
// Owner, 2026-11-30: "ticking should be automatical add us to their source list without leaving the eno.vn app if needs we
// need in app browser quick tick or auto tick by script so they can continue browsing eno". No script can tick Google's box
// for the reader — the choice lives in their Google account, on Google's own page, which refuses to be framed
// (X-Frame-Options SAMEORIGIN). What Google offers instead is its publisher library in MANUAL mode
// (developers.google.com/search/docs/appearance/preferred-sources): `addPreferredSource()` opens Google's own one-tap
// confirmation in a small popup, which closes itself and returns the reader to the page with Google's toast — they never
// leave eno.vn. So on the website the button calls that; where the library is not ready (blocked, failed, still loading) and
// in the apps (whose web view would hand a popup to Safari) the button opens Google's page instead — the apps in their in-app
// browser sheet, so the reader ticks there and closes it (src/lib/native-browser.ts openExternal).
//
// ⛔ LOADED ONCE A GOOGLE AD WAS ASKED FOR ON A WEBSITE PAGE (when the page is idle), NOT AT THE TAP: the popup must open
// inside the tap (a browser blocks one opened after an await), so the library has to be ready by then. Never for a robot or
// a lab tool (they get eno's panel, never Google's ad), never in the apps. Google receives the visitor's IP address, browser
// details and the page address with that request — /privacy says so in the "Remove ads" sentence.
// ⚠️ Google reports nothing back to the page (the library keeps the result to its own button and toast), so the tap, not
// Google's answer, turns the ads off (src/lib/adsense.ts NO_ADS_KEY).

const PUBLISHER_JS = 'https://news.google.com/swg/js/v1/publisher.js'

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

let started = false
let api: PreferredSourceApi | null = null

/** Load Google's library once per page, in manual mode (no button of Google's is drawn; we call it from "Remove ads"). */
export function preloadPreferredSource(): void {
  if (started || typeof document === 'undefined') return
  started = true
  const q = (window.PREFERRED_SOURCE = window.PREFERRED_SOURCE || ([] as unknown as NonNullable<Window['PREFERRED_SOURCE']>))
  // No init(): it only draws Google's own buttons, which this page has none of — addPreferredSource() starts its runtime
  // itself (publisher.js 1.0.170), so nothing of the library runs until the reader ticks.
  q.push((a) => { api = a })
  const s = document.createElement('script')
  s.async = true
  s.src = PUBLISHER_JS
  // Google's manual mode is read from this attribute on the script tag itself.
  s.setAttribute('preferred-sources-control', 'manual')
  document.head.appendChild(s)
}

/**
 * Inside the tap: open Google's own one-tap confirmation. False when the library is not ready — the caller then opens
 * Google's page instead.
 */
export function addPreferredSourceNow(): boolean {
  if (!api) return false
  try { api.addPreferredSource(); return true } catch { return false }
}
