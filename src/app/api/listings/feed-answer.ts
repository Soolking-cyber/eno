import 'server-only'
import { countForQuery } from './feed-query'
import { buildFeedPayload } from './feed-payload'
import { correctQuery } from '@/lib/spell-correct'
import { fold } from '@/lib/fold'
import { inferDistrictFromQuery } from '@/lib/district-query'
import { droppableWords, isDevice, modelQuery, wordDropCandidates } from '@/lib/word-drop'

/**
 * THE WHOLE ANSWER TO ONE FEED REQUEST: the builder's payload, then — for a search that found nothing — its likely spelling, then fewer
 * of its words. `GET /api/listings` (route.ts) sends it, and a filtered link rendered on the server reads it too
 * (src/lib/browse-document.ts), so the first page is one answer however it is asked for.
 * ⚠️ MOVED HERE FROM route.ts UNCHANGED (2026-12-15): a route file exports only its handlers, so a second caller could not import it.
 */
export async function answerFeed(searchParams: URLSearchParams, { noAi = false }: { noAi?: boolean } = {}) {
  let payload = await buildFeedPayload(searchParams, { noAi, ads: true })
  /**
   * ⛔ A SEARCH THAT FINDS NOTHING IS ANSWERED FOR ITS LIKELY SPELLING — "iphnoe" found 0 while "iphone"
   * found 3,439 (production, 2026-09-29). Vertex was the typo-tolerant path and it is off in
   * production; src/lib/spell-correct.ts is the stand-in. ONLY on zero results (a query that finds
   * anything is never second-guessed), and never for a query that names a district (district-query.ts
   * owns those words, and "quan" must not be "corrected" into a product). The corrected set is served
   * only if it finds something, and the feed's `correctedQuery` says so — null on every other feed
   * response. Load-more pages repeat it deterministically; the zero they re-check is the memoized count.
   * ⛔ THE HISTOGRAM (`histogram=1`) IS NEVER CORRECTED HERE — the client asks it for the word the
   * feed answered (`correctedQuery`). Its zero is not the feed's zero: it drops priceMin/priceMax
   * (price-histogram.ts) and never takes the semantic path, so deciding from it let the slider
   * describe a different word than the grid (review, 2026-09-29: feed literal at 73 on the semantic
   * path, histogram "corrected" to 3,433). One decision, the feed's.
   * ⛔ OPT-IN: ONLY A REQUEST THAT SENDS `spell=1` IS CORRECTED. Another word's results are only honest
   * beside "Showing results for … · Search instead for …", and a client that cannot draw that line —
   * today's explorer, until its banner lands (W2), and any bundle cached from before it — must get
   * the literal zero rather than a silent swap (review, 2026-09-29). A client that draws the line
   * sends `spell=1` with the feed, and drops it for "Search instead for …".
   */
  let correctedQuery: string | null = null
  const rawQ = searchParams.get('q')?.trim()
  if (!payload.histogram && payload.body.total === 0 && rawQ && searchParams.get('spell') === '1' && !inferDistrictFromQuery(rawQ)) {
    const fixed = await correctQuery(rawQ)
    if (fixed && fixed !== fold(rawQ)) {
      const corrected = new URLSearchParams(searchParams)
      corrected.set('q', fixed)
      const retry = await buildFeedPayload(corrected, { noAi, ads: true })
      if (retry.body.total > 0) {
        payload = retry
        correctedQuery = fixed
      }
    }
  }
  /**
   * ⛔ AND A SEARCH STILL AT ZERO IS ANSWERED FOR FEWER OF ITS WORDS (src/lib/word-drop.ts, 2026-12-11): "womens clothes",
   * "motorcycle mechanics" and "sora skin lounge" found nothing because one listing had to hold every word. The same opt-in and
   * the same line as the spelling: `correctedQuery` is the shorter query, so "Showing results for … · Search instead for …"
   * says which words were used, and "Search instead" (no `spell=1`) gets the literal zero. Never for a query that names a
   * district (the spelling's guard, same reason), and never by dropping a word that chooses the scope (word-drop.ts).
   * ⚠️ COST, ONLY ON A ZERO: one memoized count per droppable word (≤ WORD_DROP_MAX_WORDS, 4) and at most WORD_DROP_MAX_TRIES feed builds. Load-more
   * pages repeat it deterministically, like the spelling.
   * ⚠️ A FAILED COUNT OR BUILD KEEPS THE ZERO: the net must never turn an answered search into a 500.
   */
  if (!payload.histogram && payload.body.total === 0 && !correctedQuery && rawQ && searchParams.get('spell') === '1' && !inferDistrictFromQuery(rawQ)) {
    try {
      /** The listings for a shorter query, if it finds any — and it becomes the answer. */
      const answerFor = async (shorter: string, device?: string): Promise<boolean> => {
        // ⛔ Nor a shorter query that NOW names a district ("sofa binh xyzw thanh" → "sofa binh thanh", opus commit gate): the guard
        // above read only the words as typed, and this line must never serve a district scope nobody asked for.
        if (inferDistrictFromQuery(shorter)) return false
        const p = new URLSearchParams(searchParams)
        p.set('q', shorter)
        const retry = await buildFeedPayload(p, { noAi, ads: true })
        if (retry.body.total === 0) return false
        // A device's words all match a listing that is not that device (a 13MP camera on a Redmi Note 15): then it is no answer.
        // ⚠️ READ FROM THE FIRST PAGE IN THE DEFAULT ORDER, WHATEVER PAGE, SIZE OR ORDER IS ASKED: a load-more and a tap on "Price: low
        // to high" repeat one decision (the three cheapest matches are cases — opus commit gate).
        if (device) {
          let first = retry
          if (Number(p.get('offset')) > 0 || (p.get('sort') ?? 'newest') !== 'newest' || p.get('limit') !== '12') {
            const top = new URLSearchParams(p)
            top.set('offset', '0')
            top.set('limit', '12')
            top.set('sort', 'newest')
            top.set('facets', '0')
            first = await buildFeedPayload(top, { noAi, ads: true })
          }
          if (!(first.body.listings as { title?: string | null; titleVi?: string | null }[]).some((l) => isDevice(device, l))) return false
        }
        payload = retry
        correctedQuery = shorter
        return true
      }
      // The device model the words name, first: any length, either language, one feed build and no counts (word-drop.ts modelQuery).
      const byModel = modelQuery(rawQ)
      const { words, droppable } = droppableWords(rawQ)
      // ⛔ A NAMED MODEL HAS ONE CHANCE: refused there, dropping words one by one would only serve the same wrong phones unchecked.
      if (byModel) await answerFor(byModel.q, byModel.device)
      else if (droppable.filter(Boolean).length >= 2) {
        const counts = await Promise.all(words.map((w, i) => (droppable[i] ? countForQuery(searchParams, words.filter((_, j) => !droppable[j] || j === i).join(' ')) : Promise.resolve(0))))
        for (const shorter of wordDropCandidates(words, droppable, counts)) {
          if (await answerFor(shorter)) break
        }
      }
    } catch (e) {
      console.error('[listings] word drop', e)
    }
  }
  // The feed says whether it was corrected; the histogram's wire shape stays exactly the price panel's.
  const body = payload.histogram ? payload.body : { ...payload.body, correctedQuery }
  return { body, cacheControl: payload.cacheControl, histogram: !!payload.histogram }
}
