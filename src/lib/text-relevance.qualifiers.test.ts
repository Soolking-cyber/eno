import { describe, expect, it } from 'vitest'
import { extraQualifier, modelContext, parseSearchQuery, queryModelContext, rowExtraQualifier } from './text-relevance'

/**
 * Model qualifiers (Netlify AXIS, 2026-12-10: q=iPhone 15 Pro opened on eight "iPhone 15 Pro Max" listings). A title
 * that carries a qualifier the query lacks, right after the model the query names, names another model.
 */
const extra = (title: string, q: string) => extraQualifier(title, modelContext(q))

describe('extraQualifier', () => {
  it('"iphone 15 pro": Pro Max is another model, the 15 Pro (in any wording) is not', () => {
    expect(extra('iPhone 15 Pro Max 256GB Used', 'iphone 15 pro')).toBe(true)
    expect(extra('Mobile phone Apple iPhone 15 Pro Max 256GB Natural Titanium_MU793VN/A', 'iPhone 15 Pro')).toBe(true)
    expect(extra('iPhone 15 Pro 256GB - Used, with scratches and dents.', 'iphone 15 pro')).toBe(false)
    expect(extra('Mobile Phone Apple iPhone 15 Pro 128GB Natural Titanium', 'iphone 15 pro')).toBe(false)
    expect(extra('iPhone 15 Pro Max', 'iphone 15 pro max')).toBe(false)
  })

  it('"iphone 15": Pro, Plus and Pro Max all name other models; "Promax" in one word too', () => {
    for (const t of ['iPhone 15 Pro 128GB', 'iPhone 15 Plus 256GB', 'iPhone 15 Pro Max', 'iPhone 15 Promax 256GB', 'iPhone 15 (Plus)']) expect(extra(t, 'iphone 15'), t).toBe(true)
    expect(extra('iPhone 15 128GB Black', 'iphone 15')).toBe(false)
    expect(extra('iPhone 15 Promax', 'iphone 15 promax')).toBe(false)
  })

  it('every qualifier: Max, Plus, Mini, Ultra, Pro, Lite, SE', () => {
    expect(extra('Samsung Galaxy S24 Ultra 512GB', 'galaxy s24')).toBe(true)
    expect(extra('iPad mini 6', 'ipad 6')).toBe(false) // before the model number, not after it
    expect(extra('iPhone 13 mini', 'iphone 13')).toBe(true)
    expect(extra('Redmi Note 13 Pro+', 'redmi note 13')).toBe(true)
    expect(extra('Huawei P30 Lite', 'huawei p30')).toBe(true)
    expect(extra('iPhone 2022 SE', 'iphone 2022')).toBe(true)
    expect(extra('MacBook Air M2 Pro chip', 'macbook air m2')).toBe(true)
    // A qualifier the query names anchors the next one: "iphone pro" → Pro Max is another model.
    expect(extra('iPhone 14 Pro Max', 'iphone pro')).toBe(true)
  })

  it('a query that names no model demotes nothing; "mini" in a home is never a model', () => {
    expect(extra('iPhone 15 Pro Max', 'iphone')).toBe(false)
    expect(extra('iPhone SE 2022', 'iphone')).toBe(false)
    expect(extra('Căn hộ mini 2PN Bình Thạnh', 'căn hộ 2pn')).toBe(false)
    expect(extra('Mini apartment, 2 bedrooms, District 2', '2 bedroom apartment')).toBe(false)
  })

  it('a size or a room count is not a model, and "sẽ" is not SE (opus review, 2026-12-10)', () => {
    expect(extra('Căn hộ 2PN mini, Bình Thạnh', 'căn hộ 2pn')).toBe(false)
    expect(extra('Phòng 25m2 mini, Quận 3', 'phòng 25m2')).toBe(false)
    expect(extra('iPhone 15 Pro 256GB Max', 'iphone 256gb')).toBe(false)
    expect(extra('Căn hộ 2 phòng ngủ sẽ trống từ tháng 1', 'căn hộ 2 phòng ngủ')).toBe(false)
    expect(extra('iPhone 2022 sẽ về hàng', 'iphone 2022')).toBe(false)
    expect(extra('iPhone 2022 se 64GB', 'iphone 2022')).toBe(true) // written "se" right after the model is still SE
  })

  it('a row is read in both its titles, and the ranker\'s parsed query gives the same context', () => {
    const ctx = queryModelContext(parseSearchQuery('iPhone 15 Pro'))
    expect(rowExtraQualifier({ title: 'Điện thoại cũ', titleVi: 'iPhone 15 Pro Max cũ' }, ctx)).toBe(true)
    expect(rowExtraQualifier({ title: 'iPhone 15 Pro 128GB', titleVi: null }, ctx)).toBe(false)
  })
})
