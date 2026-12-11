/**
 * THE ZERO-RESULT WORD DROP — which words a search that found nothing may lose, and in what order (search, 2026-12-11).
 *
 * Measured on production that day: "womens clothes", "motorcycle mechanics" and "sora skin lounge" each found 0 listings,
 * because every word had to be in one listing's text. The feed route (api/listings/route.ts) now answers such a search, after
 * the spelling retry, with the listings for FEWER of its words, and says which through the existing correction line
 * (`correctedQuery`: "Showing results for … · Search instead for …").
 * ⛔ NEVER A WORD THAT CHOOSES THE SCOPE: intent words ("for rent", "jobs"), condition words ("used", "cũ") and `-exclusions`
 * stay in every shorter query, so the line, "Search instead" and every later page keep the same scope (opus, plan review).
 * ⛔ THE RAREST WORD GOES FIRST — a word that alone matches nothing can never be in a result, and dropping by position took
 * the head noun ("iphone 15" → "15", opus). The route counts each droppable word alone, under the same filters; this module
 * only orders and guards.
 * ⛔ AND NO SHORTER QUERY WITHOUT A WORD OF FOUR LETTERS OR MORE ("15", "xe", "car"): short words match at a word start all
 * over the catalogue, so such a line would read "Showing results for 15".
 * ⛔ ENGLISH-SHAPED QUERIES ONLY (opus, commit gate): Vietnamese is written in syllables, so a whitespace word is a syllable,
 * not a word — "máy giặt sấy" would end as "Showing results for máy". A droppable word with a Vietnamese mark turns the drop
 * off for the whole query (the scope words, "cho thuê", "cũ", never count: they are never dropped).
 * ⛔ AT MOST WORD_DROP_MAX_WORDS DROPPABLE WORDS (opus, commit gate): each is one count, and a pasted paragraph with
 * `spell=1` must not fan out into dozens of them. More words: no drop, the literal zero. Unaccented Vietnamese is caught by
 * its shape: fewer than half its words have four letters (droppableWords).
 * Pure: no db.
 */
import { conditionWordMask, intentWordMask } from './search-synonyms'

/** At most this many shorter queries are tried, each a full feed build. */
export const WORD_DROP_MAX_TRIES = 2
/** At most this many droppable words, each counted once; the feed's text search reads only the first six words anyway. */
export const WORD_DROP_MAX_WORDS = 4

/** The words of a raw query, and which of them the drop may remove — none, when the drop does not apply to the query. */
export function droppableWords(raw: string): { words: string[]; droppable: boolean[] } {
  const words = raw.normalize('NFC').trim().split(/\s+/).filter(Boolean)
  const condition = conditionWordMask(words)
  const intent = intentWordMask(words).mask
  const droppable = words.map((w, i) => !condition[i] && !intent[i] && !w.startsWith('-'))
  const candidates = words.filter((_, i) => droppable[i])
  const letters = (w: string) => w.replace(/[^\p{L}]/gu, '')
  const vietnamese = candidates.some((w) => /[^\x00-\x7F]/.test(letters(w)))
  // Vietnamese typed WITHOUT marks ("ban lam viec go") is syllables too: most of its words are under four letters, where
  // an English query that finds nothing ("womens clothes", "sora skin lounge") is mostly longer words.
  const syllables = candidates.filter((w) => letters(w).length >= 4).length * 2 < candidates.length
  if (vietnamese || syllables || candidates.length > WORD_DROP_MAX_WORDS) return { words, droppable: words.map(() => false) }
  return { words, droppable }
}

/** A shorter query is worth serving only if a word it keeps is a real word: four letters or more, not a number. */
function hasRealWord(words: readonly string[]): boolean {
  return words.some((w) => (w.match(/\p{L}/gu)?.length ?? 0) >= 4)
}

/**
 * The shorter queries to try, in order. `counts[i]` is how many listings word i matches alone (only droppable words are read).
 * Every word that matches nothing alone goes at once; then, while queries remain to try, the rarest remaining droppable word.
 * Needs two droppable words or more; [] when there is nothing honest to offer.
 */
export function wordDropCandidates(words: readonly string[], droppable: readonly boolean[], counts: readonly number[]): string[] {
  const idx = words.map((_, i) => i).filter((i) => droppable[i])
  if (idx.length < 2) return []
  let keep = new Set(idx.filter((i) => counts[i] > 0))
  const out: string[] = []
  const emit = () => {
    const kept = idx.filter((i) => keep.has(i))
    if (!kept.length || !hasRealWord(kept.map((i) => words[i]))) return
    const q = words.filter((_, i) => !droppable[i] || keep.has(i)).join(' ')
    if (q !== words.join(' ') && !out.includes(q)) out.push(q)
  }
  if (keep.size < idx.length) emit()
  while (out.length < WORD_DROP_MAX_TRIES && keep.size >= 2) {
    const rarest = [...keep].sort((a, b) => counts[a] - counts[b] || b - a)[0]
    keep = new Set([...keep].filter((i) => i !== rarest))
    emit()
  }
  return out.slice(0, WORD_DROP_MAX_TRIES)
}
