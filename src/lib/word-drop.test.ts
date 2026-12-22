import { describe, expect, it } from 'vitest'
import { droppableWords, isDevice, modelQuery, wordDropCandidates, WORD_DROP_MAX_TRIES } from './word-drop'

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

/** Twenty long model searches, written down before the rule (2026-12-14): the right model, or nothing at all. */
describe('modelQuery — the device model a search names', () => {
  it.each([
    ['galaxy s26 ultra cobalt violet', 'galaxy s26 ultra'],
    ['samsung galaxy s26 ultra 512gb titanium grey', 'galaxy s26 ultra'],
    ['s25 ultra cũ giá bao nhiêu', 's25 ultra cũ'],
    ['iphone 13 giá bao nhiêu', 'iphone 13'],
    ['iphone 16e cũ giá bao nhiêu', 'iphone 16e cũ'],
    ['iphone 15 pro max natural titanium 256gb', 'iphone 15 pro max'],
    ['iphone 17 pro cosmic orange second hand', 'iphone 17 pro second hand'],
    ['iphone 14 plus màu tím', 'iphone 14 plus'],
    ['macbook air m2 midnight blue 16gb', 'macbook air m2'],
    ['xiaomi 14t pro màu đen 512gb', 'xiaomi 14t pro'],
    ['redmi note 13 xanh 8gb', 'redmi note 13'],
    ['apple watch series 9 45mm midnight', 'apple watch series 9'],
    ['ipad pro m4 13 inch space black', 'ipad pro m4'],
  ])('%s → %s', (q, want) => { expect(modelQuery(q)?.q).toBe(want) })

  it.each([
    'galaxy s26 ultra glitter case', 'ốp lưng iphone 15 pro max trong suốt', 'iphone 13 screen replacement black', 'sạc iphone 15 pro max 20w',
    'bao da galaxy s25 ultra', 'honda vision 2022 red', 'iphone 13',
    'giá đỡ iphone 15 pro max', 'bàn phím ipad pro m4 13 inch', 'cường lực iphone 15 pro max', 'tai nghe iphone 15 zin', 'giá treo macbook air m2',
    'camera sau iphone 13 pro max', 'sleeve macbook air m2 grey', 'túi chống sốc macbook air m2', 'iphone 13 5.000.000đ', 'iphone 13 màu đen trả góp',
    'iphone 13 dưới 5 triệu màu đen', 'iphone 13 black under 5 million', 'iphone 15 pro max đà nẵng', 'iphone 13 5tr',
  ])('%s → nothing: an accessory, a part, no model, or nothing to drop', (q) => { expect(modelQuery(q)).toBeNull() })

  it.each([
    ['iphone 13 cũ giá bao nhiêu', 'iphone 13 cũ'], ['iphone 15 cũ màu đen', 'iphone 15 cũ'], ['redmi note 13 cũ xanh 8gb', 'redmi note 13 cũ'],
  ])('%s: "cũ" is "used", never a price', (q, kept) => { expect(modelQuery(q)?.q).toBe(kept) })

  it('isDevice: the title says the model in one run — a Note 15 with a 13MP camera is no Note 13', () => {
    expect(modelQuery('s25 ultra cũ giá bao nhiêu')).toEqual({ q: 's25 ultra cũ', device: 's25 ultra' })
    expect(isDevice('s25 ultra', { title: 'Samsung Galaxy S25 Ultra 5G 12GB 256GB' })).toBe(true)
    expect(isDevice('redmi note 13', { title: 'Xiaomi Redmi Note 15 Pro 12GB/256GB 13MP', titleVi: null })).toBe(false)
    expect(isDevice('redmi note 13', undefined)).toBe(false)
    expect(isDevice('iphone 16', { title: 'iPhone 16e 128GB' })).toBe(false)
    expect(isDevice('iphone 16', { title: 'Case for iPhone 16', titleVi: 'Ốp lưng iPhone 16' })).toBe(false)
    expect(isDevice('iphone 15 pro max', { title: 'iPhone 15 Pro Max Silicone Case' })).toBe(false)
    expect(isDevice('iphone 15 pro max', { title: 'iPhone 15 Pro Max', titleVi: 'Ốp lưng iPhone 15 Pro Max' })).toBe(false)
    expect(isDevice('iphone 15 pro max', { title: 'iPhone 15 Pro Max 256GB, with case', titleVi: 'iPhone 15 Pro Max 256GB kèm ốp, pin 100%' })).toBe(true)
    expect(isDevice('macbook air m5', { title: 'MacBook Air M5 13 inch 16GB/512GB - 70W fast charger' })).toBe(true)
    expect(isDevice('iphone 16', { title: 'Used iPhone16 128GB, with box and charger' })).toBe(true)
    expect(isDevice('ipad pro m4', { title: 'iPad Pro (M4) 13-inch Wifi 512GB' })).toBe(true)
    expect(isDevice('macbook air m2', { title: 'MacBook Air 13-inch M2 8GB 256GB' })).toBe(true)
  })
})

describe('a city is never dropped (2026-12-22)', () => {
  it('"nha trang looking for apartment" has one droppable word left, so nothing is dropped', () => {
    const { droppable } = droppableWords('nha trang looking for apartment')
    expect(droppable).toEqual([false, false, false, false, true])
    expect(wordDropCandidates(['nha', 'trang', 'looking', 'for', 'apartment'], droppable, [0, 0, 0, 0, 1700])).toEqual([])
  })
  it('"danang area school" keeps danang in every shorter query', () => {
    const words = ['danang', 'area', 'school']
    const out = wordDropCandidates(words, droppableWords(words.join(' ')).droppable, [0, 1100, 900])
    expect(out).toEqual(['danang area'])
  })
})
