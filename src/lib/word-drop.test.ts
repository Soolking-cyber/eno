import { describe, expect, it } from 'vitest'
import { droppableWords, wordDropCandidates, WORD_DROP_MAX_TRIES } from './word-drop'

/**
 * The zero-result word drop (2026-12-11): a search that still finds nothing after the spelling retry is answered for fewer of
 * its words — never by dropping a word that chooses the scope, rarest word first, and never down to a number or a syllable.
 */
const plan = (q: string, counts: Record<string, number>) => {
  const { words, droppable } = droppableWords(q)
  return wordDropCandidates(words, droppable, words.map((w) => counts[w] ?? 0))
}

describe('droppableWords', () => {
  it('keeps intent words, condition words and exclusions', () => {
    expect(droppableWords('womens clothes for sale').droppable).toEqual([true, true, false, false])
    expect(droppableWords('used sora lounge -spa').droppable).toEqual([false, true, true, false])
  })
})

describe('wordDropCandidates', () => {
  it('drops every word that matches nothing alone, at once', () => {
    expect(plan('womens clothes', { clothes: 1 })).toEqual(['clothes'])
  })

  it('then the rarest remaining word', () => {
    expect(plan('sora skin lounge', { sora: 1, skin: 17, lounge: 3 })).toEqual(['skin lounge', 'skin'])
  })

  it('keeps the scope words in every shorter query, so "Search instead" and later pages keep the scope', () => {
    expect(plan('womens clothes for sale', { clothes: 1 })).toEqual(['clothes for sale'])
  })

  it('never offers a query without a 4-letter word ("iphone 15" → never "15", "red car zzzz" → never "red car")', () => {
    expect(plan('iphone 15', { iphone: 0, '15': 900 })).toEqual([])
    expect(plan('red car zzzz', { red: 40, car: 295 })).toEqual([])
  })

  it('stays off for Vietnamese: a syllable is not a word ("máy giặt sấy" never ends as "máy")', () => {
    expect(droppableWords('máy giặt sấy').droppable).toEqual([false, false, false])
    expect(plan('máy giặt sấy', { máy: 9000, giặt: 1600 })).toEqual([])
    // …but a Vietnamese SCOPE word beside English words does not turn it off: it is never dropped anyway
    expect(droppableWords('womens clothes cũ').droppable).toEqual([true, true, false])
  })

  it('stays off for unaccented Vietnamese, by its shape ("ban lam viec go": one word of four letters in four)', () => {
    expect(droppableWords('ban lam viec go').droppable.some(Boolean)).toBe(false)
    expect(droppableWords('sora skin lounge').droppable).toEqual([true, true, true])
  })

  it('stays off past WORD_DROP_MAX_WORDS droppable words (no count fan-out from a pasted paragraph)', () => {
    expect(droppableWords('aaaa bbbb cccc dddd eeee').droppable.some(Boolean)).toBe(false)
    expect(droppableWords('aaaa bbbb cccc dddd for rent').droppable.filter(Boolean)).toHaveLength(4)
  })

  it('needs two droppable words, and tries at most WORD_DROP_MAX_TRIES', () => {
    expect(plan('japandi', {})).toEqual([])
    expect(plan('japandi for rent', {})).toEqual([])
    expect(plan('aaaa bbbb cccc dddd', { aaaa: 1, bbbb: 2, cccc: 3, dddd: 4 }).length).toBeLessThanOrEqual(WORD_DROP_MAX_TRIES)
  })

  it('offers nothing when no word matches anything alone', () => {
    expect(plan('qqqq wwww', {})).toEqual([])
  })
})
