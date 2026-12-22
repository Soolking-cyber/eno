/**
 * THE TEXT PREDICATE OF A SEARCH — one builder for the feed (feed-query.ts), the typeahead
 * (api/search/suggest) and the trending chips (trending.ts), so a query means the same rows on every
 * surface: total, histogram, facet counts and the map's buildings all derive from the feed's
 * `andFilters`, which is built here.
 *
 * ⛔ SHORT TOKENS MATCH AT A WORD START, NOT ANYWHERE. Recall used to be a raw substring AND over the
 * folded tokens, and 2-3 character Vietnamese syllables live inside unrelated words: `may` in "maybe"
 * and "máy tính", `xe` in "flexes", `tu` in half the catalogue. Measured on production 2026-09-29:
 * "xe máy" 1,111 rows led by a sports bra and a MacBook, "tu lanh" 2,052 led by a jacket. The AI
 * concierge had already solved this with word-boundary matching (its comment: never revert it to a
 * plain contains); this is that rule, shared.
 * ⚠️ TYPED TOKENS OF 4+ CHARACTERS KEEP SUBSTRING MATCHING, so "phone" still finds "iphone" and
 * "smartphone", and "iphone" keeps its total. Only the short syllables were the noise. A SYNONYM the
 * reader did not type always matches at a word start (unitClause).
 *
 * ⚠️ PURE AND PRISMA-TYPED ONLY (a type import), so the relevance scorer and its tests read the same
 * units without a database.
 */
import type { Prisma } from '@/generated/prisma/client'
import { unitsFor, type SearchUnit } from './search-synonyms'
import { fold } from './fold'

/**
 * The characters that start a word inside the folded `searchText` blob. fold() keeps punctuation, so a
 * space alone is not enough: "scooter" lives in "e-scooter" and "(scooter)". This set reproduces a
 * `~ '(^|[^a-z0-9])tok'` regex across the live table (verified per token by the concierge, which owned
 * it first: pen 2→1, scooter 50→100, art 144→28). Prisma has no regex filter, hence the list.
 */
export const WORD_BOUNDARY = [' ', '-', '/', '(', ',', '.', '&'] as const

/**
 * `searchText` has `term` at a word start.
 * ⛔ THE PLAIN `contains term` LEADS, AND IT IS WHAT KEEPS A RARE SEARCH FAST. Every disjunct below
 * implies it, so the meaning is unchanged — but a row that does not hold the term at all (nearly every
 * row, for a rare term) now costs ONE LIKE instead of eight. That matters because a feed page is
 * `ORDER BY rankScore LIMIT n`: when few rows match, Postgres walks the whole sorted index testing
 * each row. Measured 2026-09-29 against the production data (dev server, fresh process each run):
 * "mũ bảo hiểm" (three terms, 24 LIKEs a row) took 4.4 s cold and 4.2 s warm; with this guard,
 * 0.26-0.35 s cold and 0.17-0.18 s warm. The old three-substring filter was ~0.4 s on eno.vn.
 */
export function wordStart(term: string): Prisma.ListingWhereInput {
  return {
    AND: [
      { searchText: { contains: term } },
      {
        OR: [
          { searchText: { startsWith: term } },
          ...WORD_BOUNDARY.map((b): Prisma.ListingWhereInput => ({ searchText: { contains: `${b}${term}` } })),
        ],
      },
    ],
  }
}

/** What may follow a whole word in `searchText` (its end needs no character: endsWith). */
export const WORD_END = [' ', '-', '/', ')', ',', '.', '&', ':', ';', '!', '?'] as const

/**
 * `searchText` has `term` as a WHOLE WORD: at a word start AND at a word end. The two anchors are checked independently
 * (Prisma has no regex), so a row with "bedroom" and "sofa bed" passes for "bed" — the right answer anyway; a row whose
 * only "bed" is inside "bedroom" does not.
 */
export function wholeWord(term: string): Prisma.ListingWhereInput {
  return {
    AND: [
      wordStart(term),
      { OR: [{ searchText: { endsWith: term } }, ...WORD_END.map((b): Prisma.ListingWhereInput => ({ searchText: { contains: `${term}${b}` } }))] },
    ],
  }
}

/** One term: a word start for a short token or a phrase, a substring for a single word of 4+ characters. */
function termClause(term: string): Prisma.ListingWhereInput {
  return term.length <= 3 || term.includes(' ') ? wordStart(term) : { searchText: { contains: term } }
}

/** A single typed token (no synonyms): the same rule, named for what the feed calls it. */
export function tokenClause(t: string): Prisma.ListingWhereInput {
  return termClause(t)
}

/**
 * One unit: its token, or ANY of its synonym terms. The typed term (`terms[0]`) follows the token rule above; its English
 * singulars (the unit's next `typed - 1` terms, search-synonyms.ts singularsOf) match as a WHOLE WORD; every OTHER term
 * matches at a word start only.
 * ⛔ A SINGULAR IS NEVER BROADER THAN THE PLURAL TYPED (opus, commit gate 2026-12-11): as a substring "parts" → "part" matched
 * every "apartment" and "tables" → "table" every "comfortable"; as a word start "beds" → "bed" matched every "2 bedroom" and
 * "cars" → "car" led with a Kia Carnival.
 * ⛔ A SYNONYM IS NOT A SUBSTRING. The 4+ character substring exception exists so what the reader
 * TYPED keeps its recall ("phone" → "iphone"). Applied to the synonyms too, it widened the query
 * through words the reader never typed: "smartphone" and "điện thoại" also matched "headphone",
 * "microphone" and "earphone" through the synonym "phone", and "tv" matched "sensitivity" through
 * "tivi" (review, 2026-09-29).
 * ⚠️ A word start is still a PREFIX: "condo" (a synonym of "apartment") also starts "condom".
 * Prisma has no regex filter to anchor the end of a word; the relevance ranker (text-relevance.ts)
 * scores such a row by its own title and aisle, so it sits in the tail, not the head.
 */
export function unitClause(u: SearchUnit): Prisma.ListingWhereInput {
  // ⛔ A CITY IS ALSO THE LISTING'S OWN CITY (2026-12-22): imported homes do not repeat it in their text, so "apartment da nang"
  // found 1 listing while 98 rentals stood in Đà Nẵng, and 57 of Hà Nội's 64 were out of reach the same way. The column holds
  // the marks, hence the spellings; never `location`, which holds streets named after cities (province-match.ts).
  const cities = (u.cities ?? []).map((c): Prisma.ListingWhereInput => ({ city: { contains: c } }))
  return u.terms.length > 1 || cities.length
    ? { OR: [...cities, ...u.terms.map((t, i) => (i === 0 ? termClause(t) : i < (u.typed ?? 1) ? wholeWord(t) : wordStart(t)))] }
    : tokenClause(u.terms[0])
}

/** A full stop or comma after a word is the keyboard's, not the word's ("tv." from a double space, 2026-12-22). */
export const withoutEndPunctuation = (t: string) => t.replace(/[.,!?;:]+$/, '')

/**
 * The units a folded query searches for: its ≥2-character tokens (the first six — the feed's
 * long-standing rule, so a pasted paragraph cannot build an unbounded query), grouped by synonyms. `typed` is the query before
 * fold(), which keeps the word count: with it a city is told from its look-alikes (search-synonyms.ts namesCity).
 */
export function searchUnits(textFolded: string, typed: string = textFolded): SearchUnit[] {
  const raw = typed.trim().split(/\s+/)
  const folded = textFolded.trim().split(/\s+/)
  const kept = folded.map((t, i) => ({ t: withoutEndPunctuation(t), raw: withoutEndPunctuation(raw.length === folded.length ? raw[i] : t) }))
    .filter((k) => k.t.length >= 2).slice(0, 6)
  return unitsFor(kept.map((k) => k.t), kept.map((k) => k.raw))
}

/**
 * The clauses a query ANDs together (one per unit). A query with no ≥2-character token keeps the old
 * whole-string substring, so a one-letter search still answers; an empty query has no clause.
 */
export function textClauses(textFolded: string, typed: string = textFolded): Prisma.ListingWhereInput[] {
  const units = searchUnits(textFolded, typed)
  if (units.length) return units.map(unitClause)
  return textFolded ? [{ searchText: { contains: textFolded } }] : []
}

/**
 * The feed's text filter: every unit (AND), or any unit for a `loose` caller (visual search's
 * `match=any`, so "blue pen" still surfaces "pen"). null when there is nothing to match.
 */
export function textPredicate(textFolded: string, opts: { loose?: boolean; typed?: string } = {}): Prisma.ListingWhereInput | null {
  const units = searchUnits(textFolded, opts.typed)
  if (!units.length) return textFolded ? { searchText: { contains: textFolded } } : null
  // Any-word matching reads a city from the text only: OR'd, the column would answer with the whole city.
  const clauses = units.map((u) => unitClause(opts.loose ? { ...u, cities: undefined } : u))
  return opts.loose ? { OR: clauses } : { AND: clauses }
}

/**
 * EXCLUSIONS — a word typed with a leading dash (`iphone 15 pro -max`) leaves the text and EXCLUDES every row that
 * holds it, as a search engine reads it (agent search, measured 2026-12-10 with Netlify AXIS: "iPhone 15 Pro 128GB used
 * -Max" answered no listing at all, because `-max` was a 4-character token every row had to CONTAIN).
 * ⚠️ THE SAME MATCH AS A TYPED SHORT TOKEN: AT A WORD START OF `searchText` (wordStart above). A word start is a
 * prefix, so `-max` drops "Pro Max" and also a row that says "maximum" — Prisma has no regex to anchor the end of a
 * word. `searchText` holds the description as well as the title, exactly what the positive words are matched against.
 * ⚠️ A DASH INSIDE A WORD IS TEXT ("t-shirt", "wi-fi"); only a token that STARTS with one is an exclusion. A dash token
 * with no usable word after it (`-`, `-x`) is dropped rather than searched for, and a dash before a bare number or
 * percentage ("-50%") stays text. At most EXCLUDE_MAX, the rest dropped.
 */
export const EXCLUDE_MAX = 5

/** The query without its `-word` tokens, and those words folded (deduplicated, ≥2 characters, at most EXCLUDE_MAX). */
export function splitExclusions(raw: string): { rest: string; excluded: string[] } {
  const keep: string[] = []
  const excluded: string[] = []
  let any = false
  for (const w of raw.trim().split(/\s+/).filter(Boolean)) {
    // A dash before a bare number or percentage ("-50%", "-30") is a discount or a minus, not an exclusion: text, as before.
    if (w.length > 1 && w.startsWith('-') && !/^-+[\d.,]+%?$/.test(w)) {
      any = true
      const t = fold(w.replace(/^-+/, '')).replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '')
      if (t.length >= 2 && excluded.length < EXCLUDE_MAX && !excluded.includes(t)) excluded.push(t)
    } else keep.push(w)
  }
  // Untouched when there is no exclusion, so every other query reaches the filters byte for byte as before.
  return { rest: any ? keep.join(' ') : raw, excluded }
}

/** Every excluded word OUT (none of them at a word start of `searchText`); null when there is none. */
export function exclusionPredicate(excluded: readonly string[]): Prisma.ListingWhereInput | null {
  return excluded.length ? { AND: excluded.map((t) => ({ NOT: wordStart(t) })) } : null
}
