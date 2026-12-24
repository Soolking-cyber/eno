import { describe, expect, it } from 'vitest'
import { trackingLink } from './accesstrade-crawl-feed'
import { GUIDE_TICKETS, KLOOK_CAMPAIGN_ID, guideTicket } from './guide-tickets'
import { guideEntry } from './guides/registry'
import { buyPath, buyPlaceOf, withSubIds } from './shop-buy-link'

describe('the counted shop link', () => {
  it('names the listing and the place, never anything else', () => {
    expect(buyPath('cmabc1234567', 'price')).toBe('/api/buy/cmabc1234567?from=price')
    expect(buyPlaceOf('evil')).toBe('listing')
    expect(buyPlaceOf(null)).toBe('listing')
  })
  it('keeps the product page and adds AccessTrade’s two sub-ids', () => {
    const u = new URL(withSubIds(trackingLink('6259155740535091857', 'https://cellphones.com.vn/a.html?x=1&y=2'), 'cmabc1234567', 'guide'))
    expect(u.host).toBe('go.isclix.com')
    expect(u.searchParams.get('url')).toBe('https://cellphones.com.vn/a.html?x=1&y=2')
    expect([...u.searchParams.keys()].sort()).toEqual(['sub1', 'sub2', 'url'])
  })
})

describe('guide tickets', () => {
  it('point at Klook activity pages and at guides that exist', () => {
    for (const t of GUIDE_TICKETS) {
      expect(t.page).toMatch(/^https:\/\/www\.klook\.com\/activity\/\d+-/)
      expect(trackingLink(KLOOK_CAMPAIGN_ID, t.page)).toContain('go.isclix.com')
      for (const g of t.guides) expect(guideEntry(g)).toBeTruthy()
    }
    expect(guideTicket('some-other-guide')).toBeNull()
  })
})
