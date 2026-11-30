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

/** Grid cells in one in-feed block: a two-cell ad card, then NATIVE_BLOCK_PRODUCTS products. */
export const NATIVE_BLOCK_CELLS = 12
/** Products after each ad card: the owner's "no more than 1 ad per 10 products scrolled". */
export const NATIVE_BLOCK_PRODUCTS = 10

export interface FeedNativeLayout {
  /** How many of the products to draw, from the first: the rest wait for the next page (E-ORPHAN). */
  drawn: number
  /** The product indices an ad card is drawn right BEFORE — block k's card precedes product `start + 10k`. */
  adsBefore: number[]
  /** The grid cells the drawn products and ad cards take: a product is one cell, an ad card two. */
  cells: number
}

/**
 * ⛔ WHERE THE GRID DRAWS ITS AD CARDS, AND WHICH PRODUCTS WAIT (owner, 2026-11-30; listings-explorer.tsx). A pure helper so
 * the arithmetic is pinned by tests rather than re-derived in the landmine file.
 *
 * `count` is the products the grid has (after its own page-one rule), `hasMore` whether more pages will come, `start` the index
 * of the first product of page three (the explorer's `shelfAfter + 1 + FIRST_PAGE_SIZE`: 24, or 23 when a creative ad takes
 * a cell of page one). Everything before `start` is drawn as the grid always drew it: page one, the full-width rows after it
 * (the teacher shelf, the guest row, Google's native ROW), then page two's twelve products — so the cells before `start`
 * fill complete rows at 2, 3 and 4 columns. From `start` the grid is blocks of NATIVE_BLOCK_CELLS (12) cells: one ad card
 * two cells wide (the whole row of a two-column phone grid), then ten products. Twelve divides 2, 3 and 4, so every block
 * starts a row and every row is full at every width.
 *   · ⛔ WHILE `hasMore`, ONLY COMPLETE BLOCKS ARE DRAWN: the products past the last complete block wait for the next page
 *     (pages bring twelve, a block takes ten), so the grid never ends on a half row while the next page's reserved cells
 *     append below it.
 *   · AT THE END OF THE FEED everything is drawn; a last, partial run of products gets no ad card of its own — an ad card
 *     only ever precedes ten products, so the feed never shows more than one Google ad per ten products.
 * Spacing: the full-width row after page one precedes page two's twelve products, and each card ten, so there are always at
 * least ten products between two of Google's ads.
 */
export function feedNativeLayout(count: number, hasMore: boolean, start: number): FeedNativeLayout {
  const n = Math.max(0, Math.floor(count))
  if (n <= start) return { drawn: n, adsBefore: [], cells: n }
  const blocks = Math.floor((n - start) / NATIVE_BLOCK_PRODUCTS)
  const drawn = hasMore ? start + blocks * NATIVE_BLOCK_PRODUCTS : n
  const adsBefore = Array.from({ length: blocks }, (_, k) => start + k * NATIVE_BLOCK_PRODUCTS)
  return { drawn, adsBefore, cells: drawn + 2 * blocks }
}

/** The list view: a native row after every NATIVE_BLOCK_PRODUCTS rows (after rows 10, 20, 30…) — its number, or null. */
export function listAdAfter(index: number): number | null {
  return (index + 1) % NATIVE_BLOCK_PRODUCTS === 0 ? (index + 1) / NATIVE_BLOCK_PRODUCTS - 1 : null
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

/** The cookie card's "No ads" tick went live with aa97a19f7 (deploy done ~20:20 ICT on 2026-11-30): 20:30 ICT. */
export const NO_ADS_LIVE_S = 1_796_045_400
/** The first card copy that carried the tick (consent-value.ts history, 2026-11-30b). */
export const NO_ADS_COPY_VERSION = '2026-11-30b'

/**
 * Owner, 2026-11-30: "1 time reask" — so the visitors who answered before the "No ads" tick existed see it once. The card
 * reopens ONCE for every answer given before NO_ADS_LIVE_S, unless this device's record shows the answer was given to a card
 * carrying the tick. The old answer stays in force until the visitor answers again; answering writes the record, so it never
 * reopens twice. Both conditions, never one — the reasons adsReaskDue gives. On the website only (consent.ts consentCardDue).
 */
export function noAdsReaskDue(answerTs: number | null, record: string | null | undefined, currentCopyVersion: string): boolean {
  if (answerTs === null) return true
  // Fails closed like copyRecordNamesAds: no record, a malformed one, another answer's, or an older card → asked once more.
  const m = record ? COPY_RECORD_RE.exec(record.trim()) : null
  const shown = m && Number(m[1]) === answerTs ? m[2] : null
  if (shown !== null && shown >= NO_ADS_COPY_VERSION && shown <= currentCopyVersion) return false
  // The record proves this answer was given to a card WITHOUT the tick (a tab still on the old build after 20:30, a clock
  // running ahead): asked once more whatever the time says (commit gate). Answering writes a record with the tick, so once.
  if (shown !== null && shown < NO_ADS_COPY_VERSION) return true
  return answerTs < NO_ADS_LIVE_S
}

/**
 * The cookies AdSense sets on eno.vn's own domain. Since 2026-11-30 (ads for every website visitor) eno no longer deletes
 * them: Google sets them for the non-personalised ads too (/privacy says so).
 */
export const ADSENSE_COOKIES = ['__gads', '__gpi', '__eoi'] as const

/**
 * ⛔ "NO ADS" — THE COOKIE CARD'S TICK UNDER ITS BUTTONS (owner, 2026-11-30: "add 1 more button to ask users to make us preferred
 * source on google to remove ads which will not show adsense and admob ads to the user once accepted", then "or make it an
 * iframe tick … something shorter so cookie popup looks professional minimal like now" — a fourth button measured 371px of
 * buttons in the phone card's 342, 443 in Vietnamese, and broke the one-row card; Google's page refuses to be framed
 * (X-Frame-Options SAMEORIGIN), so the tick opens it instead). Ticking opens Google's source-preferences page for eno.vn (Google's own deeplink,
 * developers.google.com/search/docs/appearance/preferred-sources; eno.vn is listed there) and turns Google's ads off on
 * this browser or app — the website and, through the same slots, the apps' WebView API for Ads ("AdMob"). ⚠️ NOT the whole
 * phone: localStorage is per origin and per engine, so a tick in Safari leaves the app's ads, and the reverse.
 * ⚠️ AN HONOUR SYSTEM: Google reports nothing back (no callback or API says whether the reader ticked eno.vn), so the tap
 * itself removes the ads. Kept in localStorage until the site's data is cleared (/privacy, "Small reminders"); the
 * pre-paint head script (NO_ADS_HEAD_JS) puts `no-ads` on <html>, and globals.css hides every slot before the first frame.
 */
export const NO_ADS_KEY = 'eno:noads'
/** Fired on this page when the reader removes ads (the feed drops its ad cards at once: adsense-slot.tsx useGoogleAdCells). */
export const NO_ADS_EVENT = 'eno:noads'
/** Google's deeplink to choose eno.vn as a preferred source. */
export const PREFERRED_SOURCE_URL = 'https://www.google.com/preferences/source?q=eno.vn'
/** The head script's part: `no-ads` on <html> before the first paint, so no slot ever shows its reserved box. */
export const NO_ADS_HEAD_JS = `try{if(localStorage.getItem('${NO_ADS_KEY}')==='1')document.documentElement.classList.add('no-ads')}catch(e){}`

/**
 * This PAGE's answer: read once (from the head script's class, then storage), then changed only by the tick — on or off, at
 * once, both ways (removeAds / restoreAds fire NO_ADS_EVENT, and every slot and the feed's cells follow it; commit gate
 * 2026-11-30: an untick that waited for a reload left a client-navigating app without ads for days). It also holds where
 * storage is blocked.
 */
let pageNoAds: boolean | null = null

/** The stored choice, as the cookie card's tick shows it (this browser or app only: localStorage is per origin and engine). */
export function adsRemovedStored(): boolean {
  try { return localStorage.getItem(NO_ADS_KEY) === '1' } catch { return false }
}

/** Does THIS page show no Google ads? (Steady for the page's life once read, except that ticking turns it on.) */
export function adsRemoved(): boolean {
  // Seeded from what the head script drew (`no-ads` on <html>, before any slot): the page never asks Google into a slot its CSS
  // hides, even if another tab unticked before this read (commit gate, 2026-11-30).
  if (pageNoAds === null) pageNoAds = document.documentElement.classList.contains('no-ads') || adsRemovedStored()
  return pageNoAds
}

/** Bring Google's ads back (the tick unticked), at once: the slots that waited ask Google when near, the feed redraws its cells. */
export function restoreAds(): void {
  pageNoAds = false
  try { localStorage.removeItem(NO_ADS_KEY) } catch { /* blocked storage: nothing was kept */ }
  document.documentElement.classList.remove('no-ads')
  window.dispatchEvent(new Event(NO_ADS_EVENT))
}

/** Remove Google's ads on this device, at once on this page too. */
export function removeAds(): void {
  pageNoAds = true
  try { localStorage.setItem(NO_ADS_KEY, '1') } catch { /* blocked storage: this page only */ }
  document.documentElement.classList.add('no-ads')
  window.dispatchEvent(new Event(NO_ADS_EVENT))
}

/**
 * Test ads (`data-adtest="on"`) everywhere but eno.vn itself: a production build previewed on localhost must never request
 * live ads (Google counts that as invalid traffic). Read in the browser only.
 */
export function adsenseTestMode(hostname: string): boolean {
  return hostname !== 'eno.vn' && hostname !== 'www.eno.vn'
}
