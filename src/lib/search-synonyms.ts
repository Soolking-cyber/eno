/**
 * SEARCH SYNONYMS — the groups in src/data/search-synonyms.json, folded once, and the scan that turns a
 * query's tokens into search UNITS. Pure: no db, no 'server-only', so the feed, the typeahead and the
 * relevance scorer (text-relevance.ts) all read one definition.
 *
 * ⛔ A UNIT IS WHAT THE QUERY MUST MATCH ONCE. "xe máy" is one unit, not the tokens `xe` AND `may`:
 * as two substring tokens they matched a sports bra and a MacBook ("máy tính") — 1,111 rows on
 * production, 2026-09-29. As one unit it is the phrase at a word start OR any of its group's terms.
 * Tokens outside every group stay one unit each, exactly as before.
 */
import data from '@/data/search-synonyms.json'
import { fold } from './fold'

/**
 * One thing a query asks for: `terms[0]` is what the reader typed, the rest are its synonyms.
 * `typed` (default 1) is how many leading terms count AS TYPED — the typed word plus its English singulars ("houses" →
 * "house"), which score as typed (text-relevance.ts) and match as a whole word (search-match.ts unitClause).
 * Every later term is a synonym: a word start, scored at SYNONYM_FACTOR.
 */
export type SearchUnit = {
  terms: string[]
  synonym: boolean
  typed?: number
  /** The unit names a city: how `Listing.city` spells it (search-match.ts unitClause). */
  cities?: readonly string[]
}

/**
 * `alsoTyped`: words a reader types for the group that no listing says (Russian, 2026-12-22: "ищу квартиру" found 0 beside 1,700
 * apartments). They lead INTO the group and are never one of its terms, so an "apartment" search does not grow a clause for each.
 * `city`: the group names a place, as `Listing.city` spells it (SearchUnit.cities, cityWordMask below).
 * `notCity`: everyday phrases, as typed, that fold to the city's letters (namesCity).
 */
type Group = { terms: string[]; alsoTyped?: string[]; city?: string[]; notCity?: string[] }

/** Folded, de-duplicated groups (`terms` in file order). */
export const SYNONYM_GROUPS: readonly (readonly string[])[] = (data.groups as Group[]).map((g) =>
  [...new Set(g.terms.map((t) => fold(t)).filter(Boolean))],
)

/** folded term → its group. A term listed in two groups keeps the first (the file should not do that). */
const GROUP_OF = new Map<string, readonly string[]>()
for (const g of SYNONYM_GROUPS) for (const t of g) if (!GROUP_OF.has(t)) GROUP_OF.set(t, g)
const CITY_TERMS = new Set<string>()
const CITIES_OF = new Map<readonly string[], readonly string[]>()
const NOT_CITY = new Map<readonly string[], readonly string[]>()
;(data.groups as Group[]).forEach((g, i) => {
  for (const t of (g.alsoTyped ?? []).map((w) => fold(w))) if (!GROUP_OF.has(t)) GROUP_OF.set(t, SYNONYM_GROUPS[i])
  if (g.city) CITIES_OF.set(SYNONYM_GROUPS[i], g.city)
  if (g.notCity) NOT_CITY.set(SYNONYM_GROUPS[i], g.notCity.map((t) => t.normalize('NFC').toLowerCase()))
  if (g.city) for (const t of [...g.terms, ...(g.alsoTyped ?? [])]) CITY_TERMS.add(fold(t))
})

/**
 * ⛔ A CITY IS TOLD FROM ITS LOOK-ALIKES BY THE WORDS AS TYPED (opus, commit gate 2026-12-22). Folded, everyday words are cities:
 * "đa năng" (multi-purpose) = Đà Nẵng, "nhà trang trí" (decorated house) = Nha Trang, "đá lát" (paving) = Đà Lạt. Hải Phòng and
 * Cần Thơ are no group at all: "hai phong" (two rooms) and "can tho" (tradesman wanted) are as common without marks as the city. Nor are
 * Hội An ("xe hơi an toàn"), Phan Thiết ("phần thiết kế") and other small places: almost no listings, only look-alikes.
 * ACCEPTED: without marks "ghe da nang" is the city, as most people type it. ONLY those phrases (`notCity`) are refused: every other spelling, a wrong tone mark included ("Đà Nẳng"),
 * is the city.
 */
function namesCity(typed: readonly string[], group: readonly string[]): boolean {
  const from = typed.join(' ').normalize('NFC').toLowerCase() + ' '
  return !(NOT_CITY.get(group) ?? []).some((p) => from.startsWith(p + ' '))
}

/** The longest group term, in words — the widest run the scan below has to try. */
const MAX_WORDS = Math.max(1, ...[...GROUP_OF.keys()].map((t) => t.split(' ').length))

/**
 * For each word of a query split on whitespace, whether it is part of a city's name. The zero-result word drop never drops one
 * (word-drop.ts): "apartment nha trang" with no Nha Trang home on the site must stay empty — with its offer of an alert —
 * and not become "Showing results for nha apartment" over Saigon's. Pure.
 */
export function cityWordMask(words: readonly string[]): boolean[] {
  const typed = words.map((w) => w.normalize('NFC').replace(/^[^\p{L}\d]+|[^\p{L}\d]+$/gu, ''))
  const bare = typed.map((w) => fold(w))
  const mask = words.map(() => false)
  for (let i = 0; i < words.length; ) {
    const len = Array.from({ length: MAX_WORDS }, (_, k) => MAX_WORDS - k).find((n) => {
      const run = bare.slice(i, i + n).join(' ')
      return i + n <= words.length && CITY_TERMS.has(run) && namesCity(typed.slice(i), GROUP_OF.get(run)!)
    }) ?? 0
    for (let j = 0; j < len; j++) mask[i + j] = true
    i += len || 1
  }
  return mask
}

/**
 * ENGLISH PLURALS FIND THEIR SINGULAR (search, 2026-12-11). Measured on production that day: "cars" found 1 listing while
 * "car" found 295, "houses for rent" 0 while "house" found 457 — the typed word had to be in the text as typed, and a listing
 * says "car", not "cars". So a plural-looking word also matches its singular AS A WHOLE WORD (search-match.ts wholeWord,
 * `typed` in SearchUnit), and the singular scores as typed. ⛔ Not a substring and not a bare word start (opus, commit gate):
 * "parts" → "part" matched every "apartment", "beds" → "bed" every "bedroom", "cars" → "car" a Kia Carnival.
 * ⚠️ The cost: "houses" no longer finds a "townhouse" that never says "house" alone — the typed "houses" still does.
 * ⛔ ONLY THE SAFE STEMS (opus, plan review): "-es" comes off only after ch/sh/x/ss/z ("watches" → watch, "boxes" → box,
 * "glasses" → glass); every other "-es" loses just the "s" ("houses" → house, "cases" → case — stripping "es" made "hous" and
 * "cas", which matched Casio and cash). "-ies" offers both "-ie" and "-y" ("movies" → movie, "batteries" → battery); both are
 * alternatives of one unit, so the one that is not a word costs nothing.
 * ⚠️ NOT A PLURAL: a word ending in -us, -is or -ss ("plus", "asus", "tennis", "glass"), or one listed below.
 * Lower-case a–z words of 4+ letters only: Vietnamese and model numbers are never touched.
 */
const NOT_PLURAL = new Set(['lens', 'news', 'series', 'species', 'canvas', 'atlas', 'gas', 'yes', 'ios', 'macos', 'chaos', 'physics', 'maths', 'mathematics', 'thanks', 'always', 'perhaps', 'whereas'])

/** The singular forms a folded token may stand for, most likely first; [] when it is not an English plural. */
export function singularsOf(token: string): string[] {
  if (!/^[a-z]{4,}$/.test(token) || !token.endsWith('s') || /(us|is|ss)$/.test(token) || NOT_PLURAL.has(token)) return []
  const out: string[] = []
  if (/(ch|sh|x|ss|z)es$/.test(token)) out.push(token.slice(0, -2))
  else if (token.endsWith('ies')) out.push(token.slice(0, -1), `${token.slice(0, -3)}y`)
  else out.push(token.slice(0, -1))
  return out.filter((s) => s.length >= 3)
}

/**
 * Folded tokens → units: a left-to-right, longest-match-first scan of contiguous token runs against
 * the group terms. A matched run becomes ONE unit whose first term is the run as typed, followed by
 * the rest of its group; anything else is a unit of its own token.
 * A run whose LAST word is an English plural also tries its singular against the groups ("washing machines", "motorbikes"),
 * and a token in no group carries its singulars as alternatives (singularsOf above).
 * `typed`: the same tokens before folding. A caller that has them passes them, so a city is told from its look-alikes (namesCity).
 */
export function unitsFor(foldedTokens: readonly string[], typed: readonly string[] = foldedTokens): SearchUnit[] {
  const units: SearchUnit[] = []
  for (let i = 0; i < foldedTokens.length; ) {
    let matched = 0
    for (let len = Math.min(MAX_WORDS, foldedTokens.length - i); len >= 1; len--) {
      const words = foldedTokens.slice(i, i + len)
      const run = words.join(' ')
      const head = words.slice(0, -1)
      const candidates = [run, ...singularsOf(words[words.length - 1]).map((s) => [...head, s].join(' '))]
      const hit = candidates.find((c) => GROUP_OF.has(c))
      const found = hit ? GROUP_OF.get(hit)! : null
      if (found && CITIES_OF.has(found) && !namesCity(typed.slice(i), found)) {
        // A look-alike stays one phrase: as loose words "máy đa năng" went from 9 listings to 46.
        units.push({ terms: [run], synonym: false })
        matched = len
        break
      }
      if (found) {
        const group = found
        const singulars = candidates.slice(1)
        const lead = [run, ...singulars]
        const cities = CITIES_OF.get(group)
        units.push(singulars.length
          ? { terms: [...lead, ...group.filter((t) => !lead.includes(t))], synonym: true, typed: lead.length }
          : { terms: [run, ...group.filter((t) => t !== run)], synonym: true, ...(cities ? { cities } : {}) })
        matched = len
        break
      }
    }
    if (matched) {
      i += matched
    } else {
      const singulars = singularsOf(foldedTokens[i])
      units.push(singulars.length
        ? { terms: [foldedTokens[i], ...singulars], synonym: true, typed: 1 + singulars.length }
        : { terms: [foldedTokens[i]], synonym: false })
      i++
    }
  }
  return units
}

/**
 * WORDS THAT SAY WHAT KIND OF LISTING, NOT WHAT IS IN IT (search, 2026-12-11). "house for rent" found 1 listing while "house"
 * found 457, "cars for sale" 0, "teaching jobs" 3: every word had to be in the listing's text, and almost no rental says
 * "for rent". These words leave the text and choose the listing TYPE instead (feed-query.ts `intentScopeFromWords`), the way
 * condition words leave it (splitConditionWords below).
 * ⛔ MATCHED ON THE WORDS AS TYPED, BEFORE fold() — the condition words' reason: fold() makes "bán" (sell) and "bàn" (a table)
 * the same `ban`. And bare "bán" is NOT here: "nhân viên bán hàng" is a sales JOB (opus, plan review). Only "cần bán" says sell.
 * ⚠️ TWO DIFFERENT KINDS IN ONE QUERY ("rent or buy") choose nothing: every word stays text, as before.
 * ⚠️ The scope is a hint, never a wall: a scoped search that finds nothing is answered without it (resolveFeedFilters) —
 * "house for sale" has no house for sale, only houses for rent.
 */
export type IntentType = 'rent' | 'sell' | 'job'

/** Longest phrases first: "cho thuê" before "thuê", "for rent" before "rent". */
const INTENT_PHRASES: readonly { words: readonly string[]; type: IntentType }[] = [
  { words: ['for', 'rent'], type: 'rent' },
  { words: ['to', 'rent'], type: 'rent' },
  { words: ['for', 'lease'], type: 'rent' },
  { words: ['cho', 'thuê'], type: 'rent' },
  { words: ['for', 'sale'], type: 'sell' },
  { words: ['cần', 'bán'], type: 'sell' },
  { words: ['việc', 'làm'], type: 'job' },
  { words: ['tuyển', 'dụng'], type: 'job' },
  { words: ['thuê'], type: 'rent' },
  { words: ['rent'], type: 'rent' },
  { words: ['rental'], type: 'rent' },
  { words: ['rentals'], type: 'rent' },
  { words: ['job'], type: 'job' },
  { words: ['jobs'], type: 'job' },
  { words: ['hiring'], type: 'job' },
  // ⛔ NOT "vacancy": a room vacancy is a rental (opus, commit gate).
  // Russian (2026-12-22): "rent / to rent", "buy", "job / vacancies", in the forms people type.
  ...['сниму', 'снять', 'снимать', 'аренда', 'аренду', 'арендовать', 'аренды'].map((w) => ({ words: [w], type: 'rent' as const })),
  ...['куплю', 'купить'].map((w) => ({ words: [w], type: 'sell' as const })),
  ...['работа', 'работу', 'вакансия', 'вакансии'].map((w) => ({ words: [w], type: 'job' as const })),
]

/**
 * WORDS THAT ONLY SAY SOMEONE IS LOOKING (2026-12-22): "nha trang looking for apartment", "ищу квартиру" found nothing because
 * no listing says "looking for". They leave the text like the intent words and choose nothing. A query of only these stays as
 * typed. ⛔ Not bare "want"/"need": a listing's own words ("everything you need").
 */
const FILLER_PHRASES: readonly (readonly string[])[] = [
  ['i', 'am', 'looking', 'for'], ["i'm", 'looking', 'for'], ['looking', 'for'], ['searching', 'for'], ['i', 'need'], ['i', 'want'],
  ['ищу'], ['ищем'], ['хочу'], ['нужна'], ['нужен'], ['нужно'],
]

/**
 * Splits a raw query into the words left for the text search and the listing type its intent words ask for. `rest` keeps the
 * reader's own spelling of every other word; `type` is null when no intent word was typed (filler alone has none) or two different kinds were. `used`
 * says intent words were taken out (also when they disagreed — then nothing is taken out and `rest` is `raw`). Pure.
 */
export function splitIntentWords(raw: string): { rest: string; type: IntentType | null; used: boolean } {
  const words = raw.normalize('NFC').trim().split(/\s+/).filter(Boolean)
  const { mask, type } = intentWordMask(words)
  if (!mask.some(Boolean)) return { rest: raw, type: null, used: false }
  return { rest: words.filter((_, i) => !mask[i]).join(' '), type, used: true }
}

/**
 * For each word of a query already split on whitespace, whether it is an intent word, and the one type they ask for — the
 * reading splitIntentWords applies, word by word, for a caller that must keep the words in place (the zero-result word drop,
 * which never drops them). Two different types: no word is marked and `type` is null. Filler ("looking for") is marked too and
 * has no type; a query of nothing but filler has no word marked. Pure.
 */
export function intentWordMask(words: readonly string[]): { mask: boolean[]; type: IntentType | null } {
  const bare = words.map((w) => w.normalize('NFC').toLowerCase().replace(/’/g, "'").replace(EDGE_PUNCT, ''))
  const mask = words.map(() => false)
  const types = new Set<IntentType>()
  for (let i = 0; i < words.length; ) {
    const hit = INTENT_PHRASES.find((p) => p.words.every((t, j) => bare[i + j] === t))
    let run: readonly string[] | undefined = hit?.words
    if (!run) {
      run = FILLER_PHRASES.find((p) => p.every((t, j) => bare[i + j] === t))
      // "looking for sale": the "for" belongs to "for sale", which chooses the type (opus, commit gate).
      const last = run ? i + run.length - 1 : -1
      if (run && run.length > 1 && INTENT_PHRASES.some((p) => p.words.length > 1 && p.words.every((t, j) => bare[last + j] === t))) run = run.slice(0, -1)
    }
    if (hit) types.add(hit.type)
    if (run) {
      for (let j = 0; j < run.length; j++) mask[i + j] = true
      i += run.length
    } else {
      i++
    }
  }
  if (!types.size && !mask.every(Boolean)) return { mask, type: null }
  return types.size === 1 ? { mask, type: [...types][0] } : { mask: words.map(() => false), type: null }
}

/**
 * CONDITION WORDS ARE NOT A UNIT (field-03, UX program 2). "second hand furniture" — the exact slug of
 * our own SEO hub — found 2 unrelated rows while "furniture" found hundreds: as units, `second` and
 * `hand` had to appear in the row's text, and almost no used sofa says "second hand". So the words
 * leave the text — and filter NOTHING (commit gate, 2026-10-04): members' like-new second-hand items are
 * stored like_new (or new before 2026-11-17), so a "not new" filter would drop them. A query of condition words ONLY is the goods browse — items for sale (feed-query.ts).
 * ⛔ NOT A SYNONYM GROUP: groups OR their terms, which would leave `hand` free to match on its own.
 * ⛔ MATCHED ON THE WORDS AS TYPED, BEFORE fold(): fold() makes "cũ" (used) and "củ" (Củ Chi, an HCMC
 * district — and rentals are most of the stock) the same `cu`. Only the ACCENTED "cũ" is a condition
 * word; a bare unaccented `cu` stays an ordinary unit, so "nha cu chi" still finds Củ Chi.
 * ⚠️ 'thanh lý' (a moving-sale clear-out) is NOT here: it names the moving-sale shelf, so it stays
 * a word the rows must match.
 */
const CONDITION_PHRASES: readonly (readonly string[])[] = [
  ['đã', 'qua', 'sử', 'dụng'],
  ['second', 'hand'],
  ['pre', 'owned'],
  ['đồ', 'cũ'],
  ['second-hand'],
  ['secondhand'],
  ['pre-owned'],
  ['preowned'],
  ['used'],
  ['cũ'],
]

/** Punctuation a typed word may carry at either end ("used," "(cũ)") — not part of the word. */
const EDGE_PUNCT = /^[("'“‘[]+|[)"'”’\].,!?;:]+$/g

/**
 * For each word of a query already split on whitespace, whether it belongs to a condition phrase —
 * the reading `splitConditionWords` applies, word by word, for a caller that must keep the words in
 * place: the typo corrector (spell-correct.ts) must neither "correct" `hand` into `han` nor hand back
 * "cũ" folded into the `cu` of Củ Chi. Pure.
 */
export function conditionWordMask(words: readonly string[]): boolean[] {
  const bare = words.map((w) => w.normalize('NFC').toLowerCase().replace(EDGE_PUNCT, ''))
  const mask = words.map(() => false)
  for (let i = 0; i < words.length; ) {
    const hit = CONDITION_PHRASES.find((p) => p.every((t, j) => bare[i + j] === t))
    if (hit) {
      for (let j = 0; j < hit.length; j++) mask[i + j] = true
      i += hit.length
    } else {
      i++
    }
  }
  return mask
}

/**
 * Splits a raw query into the words left for the text search and whether it asked for second-hand.
 * `rest` keeps the reader's own spelling of every other word (the district reader and the accented
 * title recall downstream need it); it is '' when the query was ONLY condition words ("second hand",
 * "đồ cũ"), which the feed answers as the used-goods browse. Pure.
 */
export function splitConditionWords(raw: string): { rest: string; used: boolean } {
  const words = raw.normalize('NFC').trim().split(/\s+/).filter(Boolean)
  const mask = conditionWordMask(words)
  const used = mask.some(Boolean)
  return { rest: used ? words.filter((_, i) => !mask[i]).join(' ') : raw, used }
}
