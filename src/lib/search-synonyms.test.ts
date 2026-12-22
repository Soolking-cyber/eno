import { describe, expect, it } from 'vitest'
import { cityWordMask, conditionWordMask, intentWordMask, singularsOf, splitConditionWords, splitIntentWords, unitsFor } from './search-synonyms'
import { searchUnits } from './search-match'
import { fold } from './fold'

/**
 * field-03 (UX program 2): "second hand furniture" — our own SEO hub's slug — found 2 unrelated rows,
 * because `second` and `hand` had to appear in the text. Condition words leave the text and filter
 * nothing (feed-query.ts); alone they are the goods browse. ⛔ Only the ACCENTED "cũ": fold() makes "củ"
 * (Củ Chi) the same.
 */
describe('splitConditionWords', () => {
  it.each([
    ['second hand furniture', 'furniture'],
    ['Second-Hand furniture', 'furniture'],
    ['secondhand sofa', 'sofa'],
    ['used chairs for sale near me', 'chairs for sale near me'],
    ['pre-owned macbook', 'macbook'],
    ['pre owned macbook', 'macbook'],
    ['preowned macbook', 'macbook'],
    ['iphone 13 pro max cũ', 'iphone 13 pro max'],
    ['ps5 pro cũ', 'ps5 pro'],
    ['tủ lạnh đã qua sử dụng', 'tủ lạnh'],
    ['đồ cũ giá rẻ', 'giá rẻ'],
    ['IPHONE CŨ', 'IPHONE'],
    ['xe máy (cũ)', 'xe máy'],
  ])('%s → "%s", used', (q, rest) => {
    expect(splitConditionWords(q)).toEqual({ rest, used: true })
  })

  it.each([['second hand'], ['đồ cũ'], ['used'], ['cũ'], ['đã qua sử dụng']])('"%s" alone leaves nothing — the used-goods browse', (q) => {
    expect(splitConditionWords(q)).toEqual({ rest: '', used: true })
  })

  it.each([
    ['nhà củ chi'], // Củ Chi, an HCMC district
    ['đất củ chi'],
    ['nha cu chi'], // unaccented: a bare `cu` is an ordinary word
    ['iphone 13 cu'],
    ['thanh lý tủ lạnh'], // the moving-sale shelf stays a matched word
    ['second floor apartment'], // "second" alone is not a condition word
    ['hand cream'],
    ['furniture'],
  ])('"%s" is left exactly as typed', (q) => {
    expect(splitConditionWords(q)).toEqual({ rest: q, used: false })
  })

  it('conditionWordMask marks the same words in place, for a caller that keeps the word order', () => {
    expect(conditionWordMask(['second', 'hand', 'sofaa'])).toEqual([true, true, false])
    expect(conditionWordMask(['tủ', 'lạnh', 'đã', 'qua', 'sử', 'dụng'])).toEqual([false, false, true, true, true, true])
    expect(conditionWordMask(['iphone', '(cũ)'])).toEqual([false, true])
    expect(conditionWordMask(['nhà', 'củ', 'chi'])).toEqual([false, false, false])
    expect(conditionWordMask(['iphone', 'cu'])).toEqual([false, false])
    expect(conditionWordMask(['second', 'floor'])).toEqual([false, false])
  })

  it('reads a decomposed (NFD) "cũ" as the same word', () => {
    expect(splitConditionWords('iphone cũ')).toEqual({ rest: 'iphone', used: true })
  })

  it('what is left searches exactly like the plain word: "second hand furniture" ≡ "furniture"', () => {
    const rest = splitConditionWords('second hand furniture').rest
    expect(searchUnits(fold(rest))).toEqual(searchUnits(fold('furniture')))
    // and "nhà củ chi" keeps its three units (the district words are the feed's district reader's)
    expect(unitsFor(fold(splitConditionWords('nhà củ chi').rest).split(' ')).map((u) => u.terms[0])).toEqual(['nha', 'cu', 'chi'])
  })
})

describe('English plurals find their singular (2026-12-11: "cars" 1 vs "car" 295, "houses for rent" 0)', () => {
  it.each([
    ['cars', ['car']],
    ['houses', ['house']], // not "hous" (opus)
    ['cases', ['case']], // not "cas" → Casio
    ['phones', ['phone']],
    ['watches', ['watch']],
    ['boxes', ['box']],
    ['glasses', ['glass']],
    ['movies', ['movie', 'movy']],
    ['batteries', ['batterie', 'battery']],
  ])('%s → %j', (t, singulars) => {
    expect(singularsOf(t)).toEqual(singulars)
  })

  it.each([['plus'], ['asus'], ['tennis'], ['glass'], ['lens'], ['news'], ['series'], ['bus'], ['tv'], ['iphone'], ['xe'], ['14s'], ['nhà']])(
    '"%s" is not read as a plural', (t) => {
      expect(singularsOf(t)).toEqual([])
    })

  it('a plural outside every group is one unit: the word as typed, then its singular, both counted as typed', () => {
    expect(unitsFor(['cars'])).toEqual([{ terms: ['cars', 'car'], synonym: true, typed: 2 }])
    expect(unitsFor(['movies'])).toEqual([{ terms: ['movies', 'movie', 'movy'], synonym: true, typed: 3 }])
    expect(unitsFor(['iphone'])).toEqual([{ terms: ['iphone'], synonym: false }])
  })

  it('a plural whose singular is in a group takes the group — "motorbikes", "phones", "washing machines"', () => {
    expect(unitsFor(['motorbikes'])[0].terms).toEqual(expect.arrayContaining(['motorbikes', 'motorbike', 'xe may']))
    expect(unitsFor(['phones'])[0].terms).toEqual(expect.arrayContaining(['phones', 'phone', 'dien thoai']))
    expect(unitsFor(['phones'])[0].typed).toBe(2)
    expect(unitsFor(['phone'])[0].typed).toBeUndefined()
    const wm = unitsFor(['washing', 'machines'])
    expect(wm).toHaveLength(1)
    expect(wm[0].terms).toEqual(expect.arrayContaining(['washing machines', 'washing machine', 'may giat']))
  })

  it('the city spellings and the teacher words are groups ("danang" 0 vs "đà nẵng" 87)', () => {
    expect(unitsFor(['danang'])[0].terms).toContain('da nang')
    expect(unitsFor(['da', 'nang'])).toHaveLength(1)
    expect(unitsFor(['saigon'])[0].terms).toEqual(expect.arrayContaining(['sai gon', 'ho chi minh', 'hcm']))
    expect(unitsFor(['teaching'])[0].terms).toEqual(expect.arrayContaining(['teacher', 'giao vien']))
  })
})

describe('splitIntentWords — words that say what KIND of listing (2026-12-11: "house for rent" 1 vs "house" 457)', () => {
  it.each([
    ['house for rent', 'house', 'rent'],
    ['houses for rent', 'houses', 'rent'],
    ['house rental', 'house', 'rent'],
    ['cho thuê căn hộ quận 2', 'căn hộ quận 2', 'rent'],
    ['thuê xe máy', 'xe máy', 'rent'],
    ['cars for sale', 'cars', 'sell'],
    ['cần bán iphone', 'iphone', 'sell'],
    ['teaching jobs', 'teaching', 'job'],
    ['việc làm giáo viên', 'giáo viên', 'job'],
    ['rentals', '', 'rent'],
    ['jobs', '', 'job'],
  ])('"%s" → text "%s", type %s', (q, rest, type) => {
    expect(splitIntentWords(q)).toEqual({ rest, type, used: true })
  })

  it.each([
    ['nhân viên bán hàng'], // a sales JOB: bare "bán" is not an intent word (opus)
    ['bàn làm việc'], // a desk: "bàn" ≠ "bán", and "làm việc" ≠ "việc làm"
    ['rent or for sale'], // two kinds → nothing chosen, every word stays text
    ['parent'],
    ['moving sale'],
    ['iphone 15'],
  ])('"%s" is left exactly as typed', (q) => {
    expect(splitIntentWords(q)).toEqual({ rest: q, type: null, used: false })
  })

  it('intentWordMask marks the same words in place', () => {
    expect(intentWordMask(['house', 'for', 'rent'])).toEqual({ mask: [false, true, true], type: 'rent' })
    expect(intentWordMask(['rent', 'for', 'sale'])).toEqual({ mask: [false, false, false], type: null })
  })
})

/** 2026-12-22: a month of searches that found nothing (server logs). */
describe('filler, Russian and city names', () => {
  it.each([
    ['nha trang looking for apartment', 'nha trang apartment', null],
    ['Looking for apartment', 'apartment', null],
    ["I'm looking for a scooter", 'a scooter', null],
    ['looking for teaching jobs', 'teaching', 'job'],
    ['сниму нячанг', 'нячанг', 'rent'],
    ['ищу квартиру нячанг', 'квартиру нячанг', null],
    ['хочу снять нячанг', 'нячанг', 'rent'],
    ['Аренда квартиры', 'квартиры', 'rent'],
    ['сниму', '', 'rent'],
  ])('"%s" → "%s", %s', (q, rest, type) => {
    expect(splitIntentWords(q)).toEqual({ rest, type, used: true })
  })

  it.each([['looking for'], ['ищу'], ['everything you need'], ['want'], ['iphone 15'], ['rent or buy for sale']])('"%s" stays as typed', (q) => {
    expect(splitIntentWords(q)).toEqual({ rest: q, type: null, used: false })
  })

  it('a Russian word finds its group, and the group does not grow by it', () => {
    expect(searchUnits(fold('квартиру'))[0].terms).toEqual(['квартиру', 'apartment', 'can ho', 'chung cu', 'condo'])
    expect(searchUnits(fold('жильё'))[0].terms).toContain('apartment')
    expect(searchUnits(fold('стиральная машина'))).toHaveLength(1)
    expect(searchUnits('apartment')[0].terms.join()).not.toMatch(/[а-я]/)
  })

  it('a full stop after a word is not part of it', () => {
    expect(searchUnits('tv.')).toEqual(searchUnits('tv'))
    expect(searchUnits('find 1.5')).toEqual([{ terms: ['find'], synonym: false }, { terms: ['1.5'], synonym: false }])
  })

  it('cityWordMask marks a city written as one word, two, with marks or in Russian', () => {
    expect(cityWordMask(['apartment', 'Nha', 'Trang,'])).toEqual([false, true, true])
    expect(cityWordMask(['Đà', 'Nẵng', 'studio'])).toEqual([true, true, false])
    expect(cityWordMask(['danang', 'school'])).toEqual([true, false])
    expect(cityWordMask(['ho', 'chi', 'minh', 'sofa'])).toEqual([true, true, true, false])
    expect(cityWordMask(['квартира', 'дананг'])).toEqual([false, true])
    expect(cityWordMask(['nha', 'xe'])).toEqual([false, false])
    expect(cityWordMask(['kayak', 'Ho', 'Chi', 'Minh', 'City'])).toEqual([false, true, true, true, true])
  })
})

/** Opus, commit gate 2026-12-22: folded, everyday words are cities. */
describe('a city is told from its look-alikes by the marks', () => {
  const cities = (q: string) => searchUnits(fold(q), q).flatMap((u) => u.cities ?? [])
  it.each([['ghế đa năng'], ['căn hộ hai phòng ngủ'], ['can ho hai phong ngu'], ['cần thợ điện'], ['đá lát sân'], ['nhà trang trí'], ['nhà trang bị nội thất'], ['nhà trắng'], ['xe hơi an toàn'], ['phần thiết kế']])('"%s" names no city', (q) => {
    expect(cities(q)).toEqual([])
    expect(cityWordMask(q.split(' '))).not.toContain(true)
  })
  it.each([['căn hộ Đà Nẵng', 'Đà Nẵng'], ['can ho da nang', 'Đà Nẵng'], ['Đà nang', 'Đà Nẵng'], ['Nha Trang', 'Nha Trang'], ['homestay đà lạt', 'Đà Lạt'], ['дананг', 'Đà Nẵng'], ['TP Hồ Chí Minh', 'Hồ Chí Minh'], ['căn hộ Sài Gòn', 'Hồ Chí Minh'], ['Đà Nẳng', 'Đà Nẵng'], ['Đànẵng', 'Đà Nẵng']])('"%s" names %s', (q, city) => {
    expect(cities(q)).toContain(city)
  })
  it('"Sài Gòn" is kept by the word drop, and a curly apostrophe is an apostrophe', () => {
    expect(cityWordMask(['căn', 'hộ', 'Sài', 'Gòn'])).toEqual([false, false, true, true])
    expect(splitIntentWords('I’m looking for a scooter').rest).toBe('a scooter')
  })
  it('a look-alike keeps its own words', () => {
    expect(searchUnits(fold('máy đa năng'), 'máy đa năng').map((u) => u.terms)).toEqual([['may'], ['da nang']])
    expect(searchUnits(fold('căn hộ hai phòng ngủ')).slice(1).map((u) => u.terms)).toEqual([['hai'], ['phong'], ['ngu']])
  })
  it('the city’s full name is one unit: "city" and "TP" are not words a listing must hold', () => {
    for (const q of ['Ho Chi Minh City', 'TP Hồ Chí Minh', 'TP.HCM', 'Da Nang city', 'TP Hà Nội']) expect(searchUnits(fold(q), q)).toHaveLength(1)
  })
  it('"looking for sale" and "looking for rent" keep the type', () => {
    expect(splitIntentWords('looking for sale')).toEqual({ rest: '', type: 'sell', used: true })
    expect(splitIntentWords('looking for rent hanoi')).toEqual({ rest: 'hanoi', type: 'rent', used: true })
  })
})
