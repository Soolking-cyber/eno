// @vitest-environment jsdom
/**
 * ⛔ A GOODS CATEGORY'S STRIP PICKS A SUBCATEGORY (owner, 2026-12-21, hub question 47; SellerListings `subcats`). From sm the
 * tablist is All + the subcategories where the four sort tabs were, and the order is the select after them; below sm the
 * subcategories are pressed chips after Filters. A pick is a scoped query in place from offset 0 (`subcategory` beside the
 * page's own params), Show more continues it as a button, and All (or pressing the chip again) returns to the page's rows.
 */
import React from 'react'
import { cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'
import { SellerListings } from './seller-listings'

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn(), prefetch: vi.fn() }) }))
vi.mock('@/hooks/use-hide-on-scroll', () => ({ useHideOnScroll: () => false }))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => ({ lang: 'en', tr: (en: string) => en }),
  Tr: ({ text }: { text: string }) => <>{text}</>,
}))
vi.mock('./listing-card', () => ({
  ListingCard: ({ listing }: { listing: SerializedListingCard }) => <article data-testid="card" data-id={listing.id}>{listing.title}</article>,
}))

const card = (id: string): SerializedListingCard =>
  ({ id, title: id, titleVi: null, price: 1, location: 'HCMC', district: 'District 1', postedAt: '2026-12-01T00:00:00.000Z', contactCount: 0 } as unknown as SerializedListingCard)
const rows = (prefix: string, from: number, n: number) => Array.from({ length: n }, (_, i) => card(`${prefix}${from + i}`))

const SUBCATS = [
  { slug: 'phones-tablets', name: 'Phones & tablets', nameVi: 'Điện thoại & máy tính bảng' },
  { slug: 'smartwatch', name: 'Smartwatches', nameVi: 'Đồng hồ thông minh' },
]

function stubFetch() {
  const urls: URL[] = []
  vi.stubGlobal('fetch', vi.fn(async (u: string) => {
    const url = new URL(u, 'https://eno.vn')
    urls.push(url)
    const offset = Number(url.searchParams.get('offset'))
    return { ok: true, json: async () => ({ listings: rows(url.searchParams.get('subcategory') ?? 'x', offset, 24), total: 60 }) } as unknown as Response
  }))
  return urls
}

const renderStrip = (subcats = SUBCATS) =>
  render(
    <SellerListings
      listings={rows('p', 0, 24)}
      sortable
      pinStrip
      look="goods"
      subcats={subcats}
      serverScope={{ params: { category: 'electronics' }, total: 3138, pageSize: 24, paging: { page: 1, base: '/c/electronics' } }}
    />,
  )

afterEach(() => { cleanup(); vi.unstubAllGlobals() })
beforeEach(() => { vi.stubGlobal('fetch', vi.fn()) })

describe('SellerListings `subcats`', () => {
  it('the tabs are All + the subcategories, not the sort orders; the order is a select', () => {
    renderStrip()
    const tabs = within(screen.getByRole('tablist')).getAllByRole('tab').map((t) => t.textContent)
    expect(tabs).toEqual(['All', 'Phones & tablets', 'Smartwatches'])
    expect(screen.queryByRole('tab', { name: 'Newest' })).toBeNull()
    // Two selects name the order: the phone's (sm:hidden) and the desktop's after the tabs (max-sm:hidden).
    expect(screen.getAllByText('Relevance').length).toBeGreaterThanOrEqual(2)
    expect(fetch).not.toHaveBeenCalled()
  })

  it('a tab is a query in place: subcategory beside the page params, from offset 0; Show more is then the button', async () => {
    const urls = stubFetch()
    renderStrip()
    await userEvent.click(screen.getByRole('tab', { name: 'Smartwatches' }))
    await waitFor(() => expect(screen.getAllByTestId('card')[0].dataset.id).toBe('smartwatch0'))
    expect(urls[0].searchParams.get('subcategory')).toBe('smartwatch')
    expect(urls[0].searchParams.get('category')).toBe('electronics')
    expect(urls[0].searchParams.get('offset')).toBe('0')
    expect(screen.queryByRole('link', { name: 'Show more' })).toBeNull()
    await userEvent.click(screen.getByRole('button', { name: 'Show more' }))
    await waitFor(() => expect(screen.getAllByTestId('card')).toHaveLength(48))
    expect(urls[1].searchParams.get('subcategory')).toBe('smartwatch')
    expect(urls[1].searchParams.get('offset')).toBe('24')
  })

  it('All returns to the page\'s own rows and its Show more link, with nothing fetched', async () => {
    stubFetch()
    renderStrip()
    await userEvent.click(screen.getByRole('tab', { name: 'Phones & tablets' }))
    await waitFor(() => expect(screen.getAllByTestId('card')[0].dataset.id).toBe('phones-tablets0'))
    const calls = vi.mocked(fetch).mock.calls.length
    await userEvent.click(screen.getByRole('tab', { name: 'All' }))
    await waitFor(() => expect(screen.getAllByTestId('card')[0].dataset.id).toBe('p0'))
    expect(vi.mocked(fetch).mock.calls.length).toBe(calls)
    expect(screen.getByRole('link', { name: 'Show more' }).getAttribute('href')).toBe('/c/electronics?page=2')
  })

  it('the phone chips toggle the same pick: pressed shows it, pressed again is All', async () => {
    const urls = stubFetch()
    renderStrip()
    const chip = screen.getByRole('button', { name: 'Phones & tablets', pressed: false })
    await userEvent.click(chip)
    await waitFor(() => expect(urls).toHaveLength(1))
    expect(urls[0].searchParams.get('subcategory')).toBe('phones-tablets')
    expect(screen.getByRole('button', { name: 'Phones & tablets', pressed: true })).toBeTruthy()
    await userEvent.click(screen.getByRole('button', { name: 'Phones & tablets', pressed: true }))
    await waitFor(() => expect(screen.getAllByTestId('card')[0].dataset.id).toBe('p0'))
  })

  it('each chip is its own box for its 44px tap area (`relative`): without it every chip\'s area spread over the row', () => {
    renderStrip()
    for (const name of ['Phones & tablets', 'Smartwatches']) {
      const cls = screen.getByRole('button', { name, pressed: false }).className.split(/\s+/)
      expect(cls).toEqual(expect.arrayContaining(['relative', 'tap-44', 'pill-rest']))
    }
  })

  it('under two subcategories: the sort tabs as before', () => {
    renderStrip(SUBCATS.slice(0, 1))
    expect(screen.getByRole('tab', { name: 'Newest' })).toBeTruthy()
    expect(screen.queryByRole('tab', { name: 'All' })).toBeNull()
  })
})
