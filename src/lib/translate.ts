import 'server-only'
import crypto from 'crypto'
import { db } from './db'
import { detectContentLang, longestUndiacritickedRun, titleShownTranslatedInEnglish } from './detect-lang'
import { LANGS, UI_ONLY_LANGS, type AnyLanguage, type Lang } from './i18n/langs'
import { rateLimit } from '@/lib/ratelimit'
import { INTERACTIVE_TIMEOUT_MS, localMtConfigured, localTranslate } from './mt-local'
import { numberPlaceholders, restorePlaceholders, templateIntact } from './i18n/placeholders'
import { adminPlaceEn } from './city-short'
import { placeOnlyTranslation } from './i18n/place-names'
import { geminiTranslate, geminiTranslateConfigured } from './i18n/gemini-translate'

// Supported-language roster: canonical definition lives in the isomorphic
// @/lib/i18n/langs; re-exported here so existing importers keep working.
export { LANGS }
export type { Lang }

// Azure AI Translator language codes. Almost all match our internal codes 1:1
// (our codes are already Azure-canonical, e.g. zh-Hans — NOT Google's zh-CN).
const AZURE_CODE: Record<AnyLanguage, string> = {
  en: 'en', vi: 'vi', 'zh-Hans': 'zh-Hans', ko: 'ko',
  ja: 'ja', ru: 'ru', km: 'km', ms: 'ms', th: 'th', fr: 'fr', hi: 'hi',
  // Staged (src/lib/i18n/langs.ts): unreachable until each goes live — /api/translate's allowlist is the live LANGS.
  'zh-Hant': 'zh-Hant', fil: 'fil', id: 'id', lo: 'lo', de: 'de', pl: 'pl', ta: 'ta', es: 'es', my: 'my', tr: 'tr', ar: 'ar', he: 'he',
}


const AZURE_KEY = process.env.AZURE_TRANSLATOR_KEY

/**
 * ⛔ A REJECTED KEY IS NOT A PROVIDER. Azure answers 401 when the key itself is wrong — not a
 * blip, so retrying cannot help. Measured on the box 2026-10-20: every Azure call answered
 * 401001 ("credentials are missing or invalid") while AZURE_TRANSLATOR_KEY was still set, and the
 * code went on treating "a key is set" as "a paid provider exists". That cost more than one
 * wasted round trip per call: the same-language passthrough below is decided by whether a paid
 * provider exists, so unaccented Vietnamese bound for an English reader was held back for the
 * dead key, came back untranslated, and failed the whole chat batch — every time.
 * So an auth refusal benches Azure for AZURE_AUTH_BENCH_MS, and every decision asks
 * `azureUsable()` instead of the bare key. A fixed key is picked up when the bench expires.
 */
const AZURE_AUTH_BENCH_MS = 60 * 60 * 1000
const AZURE_QUOTA_BENCH_MS = 60 * 60 * 1000
/**
 * Gemini's wait (gemini-translate.ts), by who is waiting: a chat or concierge line (the route has 8s in all, and Azure has had
 * its try first) 4s; a page's first view (/api/translate, up to a 100-string chunk) 15s; a background batch 45s. Each is
 * for the WHOLE call — Gemini sends one string per request, up to twenty at a time, inside it (gemini-translate.ts).
 */
const GEMINI_CHAT_TIMEOUT_MS = 4_000
const GEMINI_PAGE_TIMEOUT_MS = 15_000
const GEMINI_BATCH_TIMEOUT_MS = 45_000
const geminiWait = (latencyCritical?: boolean, lane?: boolean): number =>
  lane ? GEMINI_CHAT_TIMEOUT_MS : latencyCritical ? GEMINI_PAGE_TIMEOUT_MS : GEMINI_BATCH_TIMEOUT_MS
let azureBenchedUntil = 0
export function azureUsable(now = Date.now()): boolean {
  return !!AZURE_KEY && now >= azureBenchedUntil
}
/** A paid provider can be asked: Azure (unbenched), or Gemini behind it (payFor). Every "is anyone left to ask?" decision reads this. */
export function paidUsable(now = Date.now()): boolean {
  return azureUsable(now) || geminiTranslateConfigured()
}
/** Tests only: lift a bench a previous case set (a 403 now benches Azure for an hour, and module state outlives a case). */
export function resetAzureBenchForTests(): void { azureBenchedUntil = 0 }
const AZURE_REGION = process.env.AZURE_TRANSLATOR_REGION
const AZURE_ENDPOINT = process.env.AZURE_TRANSLATOR_ENDPOINT || 'https://api.cognitive.microsofttranslator.com'

/**
 * ⛔ AZURE IS THE ONLY PAID PROVIDER (owner, 2026-09-19: "we use azure only from now on"). Google
 * Cloud Translation was the PRIMARY and is gone — key, endpoint, language-code map and
 * `googleTranslate()` — after a billing screenshot put it at 90% of the Google spend.
 * ⚠️ THE BILL HAD A CAUSE WORTH RECORDING, because "switch providers" turned out to be mostly a
 * credential repair: Azure was already wired as the fallback and its key was answering 401, so every
 * paid call fell through to Google. Deleting this path is what stops that returning silently.
 * ⚠️ NOT A LOSS OF COVERAGE. `translateChunk` keeps the self-hosted box model reachable behind the
 * paid provider — its ⛔ note ("PAID-FIRST IS AN ORDERING, NOT A BYPASS") is the guarantee that an
 * Azure outage degrades to slow-and-free rather than to nothing at all.
 */

// Chunk sizing stays conservative (Azure allows ≤1000 items per request).
const MAX_ITEMS = 100
const MAX_CHARS = 28000

function hash(text: string): string {
  return crypto.createHash('sha1').update(text).digest('hex')
}

/**
 * ⛔ A TEXT THAT IS ONLY PLACE NAMES IS SPELLED, NEVER TRANSLATED (owner, 2026-11-11: "thu duc is german general in
 * english"; measured: "Thủ Đức" alone → "The German leader", "Quận 7, TP.HCM" → "District 7, HCMC HCMC"). English gets
 * the administrative spelling where the whole text is administrative (city-short.ts adminPlaceEn: "Quận Bình Thạnh" →
 * "Binh Thanh District"), else each name unaccented; Vietnamese gets the names with their marks (src/lib/i18n/place-
 * names.ts). No engine, no cache row, no bill. Null for anything else — another language, or a sentence, which
 * goes to the engine, which measured right on them ("Bán xe máy ở Thủ Đức" → "Motorbike for sale in Thu Duc").
 */
export function spelledPlace(text: string, target: Lang): string | null {
  // A location line is short and has no template placeholder; nothing else is looked at.
  if (text.length > 120 || /[{｛]/.test(text)) return null
  return (target === 'en' ? adminPlaceEn(text) : null) ?? placeOnlyTranslation(text, target)
}
// The other nine languages are left to the engine, which writes a place in their own script.

// A word-free, universal string — a bare year, a phone number, an ASCII price ("12000000"),
// pure emoji or symbols — is identical in every language, so it must never reach the paid provider.
// Two things still count as translatable: (1) any script's LETTERS (`\p{L}` — Latin, CJK, Hangul,
// Cyrillic, Thai, Arabic…), so real content always translates; (2) NATIVE-SCRIPT NUMERALS (Thai
// ๑๒๓, Khmer ១២៣, Devanagari १२३ — Unicode category Nd but not ASCII 0-9), which DO change per
// language (an English reader needs 123), so they must not be skipped. Used by translateBatch AND
// uncachedStats so the billing estimate and the actual paid work stay in lock-step.
function worthTranslating(t: string): boolean {
  if (!t || t.trim().length === 0) return false
  if (/\p{L}/u.test(t)) return true
  return /[^\P{Nd}0-9]/u.test(t) // a decimal digit that is NOT an ASCII 0-9 ⇒ a native-script numeral
}
const translatableUniq = (texts: string[]): string[] => Array.from(new Set(texts.filter(worthTranslating)))

// VI_DIACRITIC and longestUndiacritickedRun live in ./detect-lang (isomorphic), so the client's
// looksVietnamese() gate and alreadyInTarget below share one table and one cut-off.

// Scripts whose presence genuinely establishes ONE language. Hangul is Korean-exclusive and
// Thai script is Thai-exclusive, so a high ratio of either really does certify the string.
//
// ⚠️ 'ja' and 'ru' are deliberately ABSENT — decisions, not omissions. Both share their script
// with other languages, so a script test cannot certify them (both found by codex reviewing
// this change):
//  · Japanese shares Han with Chinese, and detectContentLang probes kana BEFORE Han, so Chinese
//    carrying one decorative kana ("價格非常優惠 の" — ordinary CJK marketing copy) reports 'ja'.
//    Measured, that string is 6.7% kana and a real kanji-heavy Japanese title is 9%: no gap, so
//    no defensible threshold.
//  · Cyrillic is not Russian. Bulgarian, Serbian and Macedonian are written in it, and Bulgarian
//    in particular shares essentially all of Russian's letters — a veto list of Ukrainian
//    letters does not exclude it.
// In both cases a wrong skip would serve a reader text in a language they did not ask for, and
// the ambiguity is not narrow or rare, so ja→ja and ru→ru keep paying.
const SCRIPT_OF: Record<string, RegExp> = {
  // \u escapes, not literal characters: a multibyte range is unreadable in a diff and does not
  // survive every review pipeline intact (one reviewer saw `th` as /[-]/ and reported it broken).
  ko: /[\u1100-\u11FF\u3130-\u318F\uAC00-\uD7A3]/u, // Hangul jamo + syllables
  th: /[\u0E00-\u0E7F]/u, // Thai
}

/**
 * Is `text` ALREADY in `target`, as a WHOLE? Then translating it is a paid no-op.
 *
 * warmTranslations pushes every listing string into each of EAGER_WARM_LANGS, and 'vi' is one
 * of them — so on a Vietnamese-first marketplace the vi→vi leg was billed on every create and
 * edit and returned the input. (The mirror case, EN source → 'en', was already guarded at the
 * warm call site; this closes the other direction, for every caller rather than just warm.)
 *
 * ⚠️ WHAT THIS DOES AND DOES NOT PROVE. detectContentLang needs a SINGLE diagnostic character
 * to name a language — by design, since it exists to add a WCAG lang attribute. Reused naively
 * as "this string needs no translation", one Vietnamese word in an otherwise English
 * description ("Brand new sealed iPhone, worldwide shipping, cảm ơn") would skip the whole
 * string and serve a Vietnamese reader untranslated English.
 *
 * So detection is only the entry condition, and each language then applies a DOMINANCE test.
 * Be clear about the strength of that: dominance shows the string is mostly the detected
 * language; it does NOT prove the string is monolingual, and therefore does not prove
 * translation is unnecessary (codex, reviewing this change — the tests below reduce
 * mixed-language false positives, they do not eliminate them). The tests are:
 *  · Latin-script Vietnamese cannot be certified by script, so it is certified by SHAPE: real
 *    Vietnamese prose is densely diacriticked, and its longest undiacriticked run measures 1-2
 *    words (model names, "pin", "view"), whereas a mostly-English string measures 8-10. The
 *    cut-off sits in that gap with room to spare.
 *  · The non-Latin scripts are certified by RATIO — at least half the letters must actually be
 *    in the detected script, so an English sentence with one Korean word is not "Korean".
 *  · null (plain Latin) is never skipped: the detector refuses to distinguish en/fr/ms/km, so
 *    neither can we.
 *  · 'zh' is never skipped even when it matches, because the detector reports Han script as
 *    'zh' while the supported target is zh-Hans — Han text may be TRADITIONAL, and
 *    Traditional→Simplified is real conversion work.
 *
 * ⚠️ THE TRADE THIS MAKES, stated plainly so it can be reversed on purpose rather than by
 * accident. Because these are dominance tests and not language identification, a MIXED string
 * can still be skipped while carrying a substantial foreign-language portion — most obviously
 * one that alternates word by word ("Brand new cảm ơn sealed iPhone rất đẹp worldwide shipping
 * giá tốt"), which trips no long undiacriticked run, but in principle any mixed Korean/English
 * or Thai/English string that clears 50% too.
 *
 * And the scope is every caller, not just the warm path: this sits inside translateBatch, so it
 * covers cache warming, the nightly cron, /api/translate and live chat translation. The failure
 * mode is a reader seeing part of a string in a language they did not ask for.
 *
 * That is accepted here as a deliberate best-effort cost reduction — the alternative is billing
 * every vi→vi leg on every listing create and edit — and it is the right call only so long as
 * "occasionally leaving mixed-language content untranslated" is acceptable. If it ever is not,
 * the fix is NOT to tune these thresholds: delete the skip and pay, or add real language
 * identification. Do not let this drift into being treated as a correctness guarantee.
 */
function alreadyInTarget(text: string, target: Lang): boolean {
  const detected = detectContentLang(text)
  if (!detected || detected === 'zh') return false
  if (detected !== target.split('-')[0]) return false

  if (detected === 'vi') return longestUndiacritickedRun(text) <= 3

  const script = SCRIPT_OF[detected]
  if (!script) return false
  const letters = text.match(/\p{L}/gu)
  if (!letters?.length) return false
  return letters.filter((c) => script.test(c)).length / letters.length >= 0.5
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms))

let warnedNoKey = false

/** Split a list of strings into Azure-safe chunks (by item count AND char total). */
function chunkTexts(texts: string[]): string[][] {
  const chunks: string[][] = []
  let cur: string[] = []
  let curChars = 0
  for (const t of texts) {
    const len = t.length
    if (cur.length > 0 && (cur.length >= MAX_ITEMS || curChars + len > MAX_CHARS)) {
      chunks.push(cur)
      cur = []
      curChars = 0
    }
    cur.push(t)
    curChars += len
  }
  if (cur.length) chunks.push(cur)
  return chunks
}

/**
 * Translate one chunk into a single target via Azure, with retry/backoff on
 * transient 429/5xx. Returns translated strings in input order, or null on a
 * hard failure (caller falls back to source text).
 */
async function azureTranslate(chunk: string[], target: Lang): Promise<string[] | null> {
  const url = `${AZURE_ENDPOINT}/translate?api-version=3.0&to=${AZURE_CODE[target]}`
  const headers: Record<string, string> = {
    'Ocp-Apim-Subscription-Key': AZURE_KEY!,
    'Content-Type': 'application/json; charset=UTF-8',
  }
  // Multi-service / regional keys require the region header (omitting it 401s).
  if (AZURE_REGION) headers['Ocp-Apim-Subscription-Region'] = AZURE_REGION
  const body = JSON.stringify(chunk.map((t) => ({ Text: t })))

  let lastStatus = 0
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      const res = await fetch(url, { method: 'POST', headers, body })
      lastStatus = res.status
      // 429 = F0 rate throttle (~33k chars/min), 5xx = transient. Honor the
      // server's Retry-After, but cap the wait so a live request never blocks
      // long (it falls back to source text and fills in on the next load).
      if (res.status === 429 || res.status >= 500) {
        const retryAfter = Number(res.headers.get('retry-after')) || 0
        const wait = Math.min(retryAfter > 0 ? retryAfter * 1000 : 400 * (attempt + 1), 5000)
        await sleep(wait)
        continue
      }
      if (!res.ok) {
        console.error('[translate] azure error', res.status, await res.text().catch(() => ''))
        // 401: the KEY itself is wrong. 403: the free quota is used up (F0's 403001) or the subscription is disabled.
        // Either way Gemini answers instead (payFor) — so a 403 benches Azure for an hour too, rather than costing every
        // request a round trip to a quota that resets only with the month (owner, 2026-11-13: "use azure free quota and
        // gemini as fallback if quota ends"). The hour ends the bench, so a new month or a fixed key is picked up again.
        // ⚠️ A 403 benches only when Gemini can stand in: with no Vertex credentials a bench would leave no paid provider for
        // the hour (paidUsable false: refusals final, undetected strings served untranslated) — the old retry-next-call stands.
        if (res.status === 401 || (res.status === 403 && geminiTranslateConfigured())) {
          const ms = res.status === 401 ? AZURE_AUTH_BENCH_MS : AZURE_QUOTA_BENCH_MS
          azureBenchedUntil = Date.now() + ms
          console.warn(`[translate] azure refused (${res.status}) — benched for ${ms / 60000} min${geminiTranslateConfigured() ? '; Gemini answers' : ''}`)
        }
        return null
      }
      const json = await res.json()
      // Parallel array; one target per request, so translations[0].
      const out = chunk.map((_, i) => json?.[i]?.translations?.[0]?.text)
      // An item left out is a failed chunk: its source text must not pass (and be cached) as the translation.
      if (out.every((t): t is string => typeof t === 'string')) return out
      console.error('[translate] azure answer incomplete', { asked: chunk.length, got: out.filter((t) => typeof t === 'string').length })
      return null
    } catch (err) {
      if (attempt === 3) {
        console.error('[translate] azure request failed', err)
        return null
      }
      await sleep(400 * (attempt + 1))
    }
  }
  console.warn(`[translate] azure gave up after retries (last status ${lastStatus}) — source fallback for ${chunk.length} strings`)
  return null
}

// Google's REST response HTML-escapes some chars even with format:text — undo it.
function decodeEntities(s: string): string {
  return s
    .replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'").replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n)))
    .replace(/&amp;/g, '&')
}

/**
 * Provider dispatch: the SELF-HOSTED model first, paid providers only for what it refuses.
 *
 * ⛔ WHY LOCAL IS FIRST AND NOT A FALLBACK. Google billed $56.69 for a 2.83M-character
 * backfill; the Tiki import is ~15M characters into Vietnamese alone and ~90M once
 * warmTranslations fans it across the eager languages — roughly $1,800 for one catalogue.
 * Owner, 2026-09-09: "we would need permanent solution run in the box for it no api since
 * its too costly". The box model is free and unmetered, so it gets first refusal on
 * everything and the paid providers become an exception path.
 *
 * ⛔ RETURNS PER-STRING RESULTS, AND THE NULLS ARE THE WHOLE POINT. An earlier version
 * returned `string[] | null` and so had to answer "all or nothing" for a chunk. In the
 * configuration the owner actually asked for — MT_LOCAL_URL set, no paid key — ONE gated
 * string then discarded every good translation beside it: a single reject in a 50-string
 * chunk sent all 50 back as untranslated source with providerFailed set, and the next page
 * load re-ran the whole inference. Per-string nulls let the caller keep 49 free translations
 * and leave the 50th untranslated-but-uncached. (Found by opus and agy.)
 */
type ChunkResult = {
  /** Translation per input, or null where nothing could translate it. */
  values: (string | null)[]
  /**
   * True where the string NEEDS no translation because it is already in the target language.
   * ⛔ This is not the same as a null, and conflating them was a defect: a same-language string
   * used to be left null, which made the caller serve source text AND raise providerFailed AND
   * re-attempt it on every render, forever. It is also not the same as a translation — writing
   * it to the cache would persist "this string translates to itself", and for undiacriticked
   * Vietnamese misread as English that would permanently freeze the wrong answer. Serve the
   * source, cache nothing, report no failure. (codex and agy, reviewing this diff.)
   */
  passthrough: boolean[]
  /**
   * True where the value is null because the box model ANSWERED and its gate refused the output, and there is NO paid
   * provider left to ask — no key, or one a 401 benched (`azureUsable()`; Azure is the only paid provider — payFor):
   * a REFUSAL, not an outage. A 401 from ANY request benches the key for all of them, so a concurrent one landing
   * first is no exception: this request's retry would meet the same bench, the box, and the same refusal. ⛔ Asking again is
   * pointless — m2m100 decodes greedily (beam_size=1) and the gate is a pure function, so the same line comes back the
   * same way and is refused the same way. Measured 2026-10-21 on the owner's support thread: "hey" came back
   * "hhhhhhhhhhhhhhhhhhhhhhhhhh", the gate refused it (length-ratio), Azure was benched, and the chunk was returned as
   * null — reported exactly like a box that was down, so the chat route answered 503 and the client asked again six
   * times in 90s, re-running the model each time.
   * A string whose server did NOT answer is never marked here: that stays an outage, and retrying it is right.
   * ⚠️ NOR IS A REFUSAL WHILE THE KEY IS STILL USABLE — "no paid provider ANSWERED" is not "none EXISTS". A key that
   * failed THIS time (a thrown fetch, a 5xx, a 429) is asked FIRST by the retry, and answers it once it is back:
   * measured 2026-10-21 (review probe), an Azure network error beside a refusal was answered final, and the next ask,
   * Azure back, translated the line. A 403 leaves the key usable too, as it does everywhere (azureTranslate does not
   * bench it): if a quota 403 should end the retries, bench it there — one notion of "a paid provider exists", not two.
   */
  refused?: boolean[]
}

/**
 * The source language to declare for a string.
 *
 * ⚠️ THIS IS DETECTION, NOT A GUESS — the previous version assumed "vi unless the target is
 * vi", which sent English-source listings to ko/ja/ru/zh-Hans labelled Vietnamese, and the
 * header comment claimed a fallback branch that did not exist (found by codex, astra and
 * opus). m2m100 needs an explicit source tag and mislabelling it produces fluent, wrong output
 * that passes every gate and caches forever.
 *
 * detectContentLang returns null for plain Latin script because it refuses to separate
 * en/fr/ms/km. Null resolves to English here, which is correct by this schema's convention:
 * `Listing.title`/`description` ARE the English slots and the merchant's own words live in
 * the *Vi columns. A French or Malay source would be mislabelled English — accepted, because
 * neither is an authoring language on this marketplace, and the alternative is refusing to
 * translate the entire English catalogue.
 */
function sourceLangFor(text: string): { lang: string; detected: boolean } {
  const detected = detectContentLang(text)
  // ⛔ `detected: false` IS LOAD-BEARING — it is what stops an assumption becoming a decision.
  // Plain Latin gets translated AS English (the only workable assumption), but it must never be
  // treated as PROVEN English: undiacriticked Vietnamese — ordinary marketplace input — detects
  // as null, and marking it "already English" would serve raw Vietnamese to English readers and
  // skip the paid provider that can actually identify it. Assume for the source tag; never
  // assume for the passthrough. (codex and astra, reviewing this diff.)
  if (!detected) return { lang: 'en', detected: false }
  // The detector reports Han script as 'zh'; our supported code is zh-Hans.
  if (detected === 'zh') return { lang: 'zh-Hans', detected: true }
  return LANGS.includes(detected as Lang) ? { lang: detected, detected: true } : { lang: 'en', detected: false }
}

/**
 * Callers a person is waiting on: live chat, and the on-demand /api/translate a PDP first view
 * hits. ⛔ 'api' BELONGS HERE AND WAS MISSING — the chat carve-out named the stall victim in its
 * own comment and then protected only chat, leaving a visitor's first uncached listing render to
 * queue behind import chunks (opus). Background warming is deliberately absent: waiting is
 * exactly what it should do rather than pay.
 */
// 'concierge': a reply someone is waiting on, like chat — the paid provider first, the box model only as
// the (time-boxed) fallback.
const LATENCY_CRITICAL = new Set(['chat', 'api', 'concierge'])

/**
 * One paid attempt across the configured providers.
 *
 * ⚠️ A WRONG-LENGTH GOOGLE RESPONSE MUST STILL FALL THROUGH TO AZURE. `if (!paid)` alone treats
 * any non-null array as success, so a misaligned (or empty) result blocked the configured
 * fallback and left strings untranslated even though another provider was available (codex).
 * Length is part of "did this succeed".
 *
 * ⚠️ BILLING IS COUNTED HERE, WHERE THE PAID CALL ACTUALLY HAPPENS — an earlier version skipped
 * the counters entirely whenever MT_LOCAL_URL was set and called that an "upper bound"; it was a
 * floor of ZERO. It counts REQUESTS THAT PRODUCED A USABLE ANSWER, which reviewers correctly
 * note still undercounts a Google call that was billed and then returned a malformed array. That
 * residual is accepted: the providers bill per character sent, we cannot observe their meters,
 * and a log that over-reports on every retry would be just as misleading. Treat this as a
 * spike detector, not an invoice.
 */
async function payFor(
  texts: string[],
  target: Lang,
  billed?: { chars: number; strings: number },
  opts?: { geminiTimeoutMs?: number },
): Promise<string[] | null> {
  if (texts.length === 0) return []
  const usable = (r: string[] | null): r is string[] => Array.isArray(r) && r.length === texts.length
  let paid: string[] | null = null
  // Azure's free quota first, Gemini on Vertex when Azure cannot answer (owner, 2026-11-13: "use azure free quota and gemini as
  // fallback if quota ends" — src/lib/i18n/gemini-translate.ts), the box model behind both (translateChunk). A person waiting
  // gets Gemini's short timeout; a background batch may wait longer.
  if (azureUsable()) { const a = await azureTranslate(texts, target); if (usable(a)) paid = a }
  if (!paid) { const g = await geminiTranslate(texts, target, { timeoutMs: opts?.geminiTimeoutMs ?? GEMINI_BATCH_TIMEOUT_MS }); if (usable(g)) paid = g }
  if (paid && billed) {
    billed.chars += texts.reduce((n, t) => n + t.length, 0)
    billed.strings += texts.length
  }
  return paid
}

async function translateChunk(
  chunk: string[],
  target: Lang,
  billed?: { chars: number; strings: number },
  /**
   * Try the PAID provider first and use the box model only if it fails. For latency-critical
   * callers (chat), not a way to disable local translation — see the call site.
   */
  paidFirst?: boolean,
  /**
   * hintFor: a source language the CALLER established (live chat runs its own detector, src/lib/chat-lang.ts,
   * which reads unaccented Vietnamese that detectContentLang cannot) — it wins over sourceLangFor and counts
   * as a positive detection. shortOk: the caller caches nothing (see gateTranslation).
   */
  extra?: { hintFor?: (text: string) => string | undefined; shortOk?: boolean; lane?: boolean; waiting?: boolean },
): Promise<ChunkResult | null> {
  // The box model's short wait is for a PERSON waiting (chat, a page) — not for English and Vietnamese background work, which
  // is paid-first too since 2026-11-13 and may wait out a batch when Azure and Gemini both fail (commit review).
  const localTimeout = extra?.waiting || extra?.lane ? INTERACTIVE_TIMEOUT_MS : undefined
  const out: (string | null)[] = new Array(chunk.length).fill(null)
  const passthrough: boolean[] = new Array(chunk.length).fill(false)
  // ChunkResult.refused, while it is being decided: the box model answered this string and its gate said no.
  const gateRefused: boolean[] = new Array(chunk.length).fill(false)
  let pending = chunk.map((text, i) => ({ text, i }))

  // ⛔ PAID-FIRST IS AN ORDERING, NOT A BYPASS. An earlier version simply skipped local for
  // chat, which meant chat had NO provider at all whenever the paid one was absent or failing —
  // broken on the local-only box this change exists to enable, and broken again on any Google
  // outage or quota exhaustion (found by codex, astra and agy across two rounds). Slow beats
  // silent, so local always remains reachable as the fallback.
  // Set when the paid-first try already failed: the paid providers are not asked a second time after the box model — for a
  // chat line that would be Gemini's wait twice, past the route's 8s (commit review, 2026-11-13).
  let paidTried = false
  if (paidFirst) {
    const paidUp = await payFor(pending.map((p) => p.text), target, billed, { geminiTimeoutMs: geminiWait(extra?.waiting, extra?.lane) })
    paidTried = true
    if (paidUp) {
      pending.forEach((p, n) => { out[p.i] = paidUp[n] })
      return { values: out, passthrough }
    }
  }

  if (localMtConfigured()) {
    // Group by DETECTED source: one server round trip per source language, not per string.
    const bySource = new Map<string, { text: string; i: number }[]>()
    for (const item of pending) {
      const hinted = extra?.hintFor?.(item.text)
      const { lang: source, detected } = hinted ? { lang: hinted, detected: true } : sourceLangFor(item.text)
      // A same-language leg is not a translation. Mark it rather than dropping it through to
      // the paid provider, which would BILL for translating Vietnamese into Vietnamese — the
      // exact shape of the Tiki backfill plus eager 'vi' warming.
      // ⛔ ONLY ON A POSITIVE DETECTION. An ASSUMED source that happens to equal the target is
      // not evidence of anything; claiming passthrough there hands the reader untranslated text
      // and reports success.
      if (source === target) {
        // ⚠️ An UNDETECTED source is only left for the paid provider when there IS one. With no
        // paid key the string has nowhere else to go, and marking it failed would re-run the
        // same losing inference on every render forever (codex). Serve it, cache nothing.
        if (detected || !paidUsable()) { passthrough[item.i] = true }
        continue
      }
      const group = bySource.get(source)
      if (group) group.push(item)
      else bySource.set(source, [item])
    }
    const rejects: Record<string, number> = {}
    for (const [source, group] of bySource) {
      const local = await localTranslate(group.map((g) => g.text), source, target, localTimeout, { interactive: !!extra?.lane, shortOk: extra?.shortOk })
      if (!local) continue // server down — everything in this group falls through to paid
      group.forEach((g, n) => {
        out[g.i] = local.values[n]
        // The server answered; a null from it is the gate's verdict, and the same line gets the same verdict again.
        if (local.values[n] == null) gateRefused[g.i] = true
      })
      for (const [reason, count] of Object.entries(local.rejects)) {
        rejects[reason] = (rejects[reason] ?? 0) + (count ?? 0)
      }
    }
    const refused = Object.values(rejects).reduce((a, b) => a + b, 0)
    if (refused > 0) console.log('[mt-local:reject]', JSON.stringify({ target, refused, of: chunk.length, ...rejects }))
    pending = pending.filter((p) => out[p.i] == null && !passthrough[p.i])
    if (pending.length === 0) return { values: out, passthrough }
  }

  // Whatever the box model could not translate (or refused) still deserves a good answer.
  const remaining = pending.map((p) => p.text)
  const paid = paidTried ? null : await payFor(remaining, target, billed, { geminiTimeoutMs: geminiWait(extra?.waiting, extra?.lane) })

  if (!paid || paid.length !== remaining.length) {
    // No paid answer. Keep whatever the box model DID translate; the rest stay null and the
    // caller leaves them untranslated rather than caching source text as a translation.
    // ⛔ A REFUSAL IS AN ANSWER. Returning null here also for a chunk whose only answers were refusals is what made
    // the owner's "hey" a dead provider on 2026-10-21 (ChunkResult.refused). Null is kept for "nothing answered".
    // ⚠️ FINAL ONLY WITH NO PAID PROVIDER LEFT: a usable key that failed this time is the retry's first stop. Asked
    // AFTER payFor, on purpose — a 401 in this very request benched the key, and then the refusal is final.
    return out.some((v) => v != null) || passthrough.some(Boolean) || gateRefused.some(Boolean)
      ? { values: out, passthrough, refused: paidUsable() ? undefined : gateRefused }
      : null
  }
  pending.forEach((p, n) => { out[p.i] = paid![n] })
  return { values: out, passthrough }
}

/**
 * Translate a batch of strings into `target`, preserving input order and
 * duplicates. Results are cached in the DB so the same source string is never
 * re-translated. If AZURE_TRANSLATOR_KEY is missing, returns inputs as-is.
 */
export async function translateBatch(
  texts: string[],
  target: Lang,
  opts?: {
    cachedOnly?: boolean
    /** Re-translate a cached template whose {placeholders} no longer match its source. The warm cron
     *  only: on a live request a deterministic engine would be re-billed for the same wrong answer. */
    refreshBrokenTemplates?: boolean
    /**
     * EPHEMERAL mode: translate, but do NOT write the result into the shared `Translation`
     * table. Reads still hit it (a cache hit costs nothing and reveals nothing).
     *
     * ⚠️ Required for PRIVATE text — live chat translation (POST /api/messages/translate).
     * The cache is keyed by `sha1(source)` with NO owner column and is read by every page
     * for every user, so a written row is effectively public: anyone who can guess or
     * replay a message's exact text could confirm it, and the row outlives the message
     * (chat deletion would not evict it). The provider still sees the text — that is
     * inherent to translating it — but our own database must not accumulate a permanent,
     * unowned copy of people's conversations.
     */
    skipWrite?: boolean
    /**
     * Optional out-param: set `providerFailed = true` if any chunk came back null or
     * misaligned, i.e. the returned text is SOURCE FALLBACK rather than a translation.
     *
     * Without this a caller cannot tell "the provider is down" from "this text translates
     * to itself" — both look like output === input. A live request needs that distinction
     * to answer retryably instead of handing back originals the client would cache as
     * final (codex + Gemini, review of the chat-translate endpoint).
     *
     * `failedTexts`, when the caller passes a Set, receives every SOURCE string that came back as
     * fallback — so a live caller can answer the strings that DID translate and retry only the
     * rest. Without it one refused string sank the whole chat batch: `providerFailed` is a single
     * flag, and the chat route answered 503 for every message in it (owner test, 2026-10-20).
     *
     * `refusedTexts`, when passed, receives the strings among `failedTexts` that failed by REFUSAL — the box model
     * answered, its gate refused the output, no paid provider is left to ask (ChunkResult.refused) — so a live caller
     * can answer them as final instead of retrying an outage that is not one: on 2026-10-21 the owner's "hey" was 503'd
     * and asked for six times in 90s. ⚠️ PURELY ADDITIVE: a refused string still sets `providerFailed` and still lands
     * in `failedTexts`, exactly as before (/api/translate answers `partial` from `providerFailed`), and what this
     * function returns and caches is unchanged for every caller.
     */
    stats?: { providerFailed: boolean; failedTexts?: Set<string>; refusedTexts?: Set<string> }
    /**
     * Source language per input string, decided by the caller — live chat's own detector. Strings it names skip
     * sourceLangFor; the rest are detected as before.
     */
    sourceHint?: Map<string, string>
    /**
     * Attribution tag for the `[translate:spend]` billable-char log — 'warm' | 'warm-cron' |
     * 'api' | 'chat' | 'health' | … Lets a future cost spike be diagnosed by source in the logs,
     * INCLUDING ephemeral chat, which never lands in the cache table a SQL query could tally.
     */
    source?: string
  },
): Promise<string[]> {
  // Collect the unique strings that actually need translating (letter-free strings — prices,
  // phone numbers, emoji — are identical in every language and never billed; see worthTranslating).
  const uniq = translatableUniq(texts)
  const out = new Map<string, string>() // source text -> translated

  if (uniq.length === 0) return texts

  // 1) Pull whatever is already cached.
  const hashes = uniq.map(hash)
  const cached = await db.translation.findMany({ where: { target, hash: { in: hashes } } })
  const cachedByHash = new Map(cached.map((c) => [c.hash, c.value]))
  // Anything not cached is a candidate for paid work — EXCEPT a string already in the target
  // language, which resolves to itself for free: no provider call, and no cache row (an
  // identity row would be pure noise, and skipWrite callers must persist nothing anyway).
  //
  // The same-language test sits AFTER the cache read, deliberately. A string may have been
  // translated to something better than itself on an earlier pass, and a cached value must
  // always beat our own guess — testing first would discard that translation and hand back
  // source text.
  //
  // A skip must NOT set stats.providerFailed: "translates to itself" is exactly the case that
  // flag exists to distinguish from "the provider is down", so a live caller still answers 200
  // rather than 503.
  const misses: string[] = []
  for (const t of uniq) {
    // Place names alone: spelled for the target before the cache is even read (a row written before this rule may say
    // "The German leader"), and never written to it.
    const spelled = spelledPlace(t, target)
    if (spelled != null) { out.set(t, spelled); continue }
    const hit = cachedByHash.get(hash(t))
    // refreshBrokenTemplates (the nightly warm cron only): a cached TEMPLATE whose {placeholders} an
    // engine renamed or dropped is re-translated, numbered this time, and overwritten — bounded to one
    // attempt per cron run, never on a live request.
    const brokenHit = hit != null && !!opts?.refreshBrokenTemplates && !templateIntact(hit, t)
    if (hit != null && !brokenHit) out.set(t, hit)
    // A broken row is re-translated, never passed through as "already in the target" — that would serve
    // the source and write nothing, and the row would stay broken forever.
    else if (!brokenHit && alreadyInTarget(t, target)) out.set(t, t)
    else misses.push(t)
  }

  // 2) Translate the misses via Azure (if configured), else passthrough.
  if (misses.length > 0) {
    // cachedOnly = the route's degrade path (rate-limited/budget-exhausted caller):
    // serve the free cache hits, pass misses through as source, call NO provider.
    if (opts?.cachedOnly) {
      for (const t of misses) out.set(t, t)
    } else if (!paidUsable() && !localMtConfigured()) {
      // ⚠️ localMtConfigured() BELONGS IN THIS GUARD. Without it a box running ONLY the
      // self-hosted model — the whole point of MT_LOCAL_URL — takes this branch and passes
      // every string through untranslated, silently, because the check only ever asked
      // about the PAID providers.
      if (!warnedNoKey) {
        console.warn('[translate] no provider configured (set MT_LOCAL_URL or GOOGLE_TRANSLATE_API_KEY) — returning source text untranslated.')
        warnedNoKey = true
      }
      for (const t of misses) out.set(t, t)
    } else {
      const billed = { chars: 0, strings: 0 }
      for (const chunk of chunkTexts(misses)) {
        // ⛔ LIVE CHAT STAYS ON THE PAID PROVIDER, ON PURPOSE. The box model has ONE inference
        // worker behind one lock: measured, a small request issued while a 120-string import
        // batch was running took 5.8s (the batch itself took 14.7s — the slicing bounds the
        // wait, it does not remove it). Google answers chat in ~200ms. Chat is also the one
        // caller where volume is trivial and latency is the product, so the trade that makes
        // sense for 90M characters of catalogue is exactly backwards here. `skipWrite` already
        // marks this traffic as private and uncached; this marks it as latency-critical.
        // ⛔ INTERACTIVE CALLERS ASK THE PAID PROVIDER FIRST — an ORDERING, not a bypass. The box model has
        // ONE inference worker behind one lock: measured, a small request issued during a
        // 120-string import batch took ~6s, where Google answers in ~200ms. Chat is the one
        // caller whose volume is trivial and whose latency IS the product, so the trade that
        // makes sense for 90M characters of catalogue is backwards here. It still falls back to
        // local if the paid provider is missing or failing, because slow beats silent.
        // `{price}` goes to the engine as `{0}` and is named back below (src/lib/i18n/placeholders.ts): engines
        // translate a named placeholder like a word, and a template that lost its placeholder falls back
        // to English for every reader of that language.
        const sendable = chunk.map(numberPlaceholders)
        const hints = opts?.sourceHint
        const hintBySent = hints ? new Map(sendable.map((sent, k) => [sent.text, hints.get(chunk[k])])) : null
        // English and Vietnamese are the site's two languages, so their every string goes to Gemini first too (owner, 2026-11-13:
        // "proper vietnamese english translations"); the other nine keep the box model first for bulk until its nightly replacement.
        const translated = await translateChunk(sendable.map((s) => s.text), target, billed, LATENCY_CRITICAL.has(opts?.source ?? '') || target === 'en' || target === 'vi', {
          hintFor: hintBySent ? (t) => hintBySent.get(t) : undefined,
          // Live chat only: its sole cache is a private 24-hour entry, never the shared table (see gateTranslation).
          shortOk: opts?.source === 'chat' && !!opts?.skipWrite,
          // The chat lane is for a person waiting on a short line — chat and the concierge — not a listing's first
          // view, whose hundreds of strings would queue chat behind them all over again.
          lane: opts?.source === 'chat' || opts?.source === 'concierge',
          // A person is waiting (LATENCY_CRITICAL): Gemini's page wait, not the background one.
          waiting: LATENCY_CRITICAL.has(opts?.source ?? ''),
        })
        // A response with a DIFFERENT length than the request is misaligned — pairing
        // translated[i] with chunk[i] would cache wrong translations forever (audit).
        if (!translated || translated.values.length !== chunk.length) {
          for (const t of chunk) out.set(t, t) // failure/misalignment → source fallback
          if (opts?.stats) {
            opts.stats.providerFailed = true
            for (const t of chunk) opts.stats.failedTexts?.add(t)
          }
          continue
        }
        await Promise.all(
          chunk.map(async (src, i) => {
            if (translated.passthrough[i]) {
              // Already in the target language: serve it, cache nothing, report no failure.
              out.set(src, src)
              return
            }
            const raw = translated.values[i]
            const value = raw == null ? raw : restorePlaceholders(raw, sendable[i].names)
            // ⛔ A NULL IS "NO TRANSLATION", NOT "TRANSLATES TO ITSELF". The box model's gate
            // refuses output it believes is a hallucination, and if no paid provider answered
            // either, the honest result is untranslated source — served, but NEVER cached.
            // Writing `value = src` here would persist "this string translates to itself" in a
            // table with no expiry, so the bad row would outlive the outage and no later run
            // would ever retry it. Serve source, mark the batch as failed, cache nothing.
            if (value == null) {
              out.set(src, src)
              if (opts?.stats) {
                opts.stats.providerFailed = true
                opts.stats.failedTexts?.add(src)
                // Which kind of failure: a refusal is final, an outage is not (see `stats`).
                if (translated.refused?.[i]) opts.stats.refusedTexts?.add(src)
              }
              return
            }
            out.set(src, value)
            // skipWrite = private text (chat): serve the translation, persist nothing.
            if (opts?.skipWrite) return
            try {
              await db.translation.upsert({
                where: { hash_target: { hash: hash(src), target } },
                create: { hash: hash(src), target, value },
                // In a UI-only language the row takes an engine's id with its text (writtenByMachine): the daily job may have written this
                // one, checked, a moment ago, and unchecked text must not stay under its id.
                update: UI_ONLY_LANGS.has(target as AnyLanguage) ? { value, id: `c${hash(`${hash(src)}|${target}`).slice(0, 24)}` } : { value },
              })
            } catch {
              /* cache write is best-effort */
            }
          }),
        )
      }
      const billedChars = billed.chars
      const billedStrings = billed.strings
      // Per-source billable-char attribution (structured log): a future cost spike is one
      // `[translate:spend]` grep away, source-tagged — including ephemeral chat, which never
      // reaches the cache table a SQL tally could see.
      if (billedChars > 0) {
        console.log('[translate:spend]', JSON.stringify({ source: opts?.source ?? 'other', target, chars: billedChars, strings: billedStrings }))
      }
    }
  }

  // 3) Map back onto the original (ordered, possibly duplicated) input.
  return texts.map((t) => (t && t.trim() ? out.get(t) ?? t : t))
}

/**
 * How many UNIQUE, non-trivial strings in `texts` are NOT yet cached for `target`,
 * and their total length — i.e. the BILLABLE work this batch would trigger. The
 * public /api/translate endpoint uses this to bound paid translation WITHOUT
 * rejecting large but already-cached batches (the full UI dictionary, repeat
 * listing views), which cost nothing.
 */
export async function uncachedStats(texts: string[], target: Lang): Promise<{ count: number; chars: number }> {
  // Same-language strings are excluded for the same reason worthTranslating's output is: this
  // estimate and the actual paid work must stay in LOCK-STEP (see worthTranslating). Counting
  // a string translateBatch will now skip would over-state the bill and could reject a batch
  // that is in fact free.
  // A text of place names only is spelled, not billed (spelledPlace) — same lock-step.
  const uniq = translatableUniq(texts).filter((t) => !alreadyInTarget(t, target) && spelledPlace(t, target) == null)
  if (uniq.length === 0) return { count: 0, chars: 0 }
  const cached = await db.translation.findMany({
    where: { target, hash: { in: uniq.map(hash) } },
    select: { hash: true },
  })
  const cachedSet = new Set(cached.map((c) => c.hash))
  let count = 0
  let chars = 0
  for (const t of uniq) {
    if (!cachedSet.has(hash(t))) { count++; chars += t.length }
  }
  return { count, chars }
}

// EAGER warm set = the TOP visitor languages only (vi is the home market; zh/ko/ja/ru are
// the biggest inbound markets per the GSO arrival data the language list is built from).
// Warming all 10 non-EN languages on every create/edit billed ~10k chars/listing (~$0.20
// at Google's $20/M) with most of it never read. The long tail (km/ms/th/fr/hi) fills via
// the nightly warm-translations cron (which sweeps ALL languages for missing rows) or
// lazily on first view through /api/translate. Sequential to respect provider throttles.
/** Global hourly ceiling on automatic warm-translation batches (all accounts combined).
 *  Sized well above organic publishing — ~500 listings/hour — so it only ever bites on a
 *  runaway or an abuse burst, never on real sellers. */
const WARM_GLOBAL_HOURLY = 500

const EAGER_WARM_LANGS: Lang[] = (['vi', 'zh-Hans', 'ko', 'ja', 'ru'] as Lang[]).filter((l) => LANGS.includes(l))

/**
 * Warm the translation cache for freshly authored content (listing title,
 * description, attribute values, location) into the TOP visitor languages, so the
 * public read path is a pure cache hit where it matters most — the nightly cron
 * completes the long tail. Best-effort and non-blocking — call from a Next.js
 * `after()` so it never delays the response.
 */
export async function warmTranslations(texts: string[], langs: Lang[] = EAGER_WARM_LANGS): Promise<void> {
  const clean = Array.from(new Set(texts.filter((t) => t && t.trim().length > 0)))
  if (clean.length === 0 || (!paidUsable() && !localMtConfigured())) return
  // ⚠️ A GLOBAL, FAIL-CLOSED CEILING ON THE ONLY UNCAPPED PAID CALL IN THE PUBLISH PATH.
  // This runs from `after()` on EVERY listing create and bulk-import row, and it calls Google/Azure
  // translate once per language — six of them. Until now nothing bounded it: chargeCharBudget()
  // lives in /api/translate and guards the user-facing route only, so the automatic warm had no
  // budget at all. The per-account publish limiter is not a substitute, because it fails OPEN by
  // design (posting is the marketplace's core action and a limiter blip must not stop sellers).
  // So the breaker goes on the SPEND instead of the post — the same shape semantic-rank.ts and
  // ai-guard.ts already use. `strict: true` means an rl_check outage SKIPS the warm rather than
  // un-capping it; the cost is only that these strings translate on demand later (still cached),
  // which is exactly the degrade path `cachedOnly` already exists for.
  const budget = await rateLimit('warm-translate-global', 'global', WARM_GLOBAL_HOURLY, '1 h', { strict: true })
  if (!budget.success) return
  for (const l of langs) {
    try { await translateBatch(clean, l, { source: 'warm' }) } catch { /* best-effort per language */ }
  }
  // Vietnamese-authored (or any non-Latin) content must ALSO warm INTO English —
  // the EN UI renders source text verbatim otherwise (user report 2026-07-14:
  // vi description shown raw under the English UI). Gated by script detection so
  // English source never pays for an EN→EN round trip; runs regardless of the
  // langs param so the nightly cron gets it too.
  const nonEn = clean.filter((t) => detectContentLang(t) !== null)
  if (nonEn.length > 0) {
    try { await translateBatch(nonEn, 'en', { source: 'warm' }) } catch { /* best-effort */ }
  }
}

/**
 * Read ALREADY-CACHED translations (NO API calls) for some source texts across every
 * language → `{ [sourceText]: { [lang]: translated } }`. A server page EMBEDS this so the
 * client renders the visitor's language SYNCHRONOUSLY — no flash, no per-request translate,
 * and no per-language cache variants (the page stays a single ISR entry). One indexed read.
 */
// `strict`: a database error rejects instead of answering {} (a language folder's UI dictionary must not cache English: ui-dict.server.ts).
// `checked`: only the rows written on purpose (writtenByMachine).
export async function cachedTranslations(texts: string[], opts: { langs?: readonly string[]; strict?: boolean; checked?: boolean } = {}): Promise<Record<string, Record<string, string>>> {
  const clean = Array.from(new Set(texts.filter((t) => t && t.trim().length > 0)))
  if (clean.length === 0) return {}
  const byHashSource = new Map(clean.map((t) => [hash(t), t]))
  const rows = await db.translation.findMany({
    // `langs`: only these targets (PAGE_EMBED_LANGS on a page render — the rest are not read, let alone shipped).
    where: { hash: { in: [...byHashSource.keys()] }, ...(opts.langs ? { target: { in: [...opts.langs] } } : {}) },
    select: { hash: true, target: true, value: true, ...(opts.checked ? { id: true } : {}) },
  }).catch((e: unknown) => { if (opts.strict) throw e; return [] })
  const out: Record<string, Record<string, string>> = {}
  for (const r of rows) {
    const src = byHashSource.get(r.hash)
    if (!src || (opts.checked && writtenByMachine(r.id))) continue
    ;(out[src] ||= {})[r.target] = r.value
  }
  // A text of place names only ("Thủ Đức", a listing's location) is spelled for English and Vietnamese instead of read: a
  // row written before the rule may hold an engine's guess ("The German leader"). Both are always embedded, so the page
  // renders them with no client translation at all.
  for (const src of clean) {
    for (const l of ['en', 'vi'] as const) {
      if (opts.langs && !opts.langs.includes(l)) continue
      const spelled = spelledPlace(src, l)
      if (spelled != null) (out[src] ||= {})[l] = spelled
    }
  }
  return out
}

/**
 * A row an engine wrote for whoever asked (Prisma's default id) or the removed Gemma job did: nobody checked it. The rule of mt-job.ts
 * doneKeys, in code. ⛔ A listing is shown to a reader of the twelve new languages only in rows that are NOT these: anyone can have an
 * engine row made for any text, through the public /api/translate.
 */
export const writtenByMachine = (id: string) => /^c[a-z0-9]{24}$/.test(id) || id.startsWith('gemma1_')

/** The checked rows saved for `texts` in `target`, in order; null where there is none (which a text that translates to itself is not). No provider, no write. */
export async function savedTranslations(texts: string[], target: Lang): Promise<(string | null)[]> {
  const map = await cachedTranslations(texts, { langs: [target], checked: true })
  return texts.map((t) => map[t]?.[target] ?? null)
}

/**
 * The languages a PAGE embeds: the two it renders on the server. ⛔ NOT THE NINE MACHINE-TRANSLATED ONES (owner, 2026-11-25,
 * "1 yes": page weight for Seobility's 500 KB limit). They rode in every page for the few readers who switch to them — a
 * long rental description ×11 was ~80 KB of a 486 KB listing page, the card titles ~40 KB of a category page. Those readers
 * get theirs from the client path (useLocalized → useTr), a moment after the page draws, from the same cache.
 */
export const PAGE_EMBED_LANGS = ['en', 'vi'] as const

/**
 * Attach `titleI18n` (pre-warmed title translations) to a list of cards so they render in the reader's language with no
 * client fetch. `onlyLang` (an API answer for one reader: the `lang` param or cookie) embeds just that language. Without it
 * (a page render) only `en` is embedded (PAGE_EMBED_LANGS: `vi` is covered by `titleVi` or the source).
 * ⛔ `en` FOR A TITLE NOT WRITTEN IN ENGLISH (Seobility, 2026-11-25: "4 text blocks invisible to AI bots" on /): a seller's
 * "Căn Hộ 1 Phòng Ngủ Ngay Landmark 81" reached the English page's HTML in Vietnamese and turned English in the browser
 * (listing-content.tsx useMachineEn), so a crawler that runs no script read Vietnamese where a reader read English.
 * The card's own test decides it (detect-lang titleShownTranslatedInEnglish, shared with listing-content.tsx localizedPlan).
 */
export async function localizeListingTitles<T extends { title: string; titleVi?: string | null }>(
  listings: T[],
  onlyLang?: string,
): Promise<(T & { titleI18n?: Record<string, string> })[]> {
  if (!listings.length || onlyLang === 'vi') return listings
  const lang = onlyLang ?? 'en'
  const takesEn = (l: T) => titleShownTranslatedInEnglish(l.title, l.titleVi)
  const asked = lang === 'en' ? listings.filter(takesEn) : listings
  if (!asked.length) return listings
  const map = await cachedTranslations(asked.map((l) => l.title), { langs: [lang], checked: UI_ONLY_LANGS.has(lang as AnyLanguage) })
  return listings.map((l) => {
    const value = map[l.title]?.[lang]
    if (!value || (lang === 'en' && !takesEn(l))) return l
    return { ...l, titleI18n: { [lang]: value } }
  })
}
