// @vitest-environment jsdom
/**
 * ⛔ A /c PAGE'S SHOW MORE IS A LINK TO ITS NEXT PAGE (2026-12-10, src/lib/category-pages.ts; Netlify AXIS: an agent could not get
 * past a category's first 24 listings — "Show more" was a button with no href). With `serverScope.paging` the control is an
 * `<a href="…?page=N+1">` an agent or a crawler follows; a plain click is still taken over and loads in place, from where the
 * server-rendered page starts in the scope (page N's (N−1)×pageSize, not 0), and it is offered only while rows remain past it.
 * A sort or a search has no address: there it stays the button. Without `paging` (storefronts) nothing changed.
 */
import React from 'react'
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'
import { SellerListings } from './seller-listings'

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn(), prefetch: vi.fn() }) }))
// The pinned strip's scroll hook (seller-listings.pinned.test.tsx has its own cases).
vi.mock('@/hooks/use-hide-on-scroll', () => ({ useHideOnScroll: () => false }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en }),
  Tr: ({ text }: { text: string }) => <>{text}</>,
}))
vi.mock('./listing-card', () => ({
  ListingCard: ({ listing }: { listing: SerializedListingCard }) => <article data-testid="card" data-id={listing.id}>{listing.title}</article>,
}))

const card = (id: string): SerializedListingCard =>
  ({ id, title: id, titleVi: null, price: 1, location: 'HCMC', district: 'District 2', postedAt: '2026-12-01T00:00:00.000Z', contactCount: 0 } as unknown as SerializedListingCard)
const rows = (from: number, n: number) => Array.from({ length: n }, (_, i) => card(`r${from + i}`))

function stubFetch() {
  const urls: URL[] = []
  vi.stubGlobal('fetch', vi.fn(async (u: string) => {
    const url = new URL(u, 'https://eno.vn')
    urls.push(url)
    const offset = Number(url.searchParams.get('offset'))
    return { ok: true, json: async () => ({ listings: rows(offset, 24), total: 554 }) } as unknown as Response
  }))
  return urls
}

const renderPage = (page: number, listings = rows((page - 1) * 24, 24), total = 554) =>
  render(
    <SellerListings
      listings={listings}
      sortable
      pinStrip
      serverScope={{ params: { category: 'rentals', district: 'd2' }, total, pageSize: 24, paging: { page, base: '/c/rentals/d2' } }}
    />,
  )

afterEach(() => { cleanup(); vi.unstubAllGlobals() })
beforeEach(() => { vi.stubGlobal('fetch', vi.fn()) })

describe('SellerListings with `paging` — Show more is the next page', () => {
  it('page 1: Show more is a link to ?page=2 (no button), and nothing is fetched to render it', () => {
    renderPage(1)
    const more = screen.getByRole('link', { name: 'Show more' })
    expect(more.getAttribute('href')).toBe('/c/rentals/d2?page=2')
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull()
    expect(fetch).not.toHaveBeenCalled()
  })

  it('a click is taken over: it loads in place from the next offset, and the link then names the page after', async () => {
    const urls = stubFetch()
    renderPage(1)
    await userEvent.click(screen.getByRole('link', { name: 'Show more' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(48))
    expect(urls[0].searchParams.get('offset')).toBe('24')
    expect(urls[0].searchParams.get('district')).toBe('d2')
    expect(screen.getByRole('link', { name: 'Show more' }).getAttribute('href')).toBe('/c/rentals/d2?page=3')
  })

  it('⛔ page 2 continues from its own offset (48), not from 24: the scope\'s rows 49–72 come next', async () => {
    const urls = stubFetch()
    renderPage(2)
    expect(screen.getByRole('link', { name: 'Show more' }).getAttribute('href')).toBe('/c/rentals/d2?page=3')
    await userEvent.click(screen.getByRole('link', { name: 'Show more' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(48))
    expect(urls[0].searchParams.get('offset')).toBe('48')
    expect(screen.getAllByTestId('card').map((c) => c.dataset.id).slice(23, 26)).toEqual(['r47', 'r48', 'r49'])
  })

  it('the last page offers no Show more, though it shows fewer rows than the scope holds', () => {
    // 554 = 23 full pages + 2: page 24 holds rows 553–554.
    renderPage(24, rows(552, 2))
    expect(screen.queryByRole('link', { name: 'Show more' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Show more' })).toBeNull()
  })

  it('a repeat dropped in place still names the page after (rounded up), and past the last page the proxy renders it is the button', async () => {
    // Page 2's fetch hands back one row page 1 already shows: 47 on screen, the next page is still 3.
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, json: async () => ({ listings: [card('r0'), ...rows(25, 23)], total: 554 }) }) as unknown as Response))
    renderPage(1)
    await userEvent.click(screen.getByRole('link', { name: 'Show more' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(47))
    expect(screen.getByRole('link', { name: 'Show more' }).getAttribute('href')).toBe('/c/rentals/d2?page=3')
    cleanup()
    // Page 500 of a scope that holds more: no ?page=501 (the proxy's 404); the button still loads in place.
    renderPage(500, rows(11_976, 24), 20_000)
    expect(screen.queryByRole('link', { name: 'Show more' })).toBeNull()
    expect(screen.getByRole('button', { name: 'Show more' })).toBeTruthy()
  })

  it('a modified click (new tab) is left to the browser: no fetch, no preventDefault', () => {
    renderPage(1)
    const more = screen.getByRole('link', { name: 'Show more' })
    const ev = new MouseEvent('click', { bubbles: true, cancelable: true, ctrlKey: true })
    fireEvent(more, ev)
    expect(ev.defaultPrevented).toBe(false)
    expect(fetch).not.toHaveBeenCalled()
  })

  it('after a sort it is the button again (a sorted list has no address), paging that sort from its own 0', async () => {
    const urls = stubFetch()
    renderPage(2)
    await userEvent.click(screen.getByRole('tab', { name: 'Newest' }))
    await waitFor(() => expect(screen.getByRole('button', { name: 'Show more' })).toBeTruthy())
    expect(screen.queryByRole('link', { name: 'Show more' })).toBeNull()
    expect(urls[0].searchParams.get('offset')).toBe('0')
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(urls).toHaveLength(2))
    expect(urls[1].searchParams.get('offset')).toBe('24')
  })

  it('without `paging` (a storefront) it is the button it always was', () => {
    render(<SellerListings listings={rows(0, 24)} sortable serverScope={{ params: { seller: 's1' }, total: 100, pageSize: 24 }} />)
    expect(screen.getByRole('button', { name: 'Show more' })).toBeTruthy()
    expect(screen.queryByRole('link', { name: 'Show more' })).toBeNull()
  })
})
