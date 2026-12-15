// @vitest-environment jsdom
/**
 * A FILTERED LINK RENDERED WITH ITS OWN ANSWER (A03/P08, 2026-12-15 — src/lib/browse-document.ts, `serverFeed`): the HTML holds the
 * link's results, hydration agrees with it, and the page asks for nothing it already has.
 */
import React from 'react'
import { act, cleanup, configure, screen, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderToString } from 'react-dom/server'
import { hydrateRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'
import { installFakeIntersectionObserver } from '@/test/fake-intersection-observer'
import { PhoneHintProvider } from '@/hooks/phone-hint'

configure({ asyncUtilTimeout: 5_000 })
vi.setConfig({ testTimeout: 30_000 })

const h = vi.hoisted(() => ({
  router: { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} },
  language: { lang: 'en', t: (k: string) => k, tr: (en: string) => en, setLang: () => {} },
  auth: { user: null, profile: null, loading: false, openSignIn: () => {} },
}))
vi.mock('next/navigation', () => ({ useRouter: () => h.router, usePathname: () => '/', useSearchParams: () => new URLSearchParams(window.location.search) }))
vi.mock('next/dynamic', () => ({ default: () => () => null }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => h.language, useTr: (s: string) => s, Tr: ({ text }: { text?: string | null }) => <>{text}</> }))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/lib/analytics', () => ({ trackSearch: () => {} }))
vi.mock('./listing-card', () => ({ ListingCard: ({ listing }: { listing: SerializedListingCard }) => <a data-testid="card" data-id={listing.id} href={`/listings/${listing.id}`}>{listing.title}</a> }))
vi.mock('./capture-card', () => ({ CaptureCard: () => null }))
vi.mock('./brand-rail', () => ({ BrandRail: () => <div data-testid="brand-rail" /> }))
vi.mock('./category-rail', () => ({ CategoryRail: () => <div data-testid="category-rail" /> }))
vi.mock('./for-you-rail', () => ({ ForYouRail: () => null }))
vi.mock('./recently-viewed-rail', () => ({ RecentlyViewedRail: () => null }))
vi.mock('./business-rail', () => ({ BusinessRail: () => null }))
vi.mock('./trending-searches', () => ({ TrendingSearches: () => null }))
vi.mock('./ai-concierge', () => ({ AISearchButton: () => null }))

import { ListingsExplorer, __resetExplorerCommittedForTests } from './listings-explorer'

const row = (id: string): SerializedListingCard =>
  ({ id, title: `Listing ${id}`, titleVi: null, price: 1_000_000, location: 'Ho Chi Minh City', district: 'District 1', postedAt: '2026-09-01T00:00:00.000Z', contactCount: 0, category: { slug: 'electronics', name: 'Electronics' } }) as unknown as SerializedListingCard

const requests: URL[] = []
let phone = false
beforeEach(() => {
  __resetExplorerCommittedForTests()
  requests.length = 0
  phone = false
  installFakeIntersectionObserver()
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: /min-width: (40rem|768px)/.test(q) ? !phone : /max-width: 639/.test(q) ? phone : false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false }))
  window.scrollTo = (() => {}) as typeof window.scrollTo
  vi.stubGlobal('fetch', vi.fn(async (u: string) => {
    const url = new URL(u, 'https://eno.vn')
    requests.push(url)
    const offset = Number(url.searchParams.get('offset') ?? 0)
    return { ok: true, status: 200, json: async () => ({ listings: Array.from({ length: 12 }, (_, i) => row(`api${offset + i}`)), total: 30, offset, limit: 12, subcategoryCounts: {}, categoryTotal: 30, facets: {}, inferredDistrict: null, correctedQuery: null }) } as Response
  }))
})
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.restoreAllMocks(); window.history.replaceState({}, '', '/') })

const feedRequests = () => requests.filter((u) => u.pathname === '/api/listings' && !u.searchParams.has('hasVideo'))
const ids = (c: Element) => [...c.querySelectorAll('[data-testid="card"]')].map((x) => x.getAttribute('data-id'))

async function load(search: string, rows: SerializedListingCard[], total = rows.length) {
  window.history.replaceState({}, '', `/?${search}`)
  const payload = { listings: rows, total, offset: 0, limit: 12, subcategoryCounts: {}, categoryTotal: total, facets: {}, inferredDistrict: null, correctedQuery: null }
  const el = (
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 30_000, refetchOnWindowFocus: false } } })}>
      <PhoneHintProvider phone={phone}>
        <ListingsExplorer categories={[]} initialListings={Array.from({ length: 12 }, (_, i) => row(`home${i}`))} initialTotal={999} serverFeed={{ search, phone, payload }} />
      </PhoneHintProvider>
    </QueryClientProvider>
  )
  const container = document.body.appendChild(document.createElement('div'))
  container.innerHTML = renderToString(el)
  const server = { ids: ids(container), count: container.querySelector('p[aria-live="polite"]')?.textContent ?? '', inert: !!container.querySelector('[inert]'), html: container.innerHTML }
  const errors: unknown[] = []
  let root: Root | null = null
  await act(async () => { root = hydrateRoot(container, el, { onRecoverableError: (e) => errors.push(e) }) })
  return { container, server, errors, unmount: () => { act(() => root?.unmount()); container.remove() } }
}

describe.each([['a desktop', false], ['a phone', true]])('on %s', (_name, isPhone) => {
  it.each([
    'category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26',
    'category=rentals&province=79&homes=1',
    'category=electronics&subcategory=phones-tablets&priceMin=150000&priceMax=1500000',
    'q=iphone&sort=price-low',
  ])('%s: the rows are in the HTML, hydration agrees, nothing is asked for again', async (search) => {
    phone = isPhone
    const rows = Array.from({ length: 12 }, (_, i) => row(`match${i}`))
    const v = await load(search, rows, 30)
    try {
      expect(v.server.ids).toEqual(rows.map((r) => r.id))
      expect(v.server.count).toMatch(/^30\b/)
      expect(v.server.inert).toBe(false)
      expect(v.errors).toEqual([])
      expect(ids(v.container)).toEqual(rows.map((r) => r.id))
      expect(v.container.querySelector('[data-late-net]')).toBeNull()
      await act(async () => { await new Promise((r) => setTimeout(r, 400)) })
      expect(feedRequests()).toEqual([])
      // …and the address is still the link's own.
      expect(new URLSearchParams(window.location.search).toString()).toBe(new URLSearchParams(search).toString())
    } finally { v.unmount() }
  })
})

it('an answer with no listings says so from the server, without asking again', async () => {
  const v = await load('category=electronics&brand=nokia&model=9210', [], 0)
  try {
    expect(v.server.ids).toEqual([])
    expect(v.server.html).toMatch(/No listings match/)
    expect(v.errors).toEqual([])
    await act(async () => { await new Promise((r) => setTimeout(r, 400)) })
    expect(feedRequests()).toEqual([])
  } finally { v.unmount() }
})

it('another filter asks for its own rows, and clearing them shows the home\'s own', async () => {
  const v = await load('category=electronics&brand=samsung', Array.from({ length: 12 }, (_, i) => row(`match${i}`)), 30)
  try {
    act(() => { window.history.pushState({}, '', '/?category=electronics&brand=apple'); window.dispatchEvent(new PopStateEvent('popstate')) })
    await waitFor(() => expect(ids(v.container)[0]).toBe('api0'))
    expect(feedRequests()).toHaveLength(1)
    act(() => { window.history.pushState({}, '', '/'); window.dispatchEvent(new PopStateEvent('popstate')) })
    await waitFor(() => expect(ids(v.container)[0]).toBe('home0'))
    act(() => { window.history.pushState({}, '', '/?category=electronics&brand=samsung'); window.dispatchEvent(new PopStateEvent('popstate')) })
    await waitFor(() => expect(ids(v.container)[0]).toBe('match0'))
    expect(screen.queryByText(/Couldn't load/)).toBeNull()
  } finally { v.unmount() }
})
