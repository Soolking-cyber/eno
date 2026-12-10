import { describe, expect, it } from 'vitest'
import { listingEndsAt, type ListingEndFacts } from './listing-end'

const job: ListingEndFacts = {
  listingType: 'job', attributes: { applyBy: '2026-12-31' }, imported: false, status: 'active',
  sellerHasOwner: true, sellerIsBusiness: true, sellerOfficialPartner: false,
}

describe('listingEndsAt — a JobPosting job\'s apply-by day, nothing else', () => {
  it('ends at the close of the apply-by day in Vietnam, the instant validThrough names', () => {
    expect(listingEndsAt(job)).toBe('2026-12-31T16:59:59.000Z')
    expect(listingEndsAt({ ...job, sellerIsBusiness: false, sellerOfficialPartner: true })).toBe('2026-12-31T16:59:59.000Z')
    expect(listingEndsAt({ ...job, sellerHasOwner: false, sellerIsBusiness: false })).toBe('2026-12-31T16:59:59.000Z')
  })
  it('no end without the JobPosting (a person\'s job, an imported one, one not live) or without a real day', () => {
    expect(listingEndsAt({ ...job, sellerIsBusiness: false })).toBeNull()
    expect(listingEndsAt({ ...job, imported: true })).toBeNull()
    expect(listingEndsAt({ ...job, status: 'sold' })).toBeNull()
    expect(listingEndsAt({ ...job, attributes: {} })).toBeNull()
    expect(listingEndsAt({ ...job, attributes: null })).toBeNull()
    expect(listingEndsAt({ ...job, attributes: { applyBy: '2026-02-31' } })).toBeNull()
    expect(listingEndsAt({ ...job, attributes: { applyBy: 20261231 } })).toBeNull()
  })
  it('no other listing type gets one — a rental\'s end moves when its source re-posts it', () => {
    for (const listingType of ['rent', 'sell', 'wanted', 'service', null]) expect(listingEndsAt({ ...job, listingType })).toBeNull()
  })
})
