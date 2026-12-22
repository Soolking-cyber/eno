/**
 * LEXICAL RELEVANCE FOR THE KEYWORD SEARCH PATH — the `relevance` input the owner's searchScore
 * (ranking-formula.ts: 0.50 relevance · 0.40 trust · 0.10 recency, decided 2026-07-05) has always
 * assumed, computed from the row itself.
 *
 * ⛔ WHY THIS EXISTS: IN PRODUCTION THE KEYWORD PATH IS THE ONLY SEARCH PATH, AND IT HAD NO RELEVANCE.
 * Vertex (semantic-rank.ts) needs K_SERVICE for its credentials and the box is not Cloud Run
 * (infra/vn-node/cutover.md accepted "AI search degrades off Cloud Run"), so every search fell back to
 * `searchText contains token` ordered by the BROWSE rankScore. Measured 2026-09-29: q=iphone opened on
 * a Viettel eSIM and an Under Armour tote bag (each mentions an iPhone in passing), then the phone;
 * q=honda led with a pressure washer that has no "Honda" in its title. The weights are unchanged —
 * this only supplies the relevance term they were written for.
 *
 * Pure: no db, no 'server-only'. The scorer reads title, titleVi, model, brand and category — never
 * the description, which is exactly what a passing mention lives in.
 */
import { fold } from './fold'
import { TAXONOMY } from './taxonomy'
import { searchUnits, withoutEndPunctuation } from './search-match'
import type { SearchUnit } from './search-synonyms'

export type RelevanceRow = {
  title: string
  titleVi: string | null
  model: string | null
  brandSlug: string | null
  subcategorySlug: string | null
  category: { slug: string; name: string; nameVi: string }
}

/**
 * `typed[i]` is unit i's own words as the reader typed them (accents kept, lowercased, NFC) — the
 * keyword ranker's title recall needs them, because Postgres ILIKE cannot fold "tủ lạnh" to "tu lanh".
 */
export type ParsedQuery = { units: SearchUnit[]; phrase: string; typed: string[] }

/**
 * The weights, per unit. A title hit is the strongest evidence; a title that STARTS with the term
 * ("iPhone 18 Pro" for "iphone") a little more; a model/brand hit and a category hit are
 * corroboration. A row that matched recall only through text none of these fields hold (the
 * description, the location) scores DESC_ONLY for that unit and is WEAK.
 * MAX_PER_UNIT is the most one unit can earn (3 + 1 + 2 + 1.5), so relevance stays in [0, 1].
 */
export const REL = {
  TITLE: 3,
  TITLE_START: 1,
  MODEL_BRAND: 2,
  CATEGORY: 1.5,
  DESC_ONLY: 0.3,
  SYNONYM_FACTOR: 0.8,
  PHRASE_BONUS: 0.1,
  MAX_PER_UNIT: 7.5,
} as const

/**
 * Intent maps, built once from TAXONOMY: a folded keyword / name → the subcategories (and category
 * names → the categories) it names. ⚠️ THEY FEED RANKING ONLY, NEVER RECALL: keywords like 'lead' and
 * 'chair' are far too noisy to widen a query with, but a row already found by its text and filed
 * under the aisle the word names is better evidence than one that is not.
 */
const SUB_INTENT = new Map<string, Set<string>>()
const CAT_INTENT = new Map<string, Set<string>>()
const add = (map: Map<string, Set<string>>, key: string, slug: string) => {
  const k = fold(key)
  if (!k) return
  const s = map.get(k)
  if (s) s.add(slug)
  else map.set(k, new Set([slug]))
}
for (const cat of TAXONOMY) {
  add(CAT_INTENT, cat.name, cat.slug)
  add(CAT_INTENT, cat.nameVi, cat.slug)
  for (const sub of cat.subcategories) {
    for (const k of [...sub.keywords, sub.name, sub.nameVi]) add(SUB_INTENT, k, sub.slug)
  }
}

/** The subcategories a folded term names (possibly empty). */
export function subcategoryIntent(term: string): ReadonlySet<string> {
  return SUB_INTENT.get(term) ?? EMPTY
}
const EMPTY: ReadonlySet<string> = new Set()

/**
 * `category|subcategory` → that aisle's OWN names, folded (English and Vietnamese) — for matchClass:
 * a row filed in the aisle a word is the very name of (an iPhone in Phones, “Điện thoại”) names the
 * thing as surely as its title would. ⚠️ KEYED BY BOTH SLUGS: 'storage' is an aisle of Furniture
 * (“Tủ kệ”) and of Electronics (“Lưu trữ”). ⚠️ THE NAMES ONLY, NEVER THE KEYWORDS: the Appliances aisle
 * lists 'tủ lạnh' and 'máy lạnh' among its keywords, and an aircon is still not a fridge.
 */
const AISLE_NAMES = new Map<string, readonly string[]>()
for (const cat of TAXONOMY) {
  for (const sub of cat.subcategories) AISLE_NAMES.set(`${cat.slug}|${sub.slug}`, [fold(sub.name), fold(sub.nameVi)])
}

/**
 * The query's units and the phrase they spell — the same units the feed's text filter matches
 * (searchUnits: fold, ≥2-character tokens, the first six, synonym runs grouped).
 */
export function parseSearchQuery(q: string): ParsedQuery {
  const units = searchUnits(fold(q), q)
  // The same tokens again, each beside the word it was folded from (fold keeps the word count).
  const kept = q.trim().split(/\s+/).map(withoutEndPunctuation).map((raw) => ({ raw: raw.normalize('NFC').toLowerCase(), folded: fold(raw) }))
    .filter((t) => t.folded.length >= 2).slice(0, 6)
  const typed: string[] = []
  let i = 0
  for (const u of units) {
    const n = u.terms[0].split(' ').length
    typed.push(kept.slice(i, i + n).map((t) => t.raw).join(' '))
    i += n
  }
  const phrase = units.length >= 2 ? kept.map((t) => t.folded).join(' ') : ''
  return { units, phrase, typed }
}

const escapeRegExp = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
const WORD_START_CACHE = new Map<string, RegExp>()
/**
 * `term` begins a word of the folded `hay` — the boundary semantics of search-match.ts's WORD_BOUNDARY
 * (and the concierge before it), stated as the regex those LIKE clauses reproduce.
 */
export function wordStart(hay: string, term: string): boolean {
  if (!hay || !term) return false
  let re = WORD_START_CACHE.get(term)
  if (!re) {
    re = new RegExp('(^|[^a-z0-9])' + escapeRegExp(term))
    if (WORD_START_CACHE.size > 500) WORD_START_CACHE.clear()
    WORD_START_CACHE.set(term, re)
  }
  return re.test(hay)
}

type Folded = { title: string; titleVi: string; model: string; brand: string; categoryText: string }

function foldRow(row: RelevanceRow): Folded {
  return {
    title: fold(row.title || ''),
    titleVi: fold(row.titleVi || ''),
    model: fold(row.model || ''),
    brand: (row.brandSlug || '').replace(/-/g, ' '),
    categoryText: fold(`${row.category.name} ${row.category.nameVi}`),
  }
}

/**
 * Evidence for one term: title + model/brand + category, 0 when none of those fields hold it.
 * `own` — the row NAMES the term: its title, model or brand holds it, or the term IS the name of the
 * row's own aisle (AISLE_NAMES), rather than one of the words that merely file a row there
 * (matchClass, below). The weights are unchanged by it.
 */
function termWeight(f: Folded, row: RelevanceRow, term: string): { w: number; own: boolean } {
  let t = 0
  if (wordStart(f.title, term) || wordStart(f.titleVi, term)) {
    t = REL.TITLE
    if (f.title.startsWith(term) || f.titleVi.startsWith(term)) t += REL.TITLE_START
  }
  const m = wordStart(f.model, term) || (!!f.brand && f.brand.startsWith(term)) ? REL.MODEL_BRAND : 0
  const c =
    (row.subcategorySlug != null && subcategoryIntent(term).has(row.subcategorySlug)) ||
    (CAT_INTENT.get(term)?.has(row.category.slug) ?? false) ||
    wordStart(f.categoryText, term)
      ? REL.CATEGORY
      : 0
  const aisleNamed = row.subcategorySlug != null && (AISLE_NAMES.get(`${row.category.slug}|${row.subcategorySlug}`)?.includes(term) ?? false)
  return { w: t + m + c, own: t + m > 0 || aisleNamed }
}

/**
 * Which tier of a keyword search a row belongs to (home-09, UX program 2):
 *  · 'title' — every unit is NAMED by the row: in its own title, model or brand, or as the very name
 *    of the aisle it is filed in;
 *  · 'aside' — at least one unit is only corroborated by the row's aisle or category (a keyword that
 *    files rows there, a category name), or only by text none of those fields hold (the description).
 * ⛔ WHY A KEYWORD OF THE AISLE IS NOT ENOUGH FOR THE FIRST TIER. "tủ lạnh" / "fridge" are keywords of
 * the Appliances aisle (“Điện máy”), which also holds every air conditioner, so an aircon from a
 * high-trust seller was STRONG on the aisle alone and its trust (0.40 of searchScore) outweighed a
 * fridge's title hit: measured on production 2026-10-03, the first household search opened on air
 * conditioners. Tiering keeps the owner's searchScore untouched INSIDE each tier; it only stops a row
 * that never names the word from outranking one that does.
 * ⛔ AND WHY THE AISLE'S OWN NAME IS (review, 2026-10-04). Without it, "điện thoại" / "phone" put a phone
 * case titled "Ốp lưng điện thoại" above every iPhone filed in Phones (“Điện thoại”), "laptop" a laptop
 * stand above the MacBooks in Laptops (“Laptop”), and "xe máy" / "motorbike" the rentals and helmets
 * above the motorbikes for sale in Motorbike (“Xe máy”) — rows whose titles say only "iPhone 15" or
 * "Honda Vision". The name of the aisle a seller chose is the row naming itself.
 */
export type MatchClass = 'title' | 'aside'

/**
 * How well a row answers the query, in [0, 1], and whether EVERY unit found evidence in the row's
 * own title, model, brand or category (`strong`). A synonym term counts SYNONYM_FACTOR of the typed
 * one, so "condo" still prefers a row that says "condo". Two or more units spelled out, in order, in
 * the title earn PHRASE_BONUS.
 */
export function scoreRow(row: RelevanceRow, query: ParsedQuery): { relevance: number; strong: boolean; matchClass: MatchClass } {
  const { units, phrase } = query
  if (!units.length) return { relevance: 0, strong: false, matchClass: 'aside' }
  const f = foldRow(row)
  let sum = 0
  let strong = true
  let named = true
  for (const u of units) {
    let best = 0
    let own = false
    u.terms.forEach((term, i) => {
      const e = termWeight(f, row, term)
      const w = e.w * (i < (u.typed ?? 1) ? 1 : REL.SYNONYM_FACTOR) // a typed word's singular scores as typed
      if (w > best) best = w
      if (e.own) own = true
    })
    if (!own) named = false
    if (best > 0) sum += best
    else {
      sum += REL.DESC_ONLY
      strong = false
    }
  }
  const bonus = units.length >= 2 && phrase && (f.title.includes(phrase) || f.titleVi.includes(phrase)) ? REL.PHRASE_BONUS : 0
  return { relevance: Math.min(1, sum / (REL.MAX_PER_UNIT * units.length) + bonus), strong, matchClass: named ? 'title' : 'aside' }
}

/**
 * MODEL QUALIFIERS — "iPhone 15 Pro" is not "iPhone 15 Pro Max" (agent search, measured 2026-12-10 with Netlify AXIS:
 * q=iPhone 15 Pro opened on eight "iPhone 15 Pro Max" listings, the 15 Pro itself from the 13th row). Every word of
 * the query is in both titles, so relevance cannot tell them apart; the title that carries a qualifier the query does
 * not — Max, Plus, Mini, Ultra, Lite, SE, or Pro when the query lacks it — names another model.
 * ⛔ ONLY RIGHT AFTER THE MODEL THE QUERY NAMES. A qualifier counts when it follows a query word that holds a digit
 * and is not a size ("15", "s24", "m2" — never "2pn" or "25m2") or another qualifier the query has ("iphone pro" → "Pro **Max**"), directly or through a run of
 * qualifiers ("15 **Pro Max**"). So a query that names no model ("iphone") demotes nothing, and "mini" in "Căn hộ mini"
 * or "Mini apartment, 2 bedrooms" is never read as a model of anything. "promax" (one word, as sellers often write it)
 * is both Pro and Max.
 * ⚠️ IT ORDERS, IT NEVER FILTERS: keyword-rank.ts puts such rows after the exact-model rows of their own tier.
 */
export const MODEL_QUALIFIERS: readonly string[] = ['max', 'plus', 'mini', 'ultra', 'pro', 'lite', 'se']
const QUALIFIER = new Set(MODEL_QUALIFIERS)
/**
 * A word with a digit that is a size, a capacity or a room count, not a model: 256gb, 5000mah, 65w, 25m2, 2pn, 3br. It
 * never anchors a qualifier — "Căn hộ 2PN mini" and "Phòng 25m2 mini" name no model (opus review, 2026-12-10).
 */
export const SPEC_WORD = /^\d+(?:[.,]\d+)?(?:gb|tb|mb|mah|wh|w|hz|inch|in|mm|cm|m2|kg|g|ml|cc|km|k|pn|br)$/
/**
 * The qualifiers one word carries. ⚠️ Read on the word AS WRITTEN, lowercased, not only folded: "sẽ" (Vietnamese "will",
 * as in "sẽ trống" — available from) folds to "se", and is not the qualifier SE.
 */
function qualifiersOf(written: string, folded: string): string[] {
  if (folded === 'promax') return ['pro', 'max']
  if (folded === 'se') return written === 'se' ? ['se'] : []
  return QUALIFIER.has(folded) ? [folded] : []
}
/** Each word of `s` as written (lowercased, NFC) and folded. */
const wordsOf = (s: string) =>
  s.normalize('NFC').toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean).map((w) => ({ w, k: fold(w) }))

/** The query's model anchors (its words with a digit that are not a size, and its qualifiers) and the qualifiers it names. */
export type ModelContext = { anchors: ReadonlySet<string>; qualifiers: ReadonlySet<string> }

/** From the query as typed (accents kept or not). */
export function modelContext(query: string): ModelContext {
  const words = wordsOf(query)
  const qualifiers = new Set(words.flatMap(({ w, k }) => qualifiersOf(w, k)))
  const anchors = new Set(words.filter(({ w, k }) => (/\d/.test(k) && !SPEC_WORD.test(k)) || qualifiersOf(w, k).length > 0).map(({ k }) => k))
  return { anchors, qualifiers }
}

/** The query's own words, as the ranker parsed them (each unit's words as typed). */
export function queryModelContext(query: ParsedQuery): ModelContext {
  const typed = query.typed.join(' ').trim()
  return modelContext(typed || query.units.map((u) => u.terms[0]).join(' '))
}

/** A title carries a model qualifier the query lacks, right after the model the query names (above). */
export function extraQualifier(title: string, ctx: ModelContext): boolean {
  if (!ctx.anchors.size || !title) return false
  let anchored = false
  for (const { w, k } of wordsOf(title)) {
    const qs = qualifiersOf(w, k)
    if (qs.length) {
      if (anchored && qs.some((q) => !ctx.qualifiers.has(q))) return true
      anchored = anchored || ctx.anchors.has(k)
    } else anchored = ctx.anchors.has(k)
  }
  return false
}

/** `extraQualifier` over a row's own titles: either language naming another model is enough. */
export function rowExtraQualifier(row: { title: string; titleVi?: string | null }, ctx: ModelContext): boolean {
  return extraQualifier(row.title || '', ctx) || extraQualifier(row.titleVi || '', ctx)
}
