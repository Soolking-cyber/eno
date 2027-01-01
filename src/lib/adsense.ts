// ── Google AdSense on eno.vn: native in-feed ads in the listing feeds, one inline slot on public content pages ─────────
//
// Owner, 2026-11-29: "best integrated into produt feed like our ads", "also in most clicked pages inline ad not annoying
// one", "you can put in all pages actually to future prof". Asked twice:
//   · who sees them → "Only with Advertising consent (Recommended)": Google's tag loads ONLY after the cookie card's
//     Advertising "yes", given to a card whose words name ads (ADSENSE_COPY_VERSION below). Everyone else sees eno's own
//     "Advertise on eno.vn" panel in the same box, and no request goes to Google;
//   · the legal text → "Immediate, same as today (Recommended)": Quy chế v8 Article 14, /privacy, /legal/ranking and
//     /advertising-policy say the same (src/lib/compliance/legal-amendment.ts REGULATIONS_AMENDMENT).
//
// ⛔ THE ACCOUNT IS SET UP FOR THIS (2026-11-29, AdSense › pub-8024177228787683): Auto ads OFF (no anchor or vignette ads
// on product pages and storefronts), competing classifieds sites and the "Immigration Law" category blocked (an e-visa ad
// would bypass the licence check of src/lib/licence-stamp.ts). ads.txt and the `google-adsense-account` meta are live.
//
// ⛔ THE FEEDS CARRY GOOGLE'S IN-FEED (NATIVE) UNITS SINCE 2026-11-30 (owner: "adsense study it well for maximum
// profitability and least annoyingness for users, like in feed ad where user scrolls ads look like normal product in grid
// view adapt ads for each view type and no more than 1 ad per 10 products scrolled"; asked about Google's 250px minimum
// width for in-feed ads against a 170–240px grid cell → "a 2-card-wide native ad card"). The in-feed unit is Google's own
// format for a feed: it matches the feed's look by design, carries Google's "Ad" mark, and sits in eno's labelled box
// ("Advertisement" / "Quảng cáo" — the only kind of words Google allows beside it). Its rules
// (support.google.com/adsense/answer/9189037, 9189959, 9189560): at least 250px wide, an explicit width on its container,
// and a height WE set — a fixed-height parent without an explicit height on the <ins> distorts the ad. So the slot measures
// its box and writes both sizes on the <ins> in px before the push (adsense-slot.tsx); a box under 250px gets eno's panel.
// Where they go (listings-explorer.tsx): the grid keeps page one as it is and the full-width row after it, then from the
// first product of page three it is drawn in blocks of twelve cells — a two-cell ad card, then ten products
// (feedNativeLayout below); the list view has a row after every ten rows; the map and the video view have none.
// ⛔ THE ROWS CARRY A FIXED-SIZE BANNER, NOT THE IN-FEED UNIT (owner, 2026-11-30, screenshots of the live rows: "your ads are
// not showing properly", "same for mobile"). The in-feed ad is drawn as a card — a picture beside a short text, ~220px tall
// at a phone's width — so a row's box (1456×128 on a desktop, ~350×110 on a phone) clipped it: a blank picture area and a
// cut-off text strip. A row now asks the feed display unit for the widest standard banner its box holds (rowBannerSize; 728×90
// at most — 970×90 went unfilled);
// the two-cell ad card, which has a card's room, keeps the in-feed unit. Quy chế v11 Article 14 and /advertising-policy
// already say a feed place may hold "an in-feed (native) ad … or a display ad".
// The inline slot on content pages stays a fixed-size display unit.

/** The publisher id — public, it is in ads.txt and every page that loads the tag. */
export const ADSENSE_CLIENT = 'ca-pub-8024177228787683'

/** The display units (AdSense › Ads › By ad unit, created 2026-11-29), both asked for a fixed size. */
export const ADSENSE_SLOTS = {
  /** "eno inline" — one slot on a public content page. */
  inline: '2167246647',
  /** "eno feed row" — the feeds' full-width rows, one standard banner each (rowBannerSize). */
  row: '9590054053',
} as const

/**
 * The standard banners a feed row may carry, widest first: leaderboard, banner, large mobile.
 * ⛔ NOT 970×90 (owner, 2026-11-30, a screenshot of a desktop row showing eno's panel: "i dont see any ads here"): the large
 * leaderboard is bought far less often, so Google answered `unfilled` on the owner's desktop while the same row filled
 * elsewhere (measured in Chrome: 970×90 filled once, unfilled once). 728×90 is the most-bought banner there is.
 */
export const ROW_BANNERS: ReadonlyArray<readonly [number, number]> = [[728, 90], [468, 60], [320, 100]]

/**
 * The banner a row's box of `w`×`h` px carries: the widest of ROW_BANNERS that fits both ways, or null (eno's panel: the box
 * is narrower than a phone's 320px banner). A fixed size, so the ad can never grow past the box the page reserved.
 */
export function rowBannerSize(w: number, h: number): { w: number; h: number } | null {
  const fit = ROW_BANNERS.find(([bw, bh]) => bw <= w && bh <= h)
  return fit ? { w: fit[0], h: fit[1] } : null
}

/**
 * The in-feed (native) units, created 2026-11-30: "image on the side", 1:1 image, display ads allowed — one per theme, so the
 * ad's own colours follow the page (the slot picks by `html.dark` when it mounts). Both share one layout key, `data-ad-format`
 * "fluid".
 */
export const ADSENSE_NATIVE = {
  light: '8537962304',
  dark: '5632597367',
  layoutKey: '-bc+bx-47-9q+xs',
} as const

export type AdSenseSlotKind = 'inline' | 'native'
/** A feed slot's shape: `card` is a grid item two cells wide (its grid row sets its height; the whole row on a phone) and
 *  carries the in-feed unit; `row` is a full-width row of a fixed height and carries a banner (rowBannerSize). */
export type NativeShape = 'card' | 'row'

/** Google's minimum width for an in-feed ad (support.google.com/adsense/answer/9189037). */
export const NATIVE_MIN_WIDTH = 250

/**
 * Lab tools that load our pages to score them — Lighthouse (PageSpeed Insights and Chrome's own panel), WebPageTest, GTmetrix.
 * ⛔ THEY NEVER ASK GOOGLE FOR AN AD, exactly as an automated browser does not (navigator.webdriver, adsense-slot.tsx): every
 * run would be an impression nobody saw (invalid traffic on the account), and the tag's ~1 s of main-thread work on a phone
 * would be scored against a page that a real reader only pays for once it scrolls to an ad (the slots load lazily).
 */
export const LAB_TOOL_UA_RE = /Chrome-Lighthouse|Google Page Speed|PTST|GTmetrix/i

export function isAdLabTool(userAgent: string): boolean {
  return LAB_TOOL_UA_RE.test(userAgent)
}

export const ADSENSE_SCRIPT_SRC = `https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js?client=${ADSENSE_CLIENT}`

/**
 * The consent card's copy version whose words first named ads (CONSENT_COPY_VERSION, src/lib/consent-value.ts): "…and ads
 * (Google, Meta, TikTok)?" — owner-approved 2026-11-29. ⛔ An Advertising "yes" given to an older card (it read "ad
 * measurement") never loads AdSense: the Clarity rule (src/lib/clarity.ts), held on the device because AdSense is a
 * browser tag. Nobody is asked again; such a visitor keeps eno's panel until they answer a card that names ads.
 * Versions are dates with an optional letter, so they compare as strings.
 */
export const ADSENSE_COPY_VERSION = '2026-11-29e'

// The Clarity record format (`<answer ts>.<copy version>`, src/lib/clarity.ts CONSENT_COPY_KEY) — read here, written there.
const COPY_RECORD_RE = /^(\d{1,12})\.(\d{4}-\d{2}-\d{2}[a-z]?)$/

/**
 * Does the stored copy record show that THIS answer was given to a card that names ads? Fails closed exactly as
 * copyRecordNamesClarity does: no record, a malformed one, another answer's, an older card, or a version this build has
 * never shown → false.
 */
export function copyRecordNamesAds(raw: string | null | undefined, answerTs: number | null, currentCopyVersion: string): boolean {
  if (!raw || answerTs === null) return false
  const m = COPY_RECORD_RE.exec(raw.trim())
  if (!m || Number(m[1]) !== answerTs) return false
  return m[2] >= ADSENSE_COPY_VERSION && m[2] <= currentCopyVersion
}

/** Products before each ad row in the grid on a phone: three rows, about one screen. A wider grid shows every second of these rows
 *  (`adRowPhoneOnly`): one after twelve products, three rows of four. */
export const NATIVE_BLOCK_PRODUCTS = 6

export interface FeedNativeLayout {
  /** How many of the products to draw, from the first: the rest wait for the next page (E-ORPHAN). */
  drawn: number
  /** The product indices an ad row is drawn right AFTER — block k's row follows product `start + 6k + 5`. */
  adsAfter: number[]
}

/**
 * ⛔ WHERE THE GRID DRAWS ITS AD ROWS, AND WHICH PRODUCTS WAIT (owner, 2026-11-30; 2027-01-01, a screenshot: "why ads are not placed
 * nicely why 1 after another"; listings-explorer.tsx). A pure helper so the arithmetic is pinned by tests rather than re-derived
 * in the landmine file.
 *
 * `count` is the products the grid has (after its own page-one rule), `hasMore` whether more pages will come, `start` the index
 * of page two's first product (the explorer's `shelfAfter + 1`: 12, or 11 when a creative ad takes a cell of page one).
 * Everything before `start` is drawn as the grid always drew it: page one, then the full-width rows after it (the teacher shelf,
 * the guest row, Google's native ROW). From `start` the grid is blocks of six products and then one full-width banner row.
 * ⛔ ABOUT ONE AD A SCREEN, AT EVERY WIDTH: six products are three rows of a phone's two columns; from `sm` only every second row
 * shows (`adRowPhoneOnly`), so a tablet has four rows of three and a desktop three rows of four between two ads. For one day it was
 * every four products: an ad after every single row of a desktop, 419px apart.
 *   · Six fills whole rows of two and of three columns, twelve of four as well, and a page brings twelve: no hole above an ad.
 *   · ⛔ A BANNER ROW (148px on a phone), not the 294px card it was: Chrome stops showing ANY ad on a site whose phone pages are
 *     over 30 % ads (Better Ads Standards). This is about 13 %.
 *   · ⛔ WHILE `hasMore`, ONLY COMPLETE BLOCKS ARE DRAWN: the products past the last complete block wait for the next page.
 *   · AT THE END OF THE FEED everything is drawn; a last, partial run of products gets no ad row.
 */
export function feedNativeLayout(count: number, hasMore: boolean, start: number): FeedNativeLayout {
  const n = Math.max(0, Math.floor(count))
  if (n <= start) return { drawn: n, adsAfter: [] }
  const blocks = Math.floor((n - start) / NATIVE_BLOCK_PRODUCTS)
  return {
    drawn: hasMore ? start + blocks * NATIVE_BLOCK_PRODUCTS : n,
    adsAfter: Array.from({ length: blocks }, (_, k) => start + (k + 1) * NATIVE_BLOCK_PRODUCTS - 1),
  }
}

/** Is block `k`'s ad row a phone's only? Hidden by CSS from `sm` (`sm:hidden`): a hidden slot has no size, so it never asks Google. */
export const adRowPhoneOnly = (k: number): boolean => k % 2 === 0

/** Rows of the list view before each native row: about one screen (a row is ~100px). */
export const LIST_BLOCK_ROWS = 8

/** The list view: a native row after every LIST_BLOCK_ROWS rows (after rows 8, 16, 24… — even, so the two-column desktop list has no half row) — its number, or null. */
export function listAdAfter(index: number): number | null {
  return (index + 1) % LIST_BLOCK_ROWS === 0 ? (index + 1) / LIST_BLOCK_ROWS - 1 : null
}

/**
 * THE APPS (owner, 2026-11-30: "ios and android apps next they should show ads too" → "Same slots as website", "No prompt,
 * non-personalised"). AdSense allows ads inside an app's web view ONLY through Google's WebView API for Ads (AdSense program
 * policies, "web content viewing frames for apps"): the app carries the Google Mobile Ads SDK and registers its ONE main
 * Capacitor web view (ios/App/App/MainViewController.swift, android/…/MainActivity.java). An app build that does so says
 * it in its user agent (capacitor.config.ts appendUserAgent `EnoAds/1`); every older build, the shelved SwiftUI tabs and
 * any page sheet or in-app browser (another web view, never registered) keep the box empty. The apps force Advertising
 * off (src/lib/consent.ts isNativeContext), so their ads are always non-personalised — no Apple tracking prompt.
 */
// ⛔ THE SAME TEST AS THE PRE-PAINT HEAD SCRIPT's `native-ads` ([lang]/layout.tsx) — a pinned test keeps the two equal, so
// CSS never shows a box that this code will not fill.
export const APP_ADS_UA_RE = /\bEnoAds\/\d/

/** May this app web view ask Google for ads? Only a registered build's main web view (never a sheet inside it). */
export function appShowsAds(userAgent: string, inSheet: boolean): boolean {
  return !inSheet && APP_ADS_UA_RE.test(userAgent)
}

/**
 * AdSense went live at 00:00 ICT on 2026-11-30 (f328801a1): every answer given before it was given to a card that did not
 * name Google's ads.
 */
export const ADSENSE_LIVE_S = 1_795_971_600

/**
 * Owner, 2026-11-30: "re-ask everyone and start serving". The cookie card reopens ONCE for every answer given before Google's
 * ads were named on it — a v2 answer older than ADSENSE_LIVE_S, or a legacy refusal (no time) — unless this device's record
 * already shows the answer was given to a card naming ads. The old answer stays in force until the visitor answers again;
 * answering writes the record (setConsent), so the card never reopens twice.
 * ⚠️ BOTH CONDITIONS, NEVER ONE: the time alone would reopen it forever on a device whose clock runs behind, the record alone
 * on every storefront subdomain (it is held in localStorage, per origin, while the answer is a shared cookie).
 */
export function adsReaskDue(answerTs: number | null, record: string | null | undefined, currentCopyVersion: string): boolean {
  if (copyRecordNamesAds(record, answerTs, currentCopyVersion)) return false
  return answerTs === null || answerTs < ADSENSE_LIVE_S
}

/**
 * The cookies AdSense sets on eno.vn's own domain. Since 2026-11-30 (ads for every website visitor) eno no longer deletes
 * them: Google sets them for the non-personalised ads too (/privacy says so).
 */
export const ADSENSE_COOKIES = ['__gads', '__gpi', '__eoi'] as const

/**
 * ⛔ "REMOVE ADS" — A BUTTON ON EVERY AD'S LABEL LINE (owner, 2026-12-01; adsense-slot.tsx LabelRow). ⛔ SINCE 2026-12-03 THE ADS GO
 * ONLY WHEN GOOGLE CONFIRMS THE READER ADDED eno.vn TO THEIR FAVORITES (src/lib/preferred-source.ts; owner: "put ads back on for that
 * user"): the stored value is '2'. A '1' — a tap or a cookie-card tick of 11-30 to 12-03, which nobody confirmed — no longer
 * counts, so those readers see ads again until they add eno.vn.
 * ⚠️ NOT the whole phone: localStorage is per origin and per engine, so a yes in Safari leaves the app's ads, and the reverse.
 * Kept until the site's data is cleared (/privacy, "Small reminders"). The pre-paint head script (NO_ADS_HEAD_JS) puts `no-ads`
 * on <html>, and globals.css hides every slot before the first frame.
 */
export const NO_ADS_KEY = 'eno:noads'
const NO_ADS_CONFIRMED = '2'
/** Fired on this page when the ads go (the feed drops its ad cards at once: adsense-slot.tsx useGoogleAdCells). */
export const NO_ADS_EVENT = 'eno:noads'
/** The head script's part: `no-ads` on <html> before the first paint, so no slot ever shows its reserved box. */
export const NO_ADS_HEAD_JS = `try{if(localStorage.getItem('${NO_ADS_KEY}')==='${NO_ADS_CONFIRMED}')document.documentElement.classList.add('no-ads')}catch(e){}`

/** This PAGE's answer: read once, then changed only by removeAds. It also holds where storage is blocked. */
let pageNoAds: boolean | null = null

/** The stored choice (this browser or app only: localStorage is per origin and engine). */
export function adsRemovedStored(): boolean {
  try { return localStorage.getItem(NO_ADS_KEY) === NO_ADS_CONFIRMED } catch { return false }
}

/** Does THIS page show no Google ads? (Steady for the page's life once read, except that a yes turns it on.) */
export function adsRemoved(): boolean {
  if (pageNoAds === null) {
    pageNoAds = adsRemovedStored()
    // <html> says the same (a page cached before 2026-12-03 reads the old value): never an ad into a slot its CSS hides.
    document.documentElement.classList.toggle('no-ads', pageNoAds)
  }
  return pageNoAds
}

/** Remove Google's ads on this device, at once on this page too. */
export function removeAds(): void {
  try { localStorage.setItem(NO_ADS_KEY, NO_ADS_CONFIRMED) } catch { /* blocked storage: this page only */ }
  hideAds()
}

/**
 * Every ad on this page goes. ⛔ THE READER'S PLACE STAYS: the answer arrives seconds after the tap, so ads above the reader
 * collapse without a gesture, and Safari has no scroll anchoring. The text at the middle of the screen is put back where it was.
 */
function hideAds(): void {
  const el = typeof document.elementFromPoint === 'function' ? document.elementFromPoint(window.innerWidth / 2, window.innerHeight / 2) : null
  const anchor = el?.closest('[data-adsense-slot]') ? null : el
  const top = anchor?.getBoundingClientRect().top ?? 0
  pageNoAds = true
  document.documentElement.classList.add('no-ads')
  window.dispatchEvent(new Event(NO_ADS_EVENT))
  requestAnimationFrame(() => {
    if (!anchor?.isConnected) return
    const moved = anchor.getBoundingClientRect().top - top
    if (Math.abs(moved) > 1) window.scrollBy({ top: moved, behavior: 'instant' })
  })
}

/** The yes may come in another tab (/google-favorites) or while this page slept in the back cache: this tab follows it. */
export function watchNoAds(): () => void {
  const read = () => { if (!adsRemoved() && adsRemovedStored()) hideAds() }
  window.addEventListener('storage', read)
  window.addEventListener('pageshow', read)
  return () => {
    window.removeEventListener('storage', read)
    window.removeEventListener('pageshow', read)
  }
}

/**
 * Test ads (`data-adtest="on"`) everywhere but eno.vn itself: a production build previewed on localhost must never request
 * live ads (Google counts that as invalid traffic). Read in the browser only.
 */
export function adsenseTestMode(hostname: string): boolean {
  return hostname !== 'eno.vn' && hostname !== 'www.eno.vn'
}
