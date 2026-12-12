// OUTCOME SESSIONS — channel, landing family, language and market of ONE landing. PURE (no I/O, no clock, no browser globals).
// Used by the consent-gated landing beacon (src/app/api/track/outcome/route.ts) and by nothing that reads a person.
//
// ⛔ WHAT LEAVES THE BROWSER: only the referrer HOST, utm_source, utm_medium and "was there a click id" (see LandingSignals) — never
// a URL, a query string, a click id value or a search term. This file turns those into four coarse labels and the caller stores
// ONLY the labels. Tracking parameters therefore never reach a table, a log or the Reach export.
// ⛔ HOST MATCHING IS BY LABEL BOUNDARY (`host === d || host.endsWith('.' + d)`), never `includes()`: attribution.ts's
// `h.includes('google')` would credit `notgoogle.example` as Google organic.

import { isLanguage, type Language } from './languages'

export const CHANNELS = [
  'google_organic',
  'bing_organic',
  'other_search',
  'ai_referral',
  'publisher_referral',
  'outreach',
  'paid',
  'unknown',
] as const
export type Channel = (typeof CHANNELS)[number]

export type LandingSignals = {
  /** Hostname of document.referrer, lower-cased, no port/path ('' or null when none). Android apps arrive as `android-app://pkg`. */
  refHost?: string | null
  /** utm_source / utm_medium as the visitor's URL carried them (any case). */
  utmSource?: string | null
  utmMedium?: string | null
  /** True when the URL carried an ad-network click id (gclid, gbraid, wbraid, msclkid). The VALUE is never sent. */
  adClickId?: boolean
}

const hostIs = (h: string, d: string) => h === d || h.endsWith(`.${d}`)

/** AI assistants that send a referrer. ORDER IS NOT SIGNIFICANT here, but this whole table is consulted BEFORE the search engines. */
const AI_HOSTS = [
  'gemini.google.com', // ⛔ BEFORE the broad google rule: a Gemini hand-off is an AI referral, not Google Search
  'bard.google.com',
  'notebooklm.google.com',
  'aistudio.google.com',
  'chatgpt.com',
  'chat.openai.com',
  'perplexity.ai',
  'copilot.microsoft.com',
  'copilot.cloud.microsoft',
  'claude.ai',
  'chat.mistral.ai',
  'grok.com',
  'meta.ai',
  'chat.deepseek.com',
  'kimi.com',
  'poe.com',
  'you.com',
  'phind.com',
  'duck.ai',
]
/** utm_source values AI products append themselves (ChatGPT adds utm_source=chatgpt.com to the links it shows). */
const AI_UTM_SOURCES = new Set(['chatgpt.com', 'chatgpt', 'openai', 'perplexity', 'perplexity.ai', 'copilot', 'gemini', 'claude', 'claude.ai'])

const GOOGLE_HOST = /^(?:[a-z0-9-]+\.)*google\.(?:com|co\.[a-z]{2}|com\.[a-z]{2}|[a-z]{2})$/
const BING_HOST = /^(?:[a-z0-9-]+\.)*bing\.com$/
const OTHER_SEARCH = ['duckduckgo.com', 'yahoo.com', 'ecosia.org', 'search.brave.com', 'baidu.com', 'yandex.com', 'yandex.ru', 'naver.com', 'coccoc.com', 'seznam.cz', 'startpage.com', 'qwant.com']
const SELF_HOSTS = ['eno.vn', 'localhost']
/** Our own outbound channels (Reach blog publisher, group posts): a click from them is outreach, not an unknown site. */
const OWNED_OUTREACH_HOSTS = ['eno.forum']

const PAID_MEDIA = new Set(['cpc', 'ppc', 'paid', 'paidsearch', 'paid-search', 'paid_search', 'paidsocial', 'paid-social', 'paid_social', 'display', 'cpm', 'cpv', 'cpa', 'ads', 'ad', 'retargeting', 'sem'])

const clean = (v: string | null | undefined) => (v ?? '').trim().toLowerCase()

export function normalizeRefHost(raw: string | null | undefined): string {
  let h = clean(raw)
  if (!h) return ''
  if (h.startsWith('android-app://')) return 'android-app://' + h.slice(14).split(/[/?#]/)[0]
  h = h.replace(/^https?:\/\//, '').replace(/[/?#].*$/, '').replace(/:\d+$/, '').replace(/\.$/, '')
  return h
}

/**
 * ONE channel per landing. Order (first match wins):
 *   1 paid          ad click id, or utm_medium in the paid list — an ad is an ad whatever the referrer says
 *   2 ai_referral   AI host (gemini.google.com BEFORE google), or an AI product's own utm_source
 *   3 search        google_organic / bing_organic / other_search by referrer host (a Google AI Overview or AI Mode click arrives
 *                   as plain google.com and is INDISTINGUISHABLE from Search: it stays inside google_organic, never a guess)
 *   4 outreach      any other utm_source/medium (email, newsletter, DM, our own posts) or a click from our owned channels
 *   5 publisher_referral  any other external host (social, blogs, forums, press)
 *   6 unknown       no referrer and no utm (direct, app, stripped), or an internal self-referral
 */
export function classifyChannel(s: LandingSignals): Channel {
  const medium = clean(s.utmMedium)
  const source = clean(s.utmSource)
  const host = normalizeRefHost(s.refHost)

  if (s.adClickId || PAID_MEDIA.has(medium)) return 'paid'

  if (host && AI_HOSTS.some((d) => hostIs(host, d))) return 'ai_referral'
  if (AI_UTM_SOURCES.has(source)) return 'ai_referral'

  if (host) {
    if (host === 'android-app://com.google.android.googlequicksearchbox') return 'google_organic'
    if (GOOGLE_HOST.test(host)) return 'google_organic'
    if (BING_HOST.test(host)) return 'bing_organic'
    if (OTHER_SEARCH.some((d) => hostIs(host, d))) return 'other_search'
  }

  const selfRef = !!host && SELF_HOSTS.some((d) => hostIs(host, d))
  if (source || medium) return 'outreach'
  if (host && OWNED_OUTREACH_HOSTS.some((d) => hostIs(host, d))) return 'outreach'
  if (host && !selfRef && !host.startsWith('android-app')) return 'publisher_referral'
  return 'unknown'
}

// ───────────────────────── landing page family / language / market ─────────────────────────

export const FAMILIES = ['home', 'listing', 'category', 'search', 'seller_page', 'guide', 'tool', 'teachers', 'help_legal', 'other'] as const
export type Family = (typeof FAMILIES)[number]

const GUIDE_WORDS = /(^|-)(guide|guides|vietnam|how-to|review|best|vs|price|hcmc-rent|first-month|housing|esim|visa|tax|warranty)(-|$)/

/** Strip the language folder and any query/hash, lower-case, no trailing slash. NEVER returns a query string. */
export function cleanPath(raw: string | null | undefined): { lang: Language | null; segments: string[] } {
  let p = (raw ?? '').split(/[?#]/)[0].toLowerCase()
  const segs = p.split('/').filter(Boolean).slice(0, 6)
  let lang: Language | null = null
  if (segs[0]) {
    const cand = segs[0] === 'zh-hans' ? 'zh-Hans' : segs[0] === 'zh-hant' ? 'zh-Hant' : segs[0]
    if (isLanguage(cand)) { lang = cand as Language; segs.shift() }
  }
  return { lang, segments: segs }
}

export function landingFamily(path: string | null | undefined): Family {
  const { segments: s } = cleanPath(path)
  if (!s.length) return 'home'
  const a = s[0]
  if (a === 'listings') return 'listing'
  if (a === 'c') return 'category'
  if (a === 'all-listings' || a === 'search' || a === 'gia') return 'search'
  if (a === 's' || a === 'sellers' || a === 'brands') return 'seller_page'
  if (a === 'tools' || a.endsWith('-index') || a === 'hcmc-rent-check') return 'tool'
  if (a === 'teachers' || a === 'classroom' || a === 'schools') return 'teachers'
  if (a === 'help' || a === 'legal' || a === 'terms' || a === 'privacy' || a === 'safety' || a === 'about' || a === 'contact' || a === 'regulations' || a === 'returns' || a === 'prohibited') return 'help_legal'
  if (a === 'guide' || a === 'guides' || GUIDE_WORDS.test(a)) return 'guide'
  return 'other'
}

/** Language: the URL's folder wins, then the page's declared <html lang>, then 'en'. Unknown input never becomes a free-text label. */
export function resolveLanguage(path: string | null | undefined, htmlLang: string | null | undefined): Language {
  const fromPath = cleanPath(path).lang
  if (fromPath) return fromPath
  const raw = (htmlLang ?? '').trim()
  if (raw) {
    if (isLanguage(raw)) return raw as Language
    const base = raw.split('-')[0].toLowerCase()
    if (isLanguage(base)) return base as Language
  }
  return 'en'
}

export const MARKETS = ['hcmc', 'hanoi', 'danang', 'national'] as const
export type Market = (typeof MARKETS)[number]

/** Market = the city a landing page is about (from its path), 'national' otherwise. Derived from the path only, never from a person. */
export function landingMarket(path: string | null | undefined): Market {
  const t = cleanPath(path).segments.join('/')
  if (/(^|[^a-z])(hcmc|ho-chi-minh|saigon|sai-gon|tphcm|district-\d+|quan-\d+|thu-duc|binh-thanh)([^a-z]|$)/.test(t)) return 'hcmc'
  if (/(^|[^a-z])(hanoi|ha-noi|hn)([^a-z]|$)|tay-ho|cau-giay|ba-dinh/.test(t)) return 'hanoi'
  if (/(^|[^a-z])(da-nang|danang)([^a-z]|$)/.test(t)) return 'danang'
  return 'national'
}

export type LandingLabels = { channel: Channel; family: Family; lang: Language; market: Market }

export function labelLanding(input: LandingSignals & { path?: string | null; htmlLang?: string | null }): LandingLabels {
  return {
    channel: classifyChannel(input),
    family: landingFamily(input.path),
    lang: resolveLanguage(input.path, input.htmlLang),
    market: landingMarket(input.path),
  }
}
