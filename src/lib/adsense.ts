// ── Google AdSense on eno.vn: one labelled row between feed pages, one inline slot on public content pages ──────────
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
// ⛔ FIXED SIZES, NEVER `data-ad-format`: a listing card is 160–300px wide, so no Google size fits a cell, and an ad dressed
// as a listing breaks the AdSense placement policy. Each slot is its own labelled box whose size is set in CSS before the
// push (Google's "exact size per screen width" method), so the box never changes height when an ad fills or does not.

/** The publisher id — public, it is in ads.txt and every page that loads the tag. */
export const ADSENSE_CLIENT = 'ca-pub-8024177228787683'

/** The two display units (AdSense › Ads › By ad unit, created 2026-11-29). */
export const ADSENSE_SLOTS = {
  /** "eno feed row" — the row between feed pages. */
  feed: '9590054053',
  /** "eno inline" — one slot on a public content page. */
  inline: '2167246647',
} as const

export type AdSenseSlotKind = keyof typeof ADSENSE_SLOTS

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

/**
 * Where the feed draws its ad rows: after each full page of cards, so every listing row stays full at 2, 3 and 4 columns
 * (E-ORPHAN, listings-explorer.tsx). `firstAfter` is the explorer's `shelfAfter` — the twelfth card, or the eleventh when
 * a creative ad takes the first cell — and `pageSize` its FIRST_PAGE_SIZE.
 */
export function feedAdAfter(index: number, firstAfter: number, pageSize: number): number | null {
  if (index < firstAfter || (index - firstAfter) % pageSize !== 0) return null
  return (index - firstAfter) / pageSize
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
 * Test ads (`data-adtest="on"`) everywhere but eno.vn itself: a production build previewed on localhost must never request
 * live ads (Google counts that as invalid traffic). Read in the browser only.
 */
export function adsenseTestMode(hostname: string): boolean {
  return hostname !== 'eno.vn' && hostname !== 'www.eno.vn'
}
