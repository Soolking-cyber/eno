import { createElement as h } from 'react'
import { describe, expect, it } from 'vitest'
import { AD_FIRST_CHARS, AD_GAP_CHARS, adPlaces, readingLength } from './ad-spacing'

describe('adPlaces (owner 2027-01-01: "why ads are not placed nicely why 1 after another")', () => {
  it('⛔ short sections never bring two ads close: the text between two counts, not the sections', () => {
    // The page of the screenshot: three short paragraphs, then "Keep reading".
    expect(adPlaces([320, 330, 400], 4)).toEqual([1])
    expect(adPlaces([320, 330, 400, 1500], 4, true)).toEqual([1, 3])
  })
  it('at every shape: AD_GAP_CHARS between two, two sections before the first, never after the last, never more than max', () => {
    for (const len of [50, 300, 700, 1600, 4000]) for (let n = 3; n <= 30; n++) for (const max of [2, 4, 6]) {
      const at = adPlaces(Array<number>(n).fill(len), max)
      expect(at.length).toBeLessThanOrEqual(max)
      if (at.length) { expect(at[0]).toBeGreaterThanOrEqual(1); expect((at[0] + 1) * len).toBeGreaterThanOrEqual(AD_FIRST_CHARS); expect(at[at.length - 1]).toBeLessThan(n - 1) }
      at.slice(1).forEach((a, k) => expect((a - at[k]) * len, `${len}×${n}`).toBeGreaterThanOrEqual(AD_GAP_CHARS))
    }
  })
  it('long sections: one after each, up to the most', () => {
    expect(adPlaces(Array<number>(10).fill(2000), 6)).toEqual([1, 2, 3, 4, 5, 6])
  })
  it('two sections: one after the second; fewer: none', () => {
    expect(adPlaces([900, 900], 6)).toEqual([1])
    expect(adPlaces([900], 6)).toEqual([])
    expect(adPlaces([], 6)).toEqual([])
  })
})

describe('readingLength', () => {
  const Box = (_: { title: string; rows: string[][]; className?: string; children?: React.ReactNode }) => null
  it('the words of elements and of what is handed to components, never classes or addresses', () => {
    expect(readingLength('abcde')).toBe(5)
    expect(readingLength(h('p', { className: 'text-base leading-relaxed' }, 'ab', h('a', { href: '/very/long address' }, 'cd')))).toBe(4)
    expect(readingLength(h(Box, { title: 'two words', rows: [['ab', 'cd'], ['ef']], className: 'mt-4 grid' }, 'xyz'))).toBe(9 + 6 + 3)
  })
  it('two-language copy counts once, and an East Asian character as two', () => {
    expect(readingLength(h('p', null, h(Box as never, { c: { en: 'hello there', vi: 'xin chào' } })))).toBe(11)
    expect(readingLength(h(Box as never, { en: 'hello there', vi: 'xin chào bạn' }))).toBe(11)
    expect(readingLength('越南租房')).toBe(8)
  })
  it('nothing, and nothing endless', () => {
    for (const x of [null, undefined, true, false, () => 1]) expect(readingLength(x)).toBe(0)
  })
})
