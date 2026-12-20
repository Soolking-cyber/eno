// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { css } from './css-transform'

describe('css() — the transform as the DOM writes it back', () => {
  it('gives the same text for the same position, however it was spelled', () => {
    expect(css('translate(20px, 0px)')).toBe(css('translate(20px)'))
    expect(css('translate(21px, 0px)')).not.toBe(css('translate(20px)'))
    expect(css('')).toBe('')
  })
  it('throws on a value the DOM refuses, instead of returning the empty text a still element has', () => {
    expect(() => css('translate(abc)')).toThrow(/refused/)
    expect(() => css('slide(20px)')).toThrow(/refused/)
  })
})
