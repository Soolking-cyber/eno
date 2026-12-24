import { describe, expect, it } from 'vitest'
import { trackingLink } from './accesstrade-crawl-feed'
import { GETYOURGUIDE_CAMPAIGN_ID, GUIDE_TICKETS, KLOOK_CAMPAIGN_ID, guideTicket } from './guide-tickets'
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
  it('point at the seller’s own activity page under its own campaign, and at guides that exist', () => {
    for (const t of GUIDE_TICKETS) {
      const klook = t.campaignId === KLOOK_CAMPAIGN_ID
      if (!klook) expect(t.campaignId).toBe(GETYOURGUIDE_CAMPAIGN_ID)
      expect(t.page).toMatch(klook ? /^https:\/\/www\.klook\.com\/activity\/\d+-/ : /^https:\/\/www\.getyourguide\.com\/[a-z-]+-l\d+\/[a-z0-9-]+-t\d+\/$/)
      expect(trackingLink(t.campaignId, t.page)).toContain(`/${t.campaignId}?`)
      expect(t.en).toContain(klook ? 'Klook' : 'GetYourGuide')
      for (const g of t.guides) expect(guideEntry(g)).toBeTruthy()
    }
    // One ticket per guide: the first match wins, so a guide named twice would hide the second.
    const all = GUIDE_TICKETS.flatMap((t) => t.guides)
    expect(new Set(all).size).toBe(all.length)
    expect(guideTicket('some-other-guide')).toBeNull()
  })
})
