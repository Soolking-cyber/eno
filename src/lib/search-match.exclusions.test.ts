import { describe, expect, it } from 'vitest'
import { EXCLUDE_MAX, exclusionPredicate, splitExclusions, wordStart } from './search-match'

/**
 * A leading `-word` excludes (Netlify AXIS, 2026-12-10): "iPhone 15 Pro 128GB used -Max" answered no listing, because
 * `-max` was a token every row had to contain.
 */
describe('splitExclusions', () => {
  it('takes every leading-dash word out of the text, folded', () => {
    expect(splitExclusions('iPhone 15 Pro 128GB used -Max')).toEqual({ rest: 'iPhone 15 Pro 128GB used', excluded: ['max'] })
    expect(splitExclusions('tủ lạnh -Cũ -SHARP')).toEqual({ rest: 'tủ lạnh', excluded: ['cu', 'sharp'] })
  })

  it('a dash inside a word is text, and a query without an exclusion comes back untouched', () => {
    expect(splitExclusions('t-shirt wi-fi router')).toEqual({ rest: 't-shirt wi-fi router', excluded: [] })
    expect(splitExclusions('  honda   vision ')).toEqual({ rest: '  honda   vision ', excluded: [] })
  })

  it('a dash with no usable word after it is dropped, never searched for; duplicates once; at most EXCLUDE_MAX', () => {
    expect(splitExclusions('sofa -x - --')).toEqual({ rest: 'sofa -', excluded: [] })
    expect(splitExclusions('sofa -red -Red --red')).toEqual({ rest: 'sofa', excluded: ['red'] })
    const many = splitExclusions('phone ' + ['-aa', '-bb', '-cc', '-dd', '-ee', '-ff', '-gg'].join(' '))
    expect(many.rest).toBe('phone')
    expect(many.excluded).toHaveLength(EXCLUDE_MAX)
  })

  it('a dash before a bare number or percentage is a discount, not an exclusion (opus review, 2026-12-10)', () => {
    expect(splitExclusions('giảm -50% sofa')).toEqual({ rest: 'giảm -50% sofa', excluded: [] })
    expect(splitExclusions('iphone -128gb')).toEqual({ rest: 'iphone', excluded: ['128gb'] })
  })

  it('a query that is only exclusions leaves no text', () => {
    expect(splitExclusions('-max')).toEqual({ rest: '', excluded: ['max'] })
  })
})

describe('exclusionPredicate', () => {
  it('NOT each word at a word start of searchText — the positive search\'s own reading of "holds the word"', () => {
    expect(exclusionPredicate(['max', 'plus'])).toEqual({ AND: [{ NOT: wordStart('max') }, { NOT: wordStart('plus') }] })
    expect(exclusionPredicate([])).toBeNull()
  })
})
