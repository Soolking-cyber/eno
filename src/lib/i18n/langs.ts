// Single isomorphic source of truth for the supported-language roster — safe to
// import from client components, server code, and API routes alike (no React,
// no 'server-only'). Previously triplicated across language-context.tsx,
// lib/translate.ts, and api/profile/locale/route.ts, which drifted by hand.
//
// English (default/source) + Vietnamese (home market) + the top inbound-tourist
// languages to Vietnam by 2025 arrivals (GSO): China→Simplified, then
// Korea, Japan, Russia, Cambodia, Malaysia, Thailand, France, with Hindi held
// for India (which otherwise skews English).
export type Language =
  | 'en' | 'vi' | 'zh-Hans' | 'ko' | 'ja' | 'ru' | 'km' | 'ms' | 'th' | 'fr' | 'hi'
  // Live 2026-12-02, UI-only (UI_ONLY_LANGS below; owner: "i dont see language selector reflecting all languages").
  | 'zh-Hant' | 'fil' | 'id' | 'lo' | 'de' | 'pl' | 'ta' | 'es' | 'my' | 'tr' | 'ar' | 'he'

// Server-side alias (lib/translate.ts historically named the type `Lang`).
export type Lang = Language

// Language-picker labels are proper nouns/native names, not translatable copy. `name` is the English name (prompts, admin),
// `locale` the BCP-47 locale a model or a teacher import is told (src/lib/languages.ts keeps a tested copy of this roster: it is a sync pair with apps/forum).
export const LANGUAGES: { code: Language; label: string; native: string; name: string; locale: string }[] = [
  { code: 'en', label: 'EN', native: 'English', name: 'English', locale: 'en-GB' },
  { code: 'vi', label: 'VI', native: 'Tiếng Việt', name: 'Vietnamese', locale: 'vi-VN' },
  // Two Chinese rows since zh-Hant went live: each names its script, or the picker shows "中文" twice.
  { code: 'zh-Hans', label: 'ZH', native: '简体中文', name: 'Simplified Chinese', locale: 'zh-Hans-CN' },
  { code: 'zh-Hant', label: 'ZH-TW', native: '繁體中文', name: 'Traditional Chinese (Taiwan)', locale: 'zh-Hant-TW' },
  { code: 'ko', label: 'KO', native: '한국어', name: 'Korean', locale: 'ko-KR' },
  { code: 'ja', label: 'JA', native: '日本語', name: 'Japanese', locale: 'ja-JP' },
  { code: 'ru', label: 'RU', native: 'Русский', name: 'Russian', locale: 'ru-RU' },
  { code: 'km', label: 'KM', native: 'ភាសាខ្មែរ', name: 'Khmer', locale: 'km-KH' },
  { code: 'ms', label: 'MS', native: 'Bahasa Melayu', name: 'Malay', locale: 'ms-MY' },
  { code: 'th', label: 'TH', native: 'ไทย', name: 'Thai', locale: 'th-TH' },
  { code: 'fr', label: 'FR', native: 'Français', name: 'French', locale: 'fr-FR' },
  { code: 'hi', label: 'HI', native: 'हिन्दी', name: 'Hindi', locale: 'hi-IN' },
  { code: 'fil', label: 'FIL', native: 'Filipino', name: 'Filipino', locale: 'fil-PH' },
  { code: 'id', label: 'ID', native: 'Bahasa Indonesia', name: 'Indonesian', locale: 'id-ID' },
  { code: 'lo', label: 'LO', native: 'ລາວ', name: 'Lao', locale: 'lo-LA' },
  { code: 'de', label: 'DE', native: 'Deutsch', name: 'German', locale: 'de-DE' },
  { code: 'pl', label: 'PL', native: 'Polski', name: 'Polish', locale: 'pl-PL' },
  { code: 'ta', label: 'TA', native: 'தமிழ்', name: 'Tamil', locale: 'ta-IN' },
  { code: 'es', label: 'ES', native: 'Español', name: 'Spanish', locale: 'es-ES' },
  { code: 'my', label: 'MY', native: 'မြန်မာ', name: 'Burmese', locale: 'my-MM' },
  { code: 'tr', label: 'TR', native: 'Türkçe', name: 'Turkish', locale: 'tr-TR' },
  { code: 'ar', label: 'AR', native: 'العربية', name: 'Arabic', locale: 'ar' },
  { code: 'he', label: 'HE', native: 'עברית', name: 'Hebrew', locale: 'he-IL' },
]

// Flat code list, derived so it can never drift from the roster above.
export const LANGS: Lang[] = LANGUAGES.map((l) => l.code)

/**
 * ⛔ STAGED LANGUAGES — ON THE ROSTER'S WAITING LIST, SERVED NOWHERE (owner 2026-12-01: "add all those languages into eno.vn",
 * from the 2026 arrivals list; Arabic/Hebrew "Text now, mirror later"; warm-up "Local Haiku, free").
 * A staged code is NOT a `Language`: no picker, no browser-language pick, no /api/translate (whose paid path would bill it), no
 * listing job — the type keeps every one of those from reaching it by accident. Its UI strings are warmed meanwhile by local
 * Haiku (scripts/warm-ui-haiku.ts → `Translation` rows), and a language GOES LIVE when it reaches ~95% of them: move its code
 * from StagedLanguage into Language and its row into LANGUAGES — the compiler then names every per-language map it needs
 * (AZURE_CODE, Gemini's LANGUAGE_NAME…) — and it starts UI-only (UI_ONLY below) until its "full" week.
 * GOING LIVE, ALSO: zh-Hant → relabel zh-Hans's picker row (简体中文 / 繁體中文) or two "中文" rows show; pl/tr → a Latin
 * Extended-A face (U+0100-017F, its own localFont with that unicode-range, so only pages drawing ą ł ş ğ fetch it — gen-fonts.sh
 * left the range out of Open Runde at +8.9 KB) or those letters render in the fallback face; lo/ta/my → check line-clamp and
 * fixed heights with tall glyphs; lo/ta/my/ar/he → a mt-gate DENSITY entry measured from the warmed rows (median value/source
 * length; unbiased, since the warm script's checks — mt-job refusal() — apply no length band); ar/he → their mirrored-layout week; /app's COPY, BLVCK_COPY and the iOS picker
 * (apps/ios AppSettings.swift, needs an app release); Apple's "Continue with Apple" title (apple-title.test.ts).
 */
// ⚠️ EMPTY SINCE 2026-12-02: all twelve went live together (UI-only). The next language waits here the same way.
export type StagedLanguage = never
export type AnyLanguage = Language | StagedLanguage

export const STAGED_LANGUAGES: { code: StagedLanguage; label: string; native: string; name: string; locale: string }[] = []
export const STAGED_LANGS: StagedLanguage[] = STAGED_LANGUAGES.map((l) => l.code)

/**
 * Right-to-left scripts. ⚠️ "TEXT NOW, MIRROR LATER" (owner 2026-12-01): an Arabic or Hebrew page keeps today's left-to-right
 * LAYOUT — the mirrored layout (Base UI DirectionProvider, scroll math, logical utilities, icon flips) is its own week — but its
 * TEXT gets the right paragraph direction from globals.css (`:lang(ar)`, `:lang(he)` → unicode-bidi: plaintext).
 */
export const RTL_LANGS: readonly AnyLanguage[] = ['ar', 'he']

/** A listing created from this moment on is translated into every site language, an older one into LISTING_LANGS (the rule: src/lib/mt-job.ts). */
export const EVERY_LANGUAGE_FROM = Date.parse('2026-12-02T00:00:00+07:00')
/** …and every listing of these shops, whenever it was created (owner, 2026-12-03: "translate to all languages"): The Extra Mile, by seller id. */
export const EVERY_LANGUAGE_SELLERS: ReadonlySet<string> = new Set(['ebb51bf3-1153-49bb-ad79-9e5935f46dda'])
/** Is a listing's text translated into all the site's languages? `at`: when it was created (ms). One rule for the job, the page and the cards. */
export const inEveryLanguage = (at: number, sellerId: string | null | undefined): boolean =>
  at >= EVERY_LANGUAGE_FROM || (!!sellerId && EVERY_LANGUAGE_SELLERS.has(sellerId))

/**
 * ⛔ UI-ONLY LANGUAGES: live for the interface, NOT YET for listings (owner 2026-12-01: "currently we translate just ui ux parts …
 * week by week we will translate each language fully"). Their listing titles and descriptions stay in the listing's own words —
 * no per-card machine translation on the client — until the language's "full" week takes it out of this list. Every staged language
 * starts here.
 * ⚠️ BUT NEW LISTINGS ARE TRANSLATED INTO THEM TOO (owner, 2026-12-02): the Haiku job writes rows in all the site's languages for a listing
 * created from that day on (EVERY_LANGUAGE_FROM), and their readers are shown a SAVED row where there is one (i18n/mt-saved.ts) — never a live
 * or paid translation.
 */
export const UI_ONLY_LANGS: ReadonlySet<AnyLanguage> = new Set<AnyLanguage>([
  'zh-Hant', 'fil', 'id', 'lo', 'de', 'pl', 'ta', 'es', 'my', 'tr', 'ar', 'he',
])
/**
 * A UI-only language whose readers already read a LISTING language: Traditional Chinese readers (zh-TW/HK/MO browsers) were
 * served Simplified listings until zh-Hant went live (2026-12-02) and keep them until its full week, never English.
 */
const UI_ONLY_LISTING_FALLBACK: Partial<Record<AnyLanguage, Lang>> = { 'zh-Hant': 'zh-Hans' }
/** The language a reader's LISTING text is shown in: their own, or — for a UI-only language — its fallback, else what an English reader sees. */
export function listingContentLang<L extends string>(lang: L): L | Lang {
  if (!UI_ONLY_LANGS.has(lang as AnyLanguage)) return lang
  return UI_ONLY_LISTING_FALLBACK[lang as AnyLanguage] ?? 'en'
}
/** The live languages whose listings are ALL translated (the Haiku job's targets for an older listing; the client's per-card translation). */
export const LISTING_LANGS: Lang[] = LANGS.filter((l) => !UI_ONLY_LANGS.has(l))

/**
 * ⛔ ONE TABLE FOR EVERY BROWSER-TAG MATCHER — the client (language-context), the server (lang-variant), src/lib/languages.ts,
 * the suggestion banner, /app, and the apps' pre-paint pick (MATCH_LANGUAGE_TAG_JS, an ES5 string: no regex, no backslash).
 * The interpreters below read only this data; langs.test.ts runs every one of them over the same tags.
 * · Chinese: the SCRIPT subtag wins (zh-Hans-HK → Simplified), then the region (TW/HK/MO → Traditional), Cantonese (yue) →
 *   Traditional, anything else → Simplified.
 * · Old and alternate primary tags: tl → fil (Android/iOS send either), iw → he, in → id (old Java/Android codes).
 * · A code that is not live falls back where the table says (Traditional → Simplified while zh-Hant is staged), else no match —
 *   the caller goes on to the visitor's next browser language.
 */
export const LANG_TAG_TABLE = {
  primaryAlias: { tl: 'fil', iw: 'he', in: 'id', yue: 'zh-Hant' } as Record<string, string>,
  hantRegions: ['tw', 'hk', 'mo'] as string[],
  fallback: { 'zh-Hant': 'zh-Hans' } as Record<string, string>,
}

/** A browser / OS language tag → one of `known` (canonical spelling), or null. */
export function matchLanguageTag<C extends string>(raw: string | null | undefined, known: readonly C[]): C | null {
  const parts = String(raw ?? '').trim().toLowerCase().split('_').join('-').split('-')
  const head = parts[0]
  if (!head) return null
  let code: string
  if (head === 'zh' || head === 'yue') {
    code = parts.indexOf('hant') > -1 ? 'zh-Hant'
      : parts.indexOf('hans') > -1 ? 'zh-Hans'
      : head === 'yue' || parts.some((p) => LANG_TAG_TABLE.hantRegions.indexOf(p) > -1) ? 'zh-Hant'
      : 'zh-Hans'
  } else {
    code = Object.prototype.hasOwnProperty.call(LANG_TAG_TABLE.primaryAlias, head) ? LANG_TAG_TABLE.primaryAlias[head]! : head
  }
  const hit = known.find((k) => k === code)
  if (hit) return hit
  const fb = Object.prototype.hasOwnProperty.call(LANG_TAG_TABLE.fallback, code) ? LANG_TAG_TABLE.fallback[code] : undefined
  return (fb && known.find((k) => k === fb)) || null
}

/** matchLanguageTag as plain ES5 source `function(tag, known)`, for the pre-paint script (no regex, no backslash in it). */
export const MATCH_LANGUAGE_TAG_JS =
  `function(t,K){var T=${JSON.stringify(LANG_TAG_TABLE)};` +
  "var p=String(t==null?'':t).trim().toLowerCase().split('_').join('-').split('-'),h=p[0],c;if(!h)return null;" +
  "if(h==='zh'||h==='yue'){c=p.indexOf('hant')>-1?'zh-Hant':p.indexOf('hans')>-1?'zh-Hans':(h==='yue'||" +
  "(function(){for(var i=0;i<p.length;i++)if(T.hantRegions.indexOf(p[i])>-1)return true;return false})())?'zh-Hant':'zh-Hans'}" +
  "else c=T.primaryAlias.hasOwnProperty(h)?T.primaryAlias[h]:h;" +
  "if(K.indexOf(c)>-1)return c;var f=T.fallback.hasOwnProperty(c)?T.fallback[c]:null;return f&&K.indexOf(f)>-1?f:null}"

/**
 * A public, edge-cached route's `?lang` (GET /api/category-rails, GET /api/home/cards), ONLY AS ONE OF THE SITE'S OWN CODES
 * (LANGS above), or undefined — the every-language answer. Moved here from the category-rails route on 2026-11-17.
 * ⛔ AN ALLOWLIST, BECAUSE THE ROUTE IS PUBLIC AND EVERY MISS RUNS THE GROUPBY AND ~10 FINDMANY: an unknown value (`xx`,
 * `ko-KR`, `constructor`, an empty or blank one) must not become its own answer. It answers exactly like no `lang`, so the
 * route has twelve possible bodies whatever the URL says (commit gate, 2026-11-11). Before this, `lang=xx` was a thirteenth
 * (no titles at all) and `lang=constructor` embedded `Object` as a "translation" (`"titleI18n":{}` on every card).
 * Case-blind and trimmed, like every other reader of a language tag here (matchSupportedLanguage in lang-variant.ts,
 * language-context's matchLanguage), returning the canonical spelling: `ZH-HANS` is `zh-Hans`. ⚠️ NO REGION FALLBACK:
 * `ko-KR` and `zh` are not codes (the client only ever sends a code, from useLanguage()).
 */
export function siteLangParam(raw: string | null | undefined): Lang | undefined {
  const lc = raw?.trim().toLowerCase()
  return lc ? LANGS.find((code) => code.toLowerCase() === lc) : undefined
}

/**
 * The Intl locale for DATES and RELATIVE TIMES in a UI language — month names and "ago" are words, and
 * a hardcoded `lang === 'vi' ? 'vi-VN' : 'en-US'` printed them in English for all nine
 * machine-translated languages.
 *
 * ⚠️ EN AND VI ARE PASSED IN, NOT DECIDED HERE: call sites already disagree on English (`en-US` in
 * some, `en-GB` in others) and that output is shipped and tested, so each keeps its own. This map only
 * decides the nine others. (Thai prints the Buddhist-era year — 2569 — which is what a Thai reader
 * expects.) Number grouping is NOT routed through this on purpose: digits are not words, and the
 * money format is owned by src/lib/vnd.ts.
 */
const INTL_LOCALE: Partial<Record<AnyLanguage, string>> = {
  'zh-Hans': 'zh-CN', ko: 'ko-KR', ja: 'ja-JP', ru: 'ru-RU', km: 'km-KH', ms: 'ms-MY', th: 'th-TH', fr: 'fr-FR', hi: 'hi-IN',
  // Staged (2026-12-01), ready for the day each goes live. ⚠️ `-u-nu-latn` where the locale's own digits would print a price
  // or a date in Burmese or Arabic-Indic numerals beside the Latin ones of the money format (src/lib/vnd.ts).
  'zh-Hant': 'zh-TW', fil: 'fil-PH', id: 'id-ID', lo: 'lo-LA', de: 'de-DE', pl: 'pl-PL', ta: 'ta-IN', es: 'es-ES',
  my: 'my-MM-u-nu-latn', tr: 'tr-TR', ar: 'ar-u-nu-latn', he: 'he-IL',
}
/**
 * One of the nine machine-translated languages — the ONLY values the date / unit helpers (calendar-day,
 * dates, travel, offers, vnd) format with Intl. en, vi and anything that is not a site language ('',
 * 'en-GB', a stored device locale) keep the hand-written en / vi forms those helpers always printed.
 */
export function isMtLanguage(lang: string | null | undefined): boolean {
  // Live languages only: a staged code ('de') can still arrive as a raw device locale, and keeps the en forms until it goes live.
  return lang != null && (LANGS as string[]).includes(lang) && Object.prototype.hasOwnProperty.call(INTL_LOCALE, lang)
}

export function intlLocale(lang: string | null | undefined, en = 'en-US', vi = 'vi-VN'): string {
  if (lang === 'vi') return vi
  return (isMtLanguage(lang) && INTL_LOCALE[lang as AnyLanguage]) || en
}

/**
 * For a call site that used the DEVICE locale (`toLocaleDateString()` with no argument): en and vi keep
 * exactly that (undefined), so an English reader on an en-GB phone still reads 05/10/2026 rather than a
 * US 10/5/2026 on a dispute deadline; the nine machine-translated languages get their own locale.
 */
export function deviceOrIntlLocale(lang: string | null | undefined): string | undefined {
  return isMtLanguage(lang) ? intlLocale(lang) : undefined
}
