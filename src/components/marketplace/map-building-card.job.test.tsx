/** @vitest-environment jsdom */
import { cleanup, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { CurrencyProvider } from '@/context/currency-context'
import { LanguageProvider } from '@/context/language-context'
import { installFakeIntersectionObserver } from '@/test/fake-intersection-observer'
import type { BuildingPin } from '@/lib/types'
import { MapBuildingCard } from './map-building-card'

beforeEach(() => { installFakeIntersectionObserver(); vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} }); vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} })) })
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

/** ⛔ A PLACE ON THE MAP HOLDS JOBS TOO (26 Dec 2026): one whose posting states no pay is not a free item. */
describe('a tapped place', () => {
  it('never calls a job without a stated pay "Free"', async () => {
    const job = { id: 'j', title: 'English teacher', titleVi: null, price: 0, currency: '₫', priceUnit: 'VND', listingType: 'job', isPartnerBooking: true, images: [], location: 'Hà Nội', postedAt: '2026-12-01T00:00:00Z', sellerId: 's' }
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ listings: [job] }) })))
    const place = { key: 'at:x', name: '', hero: null, lat: 21, lng: 105.8, district: null, count: 20, minPrice: null, maxPrice: null, glyph: 'other' } as unknown as BuildingPin
    const { container } = render(<LanguageProvider><CurrencyProvider><MapBuildingCard building={place} unitsUrl="/x" approx width={320} onOpenListing={() => {}} /></CurrencyProvider></LanguageProvider>)
    await waitFor(() => expect(screen.getByText('English teacher')).toBeTruthy())
    expect(container.textContent).not.toContain('Free')
    expect(container.textContent).toContain('Hanoi')
  })
})
