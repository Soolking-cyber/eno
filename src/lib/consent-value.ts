// ── Consent v2 — the stored value, and the ONE rule for reading it ───────────────────────────────
//
// PURE AND SERVER-SAFE: no `window`, no `document`, no React. The browser (src/lib/consent.ts), the
// server's Meta CAPI gate (src/lib/meta-capi.ts) and the signup attribution copy
// (src/app/api/profile/account-type/route.ts) all resolve consent through `resolveConsent()` below,
// so there is exactly one place where "what did this visitor agree to?" is decided. Three readers
// with three rules is how the v1 server gate came to read a different cookie from the browser.
//
// THREE PURPOSES, EACH ASKED FOR SEPARATELY, ALL OFF UNTIL SWITCHED ON:
//   p — personalization: the For You / Recently viewed rows, ranked from on-site searches and views
//   a — analytics: Google Analytics 4, the first-touch attribution cookie (eno_attr), and Microsoft Clarity
//   d — advertising: Meta Conversions API (browser beacon and server) and Google ad signals
//
// ⛔ ONLY A v2 VALUE CAN GRANT ANYTHING. The v1 values ('all' | 'personalized' | 'essential', and the
// older 'accepted') were collected on a first screen that never named analytics or advertising, and
// for about seven weeks behind a pre-ticked ad toggle (fixed in d2dcc590). So:
//   · legacy 'essential' / 'accepted' → an ANSWER: a refusal. Nothing granted, never asked again.
//   · legacy 'all' / 'personalized' / anything else → NO ANSWER. Nothing runs, and the card asks once.
//
// ⛔ THE v2 VALUE LIVES UNDER NEW NAMES, AND THE OLD NAMES ONLY EVER HOLD 'essential' FROM NOW ON.
// Old code keeps running for a while after a deploy — tabs left open, and HTML the edge Worker serves
// stale-while-revalidate that still points at old chunks. Old code reads the old names only, and it
// reads 'essential' as "no tracking" (and would have read an unknown value like 'v2.000…' as
// personalization ALLOWED — consent.ts v1 compared `!== 'essential'`). Writing the literal refusal
// into the old slots on every v2 write means a stale tab can only ever under-track, never over-track.

export const CONSENT_V2_KEY = 'eno-consent-v2' // cookie (domain-scoped when possible) + localStorage
export const LEGACY_LOCAL_KEY = 'eno-cookie-consent' // v1 localStorage key AND v1 host-only cookie
export const LEGACY_SHARED_KEY = 'eno-consent' // v1 domain-scoped cookie

export const CONSENT_VERSION = 2
/**
 * The version of the WORDS the visitor saw. Bump it whenever the banner copy or the purposes change,
 * so a consent record says which notice the "yes" was given to. It is recorded, not enforced: a copy
 * change that needs everyone asked again is a CONSENT_VERSION bump, not this.
 * ⛔ A TEST HOLDS THIS TO THE WORDS: cookie-consent.test.tsx fingerprints every tr() string in the
 * card and fails when they change under an unchanged version. Bump this, then add the new fingerprint.
 *   2026-09-23 — consent v2 as first written.
 *   2026-09-24 — Advertising names Google only "if Analytics is on too"; Vietnamese "băm", not "mã hoá".
 *   2026-10-01 — v2 moved onto main's slim bottom bar: the question names all three purposes and the
 *                sensitive-data reason; Personalization "suggests" (never "ranks" — /legal/ranking);
 *                Save / Decline all / Allow all of equal weight; no trailing spaces inside tr().
 *                (2026-09-24 never shipped: it was parked on hold/email-consent.)
 *   2026-10-01b — the link is named after the page it opens (“Privacy Policy” / “Chính sách bảo vệ
 *                dữ liệu cá nhân”, the /privacy title), and the Vietnamese uses the site's spelling
 *                (“Cá nhân hóa”, not “hoá”). Same day, so a suffix rather than a new date.
 *   2026-10-01c — the friendly rewrite (owner: "help us to deliver you best service … friendly to
 *                accept"): a visible title “Help us make eno better for you” (the accessible name
 *                still starts “Cookie consent”), the question names each use by its benefit then its
 *                vendor, says the choice can be changed in Cookie settings; the three choices read
 *                “Sounds good” / “No thanks” / “Choose” with aria-labels stating accept all / decline
 *                all / pick (recorded actions unchanged); each purpose line opens with what it does
 *                for the visitor. Still a question, still all-off, still equal weight.
 *   2026-10-03 — the minimal rewrite (owner: "have less text on cookie minimal"): the question is cut
 *                to the facts it must carry — what "Sounds good" turns on (listing suggestions,
 *                analytics by Google Analytics, ad measurement by Meta and Google), that the visitor's
 *                activity is sensitive personal data under Vietnamese law so all stay off until they
 *                choose, and that it can be changed anytime in Cookie settings — and the title to
 *                “Help us improve eno”. The in-app sentence is cut the same way. Buttons, aria-labels,
 *                the Privacy Policy link and the Choose view are unchanged. Recorded only: existing
 *                answers stand and nobody is re-asked.
 *   2026-10-12 — Advertising names TikTok beside Meta: the question reads "ad measurement (Meta, TikTok, Google)"
 *                and the Advertising line "…with Meta, and teacher sign-ups with TikTok (and with Google, if
 *                Analytics is on too)". Nobody is re-asked — and a "yes" given to the earlier words never reaches
 *                TikTok: the server holds the consent RECORD of the answer to this version or later
 *                (TIKTOK_COPY_VERSION, src/lib/tiktok-consent.ts), with a date floor under it.
 *   2026-11-25 — Analytics names Microsoft Clarity beside Google Analytics: the question reads "analytics (Google
 *                Analytics, Microsoft Clarity)" and the Analytics line says Clarity records how pages are used, as
 *                heatmaps and replays of visits, with all text hidden, and that Microsoft may also use the data for its own purposes
 *                (an independent controller — Clarity Terms §4.4(c)). Nobody is re-asked — and a "yes" given to the
 *                earlier words never starts Clarity: the device keeps which version the current answer was given to
 *                (CLARITY_COPY_VERSION / CONSENT_COPY_KEY, src/lib/clarity.ts) and Clarity loads only for this one or later.
 *   2026-11-29 — the Town card (owner: a screenshot of town.com, "build a professional cookie popup like this"): the visible
 *                title "Help us improve eno" goes (the dialog's name is "Cookie consent" alone), the question's words are
 *                unchanged and flow as one paragraph, a ✕ closes without answering (as Escape always did), and the three
 *                choices read “Customize” / “Reject” / “Accept” in that order, named “Customize — pick what to allow” /
 *                “Reject all” / “Accept all”; the detailed view's read “Save my choices” / “Reject all” / “Accept all”. Recorded
 *                actions unchanged (allow_all / decline_all; Customize records nothing). Recorded only: existing answers stand
 *                and nobody is re-asked.
 *                ⚠️ Never shipped: replaced the same day by 2026-11-29b, before any push or deploy.
 *   2026-11-29b — the shorter question (owner: "initial message in the browser as short concise as possible too much
 *                text"): each use with its vendors, "Your activity is sensitive personal data, so all stay off until you
 *                choose. Change anytime in Cookie settings." — "under Vietnamese law" goes from this layer (the Customize view
 *                keeps the full sentence); the card centres at the bottom on a desktop. Recorded only: nobody is re-asked.
 *   2026-11-29c — shorter again (owner: "make this as short as possible too much text"): "Allow cookies for listing
 *                suggestions, analytics (Google Analytics, Microsoft Clarity) and ad measurement (Meta, TikTok, Google)? Your
 *                activity is sensitive personal data. Change anytime in Cookie settings." — "so all stay off until you choose"
 *                goes; the Vietnamese reads "Cho phép eno dùng cookie để … không?". Same uses, same vendors, same notice. Recorded
 *                only: nobody is re-asked.
 *   2026-11-29d — shorter still (owner: "even shorter remove the word sensisitive"): "Allow cookies for listing suggestions,
 *                analytics (Google Analytics, Microsoft Clarity) and ad measurement (Meta, TikTok, Google)? Change anytime in
 *                Cookie settings." — the sensitive-data sentence leaves this layer, at the owner's word (the Decree 356
 *                Art 6(4) risk stated to them with the change); the Customize view and /privacy keep it. Same uses, same vendors. Recorded
 *                only: nobody is re-asked.
 *   2026-11-29e — ads named (owner, 2026-11-29: Google AdSense "Only with Advertising consent"; first-layer wording chosen
 *                when asked — "…and ads (Google, Meta, TikTok)?"): "Allow cookies for listing suggestions, analytics (Google
 *                Analytics, Microsoft Clarity) and ads (Google, Meta, TikTok)? Change anytime in Cookie settings."; the
 *                Advertising row opens "Shows Google ads on eno.vn (Google AdSense), which Google may personalise with its
 *                cookies." ⛔ A NEW USE under Advertising: AdSense loads only for an answer given to this card or a later one
 *                (src/lib/adsense.ts ADSENSE_COPY_VERSION, the device record of src/lib/clarity.ts). Nobody is re-asked.
 *   2026-11-30 — Google's ads for everyone (owner, 2026-11-30: "no need to ask just serve everyone"): Google AdSense shows on
 *                the website to every visitor, and Advertising now decides only whether Google may PERSONALISE it. The
 *                question reads "Allow cookies for listing suggestions, analytics (Google Analytics, Microsoft Clarity) and
 *                personalised ads and ad measurement (Google, Meta, TikTok)? Change anytime in Cookie settings."; the Advertising row opens
 *                "Google ads (Google AdSense) show either way; this lets Google personalise them." (short, per the owner's
 *                standing "make this as short as possible", 2026-11-29c). The rest of the row (Meta, TikTok, Google measurement) is unchanged. Recorded only: nobody is
 *                re-asked by this version; personalised AdSense still needs an Advertising answer to 2026-11-29e or later
 *                (ADSENSE_COPY_VERSION unchanged). ⚠️ The one-time reopen the owner asked for the same day ("re-ask everyone
 *                and start serving") is keyed to WHEN an answer was given — before 2026-11-30 00:00 ICT, on the website
 *                (src/lib/consent.ts consentCardDue / adsense.ts adsReaskDue) — not to this version, so an answer given to 2026-11-29e stands.
 *   2026-11-30b — "No ads" (owner, 2026-11-30: "add 1 more button to ask users to make us preferred source on google to remove
 *                ads", then "make it an iframe tick … something shorter"): a tick under the three buttons, "No ads — prefer eno.vn on
 *                Google" / "Tắt quảng cáo — ưu tiên eno.vn trên Google", which opens Google's preferred-source page for eno.vn
 *                and turns Google's ads off on the device (src/lib/adsense.ts NO_ADS_KEY); unticked, they come back. It answers
 *                no consent question and changes none of the words that ask one. Recorded only: nobody is re-asked by this
 *                version. ⚠️ The one-time reopen the owner asked for that evening ("1 time reask", so earlier answers meet the
 *                tick) is keyed to WHEN an answer was given — before 20:30 ICT, on the website (adsense.ts noAdsReaskDue).
 *   2026-12-01 — the "No ads" tick leaves the card (owner, 2026-12-01: "the tick in cookie that removes ad, remove from cookie
 *                and put next to every adsense ad"): it is now a "Remove ads — prefer eno.vn on Google" button on every ad's
 *                label line (src/components/marketplace/adsense-slot.tsx LabelRow). The card is again the question and its
 *                three buttons; no word that asks a consent question changed. Recorded only: nobody is re-asked, and the
 *                tick's one-time reopen ended with it (src/lib/consent.ts consentCardDue).
 *   2026-12-13 — Analytics names eno's own count of visit outcomes: the question reads "analytics (Google Analytics, Microsoft
 *                Clarity, eno)" and the Analytics line says what that count notes. ⛔ A NEW USE under Analytics: a visit is
 *                recorded only for an answer given to this card or a later one (OUTCOME_COPY_VERSION below, read by
 *                src/lib/consent.ts hasOutcomeConsent) — an earlier "yes" keeps what it named. Nobody is re-asked.
 */
export const CONSENT_COPY_VERSION = '2026-12-13'

/** The card version that first NAMED eno's own count of visit outcomes (src/lib/outcome-beacon.ts, rental-journey-beacon.ts). */
export const OUTCOME_COPY_VERSION = '2026-12-13'

/**
 * A choice is remembered for 12 months from the moment it was made, then asked again. The cookie's
 * max-age is the REMAINING lifetime and re-syncing never extends it — v1's sync rewrote a fresh
 * 1-year cookie on every visit, which made any consent effectively permanent.
 */
export const CONSENT_MAX_AGE_S = 365 * 24 * 60 * 60

/**
 * The native apps. The Capacitor shell appends `EnoNativeApp/1` (capacitor.config.ts
 * `appendUserAgent`); the SwiftUI app's embedded web tabs append `EnoNativeTabs/1`. Inside either,
 * analytics and advertising are forced OFF whatever is stored (Apple's App Tracking Transparency
 * covers web views, and the apps show no ATT prompt).
 */
export const NATIVE_UA_RE = /EnoNativeApp|EnoNativeTabs/

export type ConsentPurpose = 'p' | 'a' | 'd'
export type ConsentFlags = { p: boolean; a: boolean; d: boolean }
/** A v2 answer as stored: the flags, when it was given (unix seconds), and a random consent id. */
export type StoredConsent = ConsentFlags & { ts: number; cid: string }
/** What a reader gets back. A legacy refusal has no timestamp and no id. */
export type ConsentAnswer = ConsentFlags & { ts: number | null; cid: string | null; source: 'v2' | 'legacy' }

export const NO_PURPOSES: ConsentFlags = Object.freeze({ p: false, a: false, d: false })

/** `v2.<p><a><d>.<unix seconds>.<consent id>` — cookie-safe characters only, so nothing is encoded. */
const V2_RE = /^v2\.([01])([01])([01])\.(\d{1,12})\.([A-Za-z0-9_-]{8,64})$/
const CID_RE = /^[A-Za-z0-9_-]{8,64}$/

export function isConsentId(v: unknown): v is string {
  return typeof v === 'string' && CID_RE.test(v)
}

export function serializeConsent(s: StoredConsent): string {
  const bit = (b: boolean) => (b ? '1' : '0')
  return `v2.${bit(s.p)}${bit(s.a)}${bit(s.d)}.${Math.floor(s.ts)}.${s.cid}`
}

/** A well-formed v2 value, or null. Anything malformed is NOT a v2 value (and grants nothing). */
export function parseConsentV2(raw: string | null | undefined): StoredConsent | null {
  if (!raw) return null
  const m = V2_RE.exec(raw.trim())
  if (!m) return null
  const ts = Number(m[4])
  if (!Number.isSafeInteger(ts) || ts <= 0) return null
  return { p: m[1] === '1', a: m[2] === '1', d: m[3] === '1', ts, cid: m[5] }
}

export function isConsentExpired(s: StoredConsent, nowS: number): boolean {
  return nowS - s.ts > CONSENT_MAX_AGE_S
}

export type ConsentSources = {
  /** The `eno-consent-v2` cookie. */
  v2Cookie?: string | null
  /** The `eno-consent-v2` localStorage entry (the browser only). */
  v2Local?: string | null
  /** The v1 values, IN v1's OWN READ ORDER: shared cookie, localStorage, host-only cookie. */
  legacy?: ReadonlyArray<string | null | undefined>
}

/**
 * THE rule. Returns null for "not answered yet" (ask), otherwise the answer.
 *
 * ⛔ THE COOKIE WINS OVER localStorage (v1 learned this the hard way): localStorage is per-ORIGIN, so a
 * storefront's copy can be stale after a withdrawal made on eno.vn updated the shared cookie.
 * ⚠️ ANY v2 VALUE — EVEN AN EXPIRED OR MALFORMED ONE — SHUTS THE LEGACY FALLBACK. Every v2 write also
 * writes 'essential' into the legacy slots (see the header), so once a v2 value has existed the legacy
 * slots say nothing about the visitor; falling back to them would turn an expired "yes" into a
 * permanent, never-re-asked "no" instead of asking again.
 */
export function resolveConsent(src: ConsentSources, nowS: number): ConsentAnswer | null {
  // ⛔ A cookie that is PRESENT but malformed fails closed: falling back to the local copy could resurrect an
  // older grant this device has since replaced (codex, 2026-10-01). Only a MISSING cookie defers to local.
  const v2 = src.v2Cookie ? parseConsentV2(src.v2Cookie) : parseConsentV2(src.v2Local)
  if (v2) return isConsentExpired(v2, nowS) ? null : { ...v2, source: 'v2' }
  if (src.v2Cookie || src.v2Local) return null
  for (const raw of src.legacy ?? []) {
    if (!raw) continue
    if (raw === 'essential' || raw === 'accepted') return { ...NO_PURPOSES, ts: null, cid: null, source: 'legacy' }
    return null // 'all' | 'personalized' | junk: the visitor is asked again
  }
  return null
}

/** The two production sites, apex and www — the only hosts a signed-in session is ever meant to write from. */
const CANONICAL_HOSTS = new Set(['eno.vn', 'www.eno.vn', 'eno.forum', 'www.eno.forum'])
/**
 * One DNS label under either site: every storefront (`<handle>.eno.vn` / `.eno.forum` — storefront-host.ts) and both
 * teacher sign-up pages. ⚠️ BOTH ZONES SINCE 2026-10-15: a page on any of them may now post its consent record
 * (src/proxy.ts subdomainSelfWrite), and the `.eno.vn`-only pattern silently dropped every eno.forum one.
 * ⚠️ A PATTERN, NOT storefrontHandleFromHost: this module is a dependency-free leaf shipped to every browser (the cookie
 * card), and the infra labels the stricter check would exclude (sb, mail…) never reach the app — nginx serves them
 * from their own vhosts.
 */
const SUBDOMAIN_HOST_RE = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.eno\.(?:vn|forum)$/

/**
 * A Host header's name, lowercased, port dropped — or null for anything that is not a plain `name[:port]`.
 * ⛔ NOT PARSED AS A URL: `new URL('http://x@eno.vn').hostname` is `eno.vn`, so userinfo, a path or a space in a Host
 * would have read as the apex — and isCanonicalEnoHost decides whether a session is read (review, 2026-10-15).
 */
function hostName(host: string | null | undefined): string | null {
  const m = host ? /^([A-Za-z0-9.-]+)(?::(\d{1,5}))?$/.exec(host) : null
  if (!m || (m[2] !== undefined && Number(m[2]) > 65535)) return null // an impossible port is malformed too
  return m[1].toLowerCase()
}

/**
 * Is this Host the apex or www of either site? ⛔ /api/consent takes a record's actorId (the signed-in account) ONLY
 * here, so a record posted from a subdomain page is anonymous — today because subdomains carry no session, and after the
 * planned cookie widening because of this check (src/proxy.ts subdomainSelfWrite relies on it).
 */
export function isCanonicalEnoHost(host: string | null | undefined): boolean {
  const name = hostName(host)
  return name !== null && CANONICAL_HOSTS.has(name)
}

/**
 * Is this Host header one of the real production sites? (eno.vn, www.eno.vn, eno.forum,
 * www.eno.forum, or one label under either — the storefronts and both teacher pages.)
 *
 * ⛔ THIS IS HOW /api/consent TELLS PRODUCTION FROM A LOCAL RUN THAT IS WIRED TO PRODUCTION. A local
 * `npm run preview:vn` is a production build (NODE_ENV=production) and its DATABASE_URL is the SSH
 * tunnel to the production database, so without this check one click on "Allow all" in a preview
 * wrote a permanent row into the production compliance log. A local run answers on localhost or an
 * IP; only the live sites answer on these names (nginx on the box forwards the visitor's Host, and
 * its default server refuses any other name).
 * ⚠️ EXACT NAMES, NOT A SUFFIX TEST: `eno.vn.evil.com` and `evil-eno.vn` are not eno hosts. The port
 * is ignored, and so is case.
 */
export function isProductionEnoHost(host: string | null | undefined): boolean {
  const name = hostName(host)
  return name !== null && (CANONICAL_HOSTS.has(name) || SUBDOMAIN_HOST_RE.test(name))
}

/** One cookie's value from a Cookie header (the FIRST occurrence), or null. */
export function cookieFromHeader(cookieHeader: string | null | undefined, name: string): string | null {
  if (!cookieHeader) return null
  const escaped = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const m = cookieHeader.match(new RegExp(`(?:^|;\\s*)${escaped}=([^;]*)`))
  if (!m) return null
  try { return decodeURIComponent(m[1]) } catch { return m[1] }
}

/**
 * The server's view of a request's consent: the purposes it may act on, with the native-app override
 * applied. Fails CLOSED — no cookie, a legacy value, an expired or malformed value all grant nothing.
 * The server has no localStorage, so only cookies count; that is safe because only a v2 value can
 * grant, and the v2 value is always written to a cookie.
 */
export function serverConsent(headers: Headers, nowMs: number = Date.now()): ConsentFlags {
  const { p, a, d } = serverConsentAt(headers, nowMs)
  return { p, a, d }
}

/**
 * The same answer, with WHEN it was given (`ts`, unix SECONDS — the cookie's own unit, never milliseconds). For a
 * recipient the notice names only from a date (src/lib/tiktok-events.ts): a "yes" given to earlier words is not a
 * "yes" to a recipient added later, so that sender asks for an answer at or after the day it was named.
 * `ts` is null when nothing is granted: no answer, an expired one, or a legacy value.
 */
export function serverConsentAt(headers: Headers, nowMs: number = Date.now()): ConsentFlags & { ts: number | null } {
  const cookie = headers.get('cookie')
  const answer = resolveConsent(
    {
      v2Cookie: cookieFromHeader(cookie, CONSENT_V2_KEY),
      legacy: [cookieFromHeader(cookie, LEGACY_SHARED_KEY), cookieFromHeader(cookie, LEGACY_LOCAL_KEY)],
    },
    Math.floor(nowMs / 1000),
  )
  if (!answer) return { ...NO_PURPOSES, ts: null }
  const native = NATIVE_UA_RE.test(headers.get('user-agent') || '')
  return { p: answer.p, a: answer.a && !native, d: answer.d && !native, ts: answer.ts }
}

/**
 * Google Consent Mode v2 state for a set of purposes. Analytics storage follows `a`; the three ad
 * signals follow `d`. Used as the `update` after an all-denied `default`.
 */
export function consentModeState(f: Pick<ConsentFlags, 'a' | 'd'>): Record<string, 'granted' | 'denied'> {
  const ad = f.d ? 'granted' : 'denied'
  return {
    analytics_storage: f.a ? 'granted' : 'denied',
    ad_storage: ad,
    ad_user_data: ad,
    ad_personalization: ad,
  }
}
