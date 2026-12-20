import { describe, expect, it } from 'vitest'
import { LISTING_CARD_SELECT, serializeListingCard } from './serialize'

/**
 * ⛔ THE WIDE RENTAL CARD'S FACTS LINE (owner-approved 2026-12-20, hub question 43 — src/lib/home-facts.ts): the card payload
 * carries a home's STORED facts — the bedroom and bathroom counts from its attributes, the area from the `areaM2` column — so the
 * line is in the server's HTML with the card, never fetched or measured in the browser. Only on a place rental priced in đồng,
 * only with two facts at least, and never the attributes themselves: no other card's payload grows.
 */
const row = (patch: Record<string, unknown>) => serializeListingCard({
  sellerId: 'cm-member-seller', id: 'r1', title: 'For rent: apartment in District 2', titleVi: null, price: 25_000_000, priceUnit: 'VND/month',
  currency: 'VND', negotiable: true, location: 'An Khanh', district: 'District 2', city: 'Hồ Chí Minh', previousPrice: null, priceDropAt: null,
  urgentUntil: null, lat: null, lng: null, images: '[]', video: null, brandSlug: null, model: null, condition: null,
  marketPosition: null, verified: true, postedAt: new Date(), createdAt: new Date(), savedCount: 0, contactCount: 0,
  affiliateUrl: null, listingType: 'rent', subcategorySlug: 'apartment-rental', areaM2: 70,
  attributes: JSON.stringify({ bedrooms: '2', bathrooms: '2', furnishing: 'premium', aptType: 'duplex' }),
  category: { id: 'c', name: 'Rentals', nameVi: 'Cho thuê', slug: 'rentals', icon: 'Home', color: 'emerald' },
  seller: { trustScore: 80, officialPartner: false, ownerId: 'u1' },
  ...patch,
} as Parameters<typeof serializeListingCard>[0])

describe('serializeListingCard — homeFacts', () => {
  it('selects the area column for the projection (the attributes were selected already)', () => {
    expect(LISTING_CARD_SELECT.areaM2).toBe(true)
    expect(LISTING_CARD_SELECT.attributes).toBe(true)
  })

  it('projects the stored bedrooms, bathrooms and area — and nothing else of the attributes', () => {
    const card = row({})
    expect(card.homeFacts).toEqual({ beds: '2', baths: '2', area: 70 })
    expect(card).not.toHaveProperty('attributes')
    expect(card).not.toHaveProperty('areaM2')
    expect(JSON.stringify(card)).not.toContain('premium')
    expect(JSON.stringify(card)).not.toContain('duplex')
  })

  it('a studio is beds "0"; the facet\'s top bucket "6+"; a missing fact is left out', () => {
    expect(row({ attributes: JSON.stringify({ bedrooms: '0', bathrooms: '1' }), areaM2: 35 }).homeFacts).toEqual({ beds: '0', baths: '1', area: 35 })
    expect(row({ attributes: JSON.stringify({ bedrooms: '6', bathrooms: '6' }), areaM2: null }).homeFacts).toEqual({ beds: '6+', baths: '6+' })
    expect(row({ attributes: JSON.stringify({ bedrooms: '1' }), areaM2: 20 }).homeFacts).toEqual({ beds: '1', area: 20 })
    expect(row({ attributes: null, areaM2: 20 }).homeFacts).toBeUndefined()
  })

  it('FEWER THAN TWO FACTS: no key at all — the card keeps its title', () => {
    for (const patch of [
      { attributes: JSON.stringify({ bedrooms: '2' }), areaM2: null },
      { attributes: JSON.stringify({ bathrooms: '2' }), areaM2: 0 },
      { attributes: null, areaM2: 70 },
      { attributes: '{not json', areaM2: null },
      { attributes: JSON.stringify({ bedrooms: 'two', bathrooms: '0' }), areaM2: 70 },
    ]) expect(row(patch), JSON.stringify(patch)).not.toHaveProperty('homeFacts')
  })

  it('only a place rental priced in đồng (rental-facts.ts rentalFactsApply): never a wanted ad, vehicle hire, another currency or category', () => {
    expect(row({ currency: '₫' }).homeFacts).toEqual({ beds: '2', baths: '2', area: 70 })
    // A whole home only (rental-facts.ts WHOLE_HOME_SUBCATS): no subcategory or a room ad keeps its title unless it is a studio.
    expect(row({ subcategorySlug: null })).not.toHaveProperty('homeFacts')
    expect(row({ subcategorySlug: 'room-rental' })).not.toHaveProperty('homeFacts')
    for (const patch of [
      { listingType: 'wanted' },
      { subcategorySlug: 'motorbike-rental' },
      { currency: 'USD' },
      { category: { id: 'p', name: 'Property', nameVi: 'Bất động sản', slug: 'property', icon: 'Building', color: 'sky' }, subcategorySlug: 'apartment', listingType: 'sell' },
    ]) expect(row(patch), JSON.stringify(patch)).not.toHaveProperty('homeFacts')
  })

  it('a hand-built row without the area column still serializes (the area is simply not known)', () => {
    expect(row({ areaM2: undefined }).homeFacts).toEqual({ beds: '2', baths: '2' })
  })
})
