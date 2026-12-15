import { describe, expect, it } from 'vitest'
import { feedExcluded, goodsFeedExcluded } from './product-feed'

/** A11: the villa to let that four product feeds sold as a used sofa. */
describe('a home for rent filed under goods', () => {
  const title = 'FOR RENT: MINI VILLA HOUSE WITH THAI-STYLE ROOF, DISTRICT 7'
  it('stays out of every goods feed, by either title', () => {
    expect(goodsFeedExcluded(title)).toBe('home_for_rent')
    expect(goodsFeedExcluded('Mini villa', 'CHO THUÊ NHÀ BIỆT THỰ MINI')).toBe('home_for_rent')
  })
  it('is not refused by the rule the rentals feed reads, and goods still go out', () => {
    expect(feedExcluded(title)).toBeNull()
    expect(goodsFeedExcluded('Sofa 3 seats, beige', null)).toBeNull()
  })
})
