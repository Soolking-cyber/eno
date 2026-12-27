import { describe, expect, it } from 'vitest'
import { VI_PILOT_MARKETPLACE, type ViPilot } from './lang-pinned'
import { hasListingViTwin, listingAlternates, MIN_VI_DESCRIPTION_CHARS } from './listing-langs'

const VI = 'Máy đã qua sử dụng, được kiểm tra kỹ trước khi giao. '.repeat(6)
const row = { titleVi: 'iPhone 13 cũ', description: 'Used iPhone 13, fully tested before delivery.', descriptionVi: VI }

describe('which listings have a Vietnamese address of their own', () => {
  it('a Vietnamese title and a full Vietnamese description', () => {
    expect(hasListingViTwin(row)).toBe(true)
  })
  it('⛔ never one without them, one line of it, the main text over again, or words that are not Vietnamese', () => {
    expect(hasListingViTwin({ ...row, titleVi: null })).toBe(false)
    expect(hasListingViTwin({ ...row, titleVi: ' ' })).toBe(false)
    expect(hasListingViTwin({ ...row, descriptionVi: null })).toBe(false)
    expect(hasListingViTwin({ ...row, descriptionVi: 'ộ'.repeat(MIN_VI_DESCRIPTION_CHARS - 1) })).toBe(false)
    expect(hasListingViTwin({ ...row, descriptionVi: 'ộ'.repeat(MIN_VI_DESCRIPTION_CHARS) })).toBe(true)
    expect(hasListingViTwin({ ...row, description: `${VI}\n` })).toBe(false)
    expect(hasListingViTwin({ ...row, description: 'Máy cũ, đã kiểm tra kỹ, bảo hành sáu tháng.' })).toBe(false)
    expect(hasListingViTwin({ ...row, descriptionVi: 'Fully tested before delivery. '.repeat(10) })).toBe(false)
  })
  it('a listing written in Vietnamese: `/vi` in its own words once the plain page has an English translation, and only if long enough', () => {
    const local = { titleVi: null, description: VI, descriptionVi: null }
    expect(hasListingViTwin(local, ['en', 'ko'])).toBe(true)
    expect(hasListingViTwin(local, ['ko'])).toBe(false)
    // The boxes swapped: `/vi` would print the English one.
    expect(hasListingViTwin({ ...local, descriptionVi: 'Fully tested before delivery. '.repeat(10) }, ['en'])).toBe(false)
    expect(hasListingViTwin({ ...local, description: 'Máy cũ, đã kiểm tra kỹ, bảo hành sáu tháng.' }, ['en'])).toBe(false)
  })
  it('an English main text that names Vietnamese places is still English', () => {
    expect(hasListingViTwin({ ...row, description: 'Pick it up at the shop in An Khánh, Thảo Điền, old District 2, any day before nine in the evening.' })).toBe(true)
  })
})

describe('the alternate set', () => {
  /** Japanese live and not open to Google: the switch still decides (every folder is open since 2026-12-27). */
  const PART: ViPilot = { ...VI_PILOT_MARKETPLACE, indexedFolders: ['ru', 'ko'] }
  const at = (p: string) => `https://eno.vn${p}/listings/cmx1`
  it('English, Vietnamese, and each language it is saved in that Google may index — in one order, x-default last', () => {
    expect(listingAlternates('cmx1', row, ['ko', 'ru', 'ja'], 'https://eno.vn', PART)).toEqual({ en: at(''), 'vi-VN': at('/vi'), ru: at('/ru'), ko: at('/ko'), 'x-default': at('') })
    expect(listingAlternates('cmx1', { ...row, descriptionVi: null }, ['ru'], 'https://eno.vn', VI_PILOT_MARKETPLACE)).toEqual({ en: at(''), ru: at('/ru'), 'x-default': at('') })
  })
  it('a listing written in Vietnamese is called English only once it is saved in English; until then its plain page is the Vietnamese one', () => {
    const both = listingAlternates('cmx1', { titleVi: null, description: VI, descriptionVi: null }, ['en', 'ko'], 'https://eno.vn', VI_PILOT_MARKETPLACE)
    expect(both).toEqual({ en: at(''), 'vi-VN': at('/vi'), ko: at('/ko'), 'x-default': at('') })
    const local = { titleVi: null, description: 'Xe còn mới, chính chủ, máy êm, giấy tờ đầy đủ. Bán gấp vì chuyển nhà, giá thương lượng.', descriptionVi: null }
    expect(listingAlternates('cmx1', local, ['ko'], 'https://eno.vn', VI_PILOT_MARKETPLACE)).toEqual({ 'vi-VN': at(''), ko: at('/ko'), 'x-default': at('') })
    expect(listingAlternates('cmx1', local, [], 'https://eno.vn', VI_PILOT_MARKETPLACE)).toBeNull()
  })
  it('null with English alone, with only a language Google may not index, and on an edition without them', () => {
    const plain = { ...row, descriptionVi: null }
    expect(listingAlternates('cmx1', plain, [], 'https://eno.vn', VI_PILOT_MARKETPLACE)).toBeNull()
    expect(listingAlternates('cmx1', plain, ['ja'], 'https://eno.vn', PART)).toBeNull()
    expect(listingAlternates('cmx1', plain, ['ja'], 'https://eno.vn', VI_PILOT_MARKETPLACE)).toEqual({ en: at(''), ja: at('/ja'), 'x-default': at('') })
    expect(listingAlternates('cmx1', row, ['ru'], 'https://eno.vn', { live: [], retired: [] })).toBeNull()
  })
})
