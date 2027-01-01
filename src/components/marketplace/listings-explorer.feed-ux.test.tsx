// @vitest-environment jsdom
/**
 * THE FEED'S MOBILE UX CONTRACTS (mobile audit, wave 2) — replayed through the real
 * <ListingsExplorer> against a fake /api/listings. Each `describe` is one fix, and each test was
 * run against the explorer WITHOUT that fix and failed there (mutation-checked when it landed).
 *
 * ⚠️ NO NETWORK: `fetch` is a fake server. The heavy children (cards, rails, dynamic chunks) are
 * stubbed; the explorer's own state machine — URL hydration, the react-query keys, the prefetch,
 * the sync effect — is the real one. Same harness shape as listings-explorer.back-nav-filter.test.tsx.
 */
import React from 'react'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { act, cleanup, configure, render, screen, waitFor, within } from '@testing-library/react'
import { QueryClient, QueryClientProvider, onlineManager } from '@tanstack/react-query'
import { renderToString } from 'react-dom/server'
import { hydrateRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedListingCard } from '@/lib/types'
import { installFakeIntersectionObserver } from '@/test/fake-intersection-observer'

// ⚠️ TIME FOR A HEAVY RENDER ON A LOADED MACHINE — TIMING, NOT BEHAVIOUR. At load average 120–170, 5 of
// 20 runs of this file failed on the defaults: "downloads every feed page ONCE" ran past vitest's 5 s
// test timeout, and "warms the last page" stopped at "12, expected 24" because page 2 landed in
// 830–960 ms against waitFor's 1,000 ms. Load, not a lost scroll: checked 2026-10-03 with an
// instrumented observer, and since 48f26b4c5 the fake cannot lose one — see
// src/test/fake-intersection-observer.ts. Same budget as listings-explorer.back-nav-filter.test.tsx,
// for this file only (vitest isolates files). Still bounded: a wait that never comes true fails at
// 5 s, a hung test at 30 s.
// ⛔ BUT A 5 s WAIT OUTLASTS SOME OF THE EXPLORER'S OWN TIMER FALLBACKS, which make the same thing true
// without the behaviour under test: the Back restore's 1.5 s release of the history entry, and the
// E-SSR mask's 12 s ceiling. A wait whose condition such a timer can reach must wait on something only
// the real path produces, or run with that timer disarmed (see the Back and E-SSR tests) — never just
// on the end state.
configure({ asyncUtilTimeout: 5_000 })
vi.setConfig({ testTimeout: 30_000 })

const h = vi.hoisted(() => {
  const router = { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} }
  const tr = (en: string) => en
  const language = { lang: 'en', t: (k: string) => k, tr, setLang: () => {} }
  const auth = { user: null, profile: null, loading: false, openSignIn: () => {} }
  /** The props the explorer last handed <FacetBar> (a `next/dynamic` chunk, stubbed below). */
  const facet: { props: Record<string, unknown> | null } = { props: null }
  /** What `usePathname()` answers — the PUBLIC path in a browser, the INTERNAL `/en…` in a prerender. */
  const nav = { pathname: '/' }
  /** Every back-nav restore the explorer ran, as the `runRestore` wrapper below saw it. */
  const restores: {
    anchorId: string | null
    /** Did the loop ever find that card in the DOM? */
    found: boolean
    /** The entry's `history.scrollRestoration` when the loop started, and either side of its own `onDone`. */
    modeAtStart?: string
    modeBeforeDone?: string
    modeAfterDone?: string
  }[] = []
  /** How many times each stub card rendered, by listing id — the stub is memo'd like the real card. */
  const cardRenders = new Map<string, number>()
  return { router, language, auth, facet, nav, restores, cardRenders }
})

// A1-LANG: the `/vi` pilot's lists, switched on only by the test that needs them (vitest runs as the
// services edition, where the pilot is off and localizedHref is the identity). Off = the real default.
const pilot = vi.hoisted(() => ({ on: false }))
vi.mock('@/lib/lang-pinned', async (importOriginal) => {
  const m = await importOriginal<typeof import('@/lib/lang-pinned')>()
  return { ...m, localizedHref: (href: string, variant: string) => m.localizedHref(href, variant, pilot.on ? { live: m.VI_PREFIX_PATHS, retired: [], families: m.VI_TWIN_FAMILIES } : m.VI_PILOT) }
})

vi.mock('next/navigation', () => ({
  useRouter: () => h.router,
  usePathname: () => h.nav.pathname,
  useSearchParams: () => new URLSearchParams(window.location.search),
}))
// Every code-split chunk renders nothing — except that the FacetBar's props are RECORDED, because the
// Area pill's district is a contract under test. The loader is only inspected, never run; the tests
// that read the record assert it was filled, so a probe that stops matching fails loudly.
vi.mock('next/dynamic', () => ({
  default: (loader: () => unknown) => {
    if (String(loader).includes('facet-bar')) {
      return function FacetBarProbe(props: Record<string, unknown>) { h.facet.props = props; return null }
    }
    return () => null
  },
}))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => h.language,
  useTr: (s: string) => s,
  Tr: ({ text }: { text?: string | null }) => <>{text}</>,
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/lib/analytics', () => ({ trackSearch: () => {} }))
// memo'd like the real card (listing-card.tsx `memo(ListingCardImpl)`, default compare) and counted, so a test can see which
// cards a change re-rendered.
vi.mock('./listing-card', async () => {
  const { memo } = await import('react')
  return {
    ListingCard: memo(function ListingCardStub({ listing, onOpen }: { listing: SerializedListingCard; onOpen?: (l: SerializedListingCard) => void }) {
      h.cardRenders.set(listing.id, (h.cardRenders.get(listing.id) ?? 0) + 1)
      return <button type="button" data-testid="card" data-id={listing.id} onClick={() => onOpen?.(listing)}>{listing.title}</button>
    }),
  }
})
vi.mock('./capture-card', () => ({ CaptureCard: () => null }))
// The two rails are markers: the phone ladder contract is about WHETHER they are on the page.
vi.mock('./brand-rail', () => ({ BrandRail: () => <div data-testid="brand-rail" /> }))
// The category rail is a marker too, carrying three sample tiles built from the explorer's own
// `hrefFor` — the E-TILES href contract is the explorer's, not the rail's.
// It also carries one subcategory chip wired to the explorer's own `onSubcategory` — on a phone the subcategories wait in the
// ladder the strip's chip opens (every phone feed one row, owner 2026-11-17), so that is where a reader narrows.
vi.mock('./category-rail', () => ({
  CategoryRail: ({ hrefFor, onSubcategory, noTeacherDoor }: { hrefFor?: (p: { category?: string; subcategory?: string; type?: string } | null) => string; onSubcategory?: (slug: string) => void; noTeacherDoor?: boolean }) => (
    <div data-testid="category-rail" data-no-teacher-door={noTeacherDoor ? '' : undefined}>
      {hrefFor ? (
        <>
          <a data-testid="tile-category" href={hrefFor({ category: 'rentals' })} />
          <a data-testid="tile-intent" href={hrefFor({ type: 'free' })} />
          <a data-testid="tile-sub" href={hrefFor({ category: 'rentals', subcategory: 'apartments' })} />
          <a data-testid="tile-clear" href={hrefFor(null)} />
        </>
      ) : null}
      {onSubcategory ? <button type="button" data-testid="tile-subcategory" aria-label="Phones (rail)" onClick={() => onSubcategory('phones-tablets')} /> : null}
    </div>
  ),
}))
// The home placement renders nothing (as before); the sparse-results RECOVERY placement is a marker.
vi.mock('./for-you-rail', () => ({ ForYouRail: ({ recovery }: { recovery?: boolean }) => (recovery ? <div data-testid="for-you-recovery" /> : null) }))
vi.mock('./recently-viewed-rail', () => ({ RecentlyViewedRail: () => null }))
vi.mock('./business-rail', () => ({ BusinessRail: () => null }))
vi.mock('./trending-searches', () => ({ TrendingSearches: () => null }))
vi.mock('./ai-concierge', () => ({ AISearchButton: () => null }))
// The back-nav restore runs the REAL loop. The wrapper only records what it did, so the Back test can
// tell the restore's own release of the history entry from the explorer's 1.5 s safety net, which
// releases it on a timer whether anything was restored or not.
vi.mock('./feed-restore', async (importOriginal) => {
  const real = await importOriginal<typeof import('./feed-restore')>()
  const scrollMode = () => (window.history as { scrollRestoration?: string }).scrollRestoration
  const runRestore: typeof real.runRestore = (target, env, onDone) => {
    const run: (typeof h.restores)[number] = { anchorId: target.anchorId, found: false, modeAtStart: scrollMode() }
    h.restores.push(run)
    return real.runRestore(target, {
      ...env,
      anchorTopOf: (id) => {
        const top = env.anchorTopOf(id)
        if (top != null) run.found = true
        return top
      },
    }, () => {
      run.modeBeforeDone = scrollMode()
      onDone()
      run.modeAfterDone = scrollMode()
    })
  }
  return { ...real, runRestore }
})

import { ListingsExplorer, __resetExplorerCommittedForTests } from './listings-explorer'
import { SITE_NAME } from '@/lib/edition'

// ─── A fake /api/listings ────────────────────────────────────────────────────────────────────
const row = (id: string): SerializedListingCard =>
  ({
    id, title: `Listing ${id}`, titleVi: null, price: 1_000_000, location: 'Ho Chi Minh City', district: 'District 1',
    postedAt: '2026-09-01T00:00:00.000Z', contactCount: 0,
    category: { slug: 'electronics', name: 'Electronics' },
  } as unknown as SerializedListingCard)

/** The whole catalogue the fake server pages through; tests size it per case. */
let catalogue: SerializedListingCard[] = []
const requests: URL[] = []
/** While set, every /api/listings request waits for it (a slow phone network). */
let gate: Promise<void> | null = null
function holdAll() {
  let release = () => {}
  gate = new Promise<void>((r) => { release = r })
  return () => { gate = null; release() }
}
/** When set, the server answers every page past the first with page 1's rows again (a reshuffle). */
let repeatFirstPage = false
/** Offsets the server answers 503 for while they are in here (a page that cannot load). */
const failing = new Set<number>()
function listingsRequests() { return requests.filter((u) => u.pathname === '/api/listings' && !u.searchParams.has('hasVideo')) }

function answer(url: URL) {
  // The server reads "Quận 7" out of the words when no explicit district is sent (district-query.ts).
  const inferredDistrict = !url.searchParams.get('district') && /quận 7/i.test(url.searchParams.get('q') ?? '') ? 'd7' : null
  const offset = Number(url.searchParams.get('offset') ?? 0)
  const limit = Number(url.searchParams.get('limit') ?? 12)
  const from = repeatFirstPage ? 0 : offset
  // "iphnoe" finds nothing as typed; asked with the spelling opt-in the server answers for "iphone"
  // and says so (src/app/api/listings/route.ts) — the only shape the explorer reads.
  if (url.searchParams.get('q') === 'iphnoe' && url.searchParams.get('spell') !== '1') {
    return { listings: [], total: 0, offset, limit, subcategoryCounts: {}, categoryTotal: 0, facets: {}, inferredDistrict, correctedQuery: null }
  }
  return {
    listings: catalogue.slice(from, from + limit), total: catalogue.length, offset, limit,
    subcategoryCounts: {}, categoryTotal: catalogue.length, facets: {}, inferredDistrict,
    correctedQuery: url.searchParams.get('q') === 'iphnoe' ? 'iphone' : null,
  }
}
/** What /api/search/trending answers: one is the typo itself, in another case. */
const TRENDING = ['iphone', 'Iphnoe', 'honda']

function stubFetch() {
  vi.stubGlobal('fetch', vi.fn(async (u: string) => {
    const url = new URL(u, 'https://eno.vn')
    requests.push(url)
    if (gate && url.pathname === '/api/listings') await gate
    if (url.pathname === '/api/listings' && !url.searchParams.has('hasVideo') && failing.has(Number(url.searchParams.get('offset') ?? 0))) {
      return { ok: false, status: 503, json: async () => ({ error: 'unavailable' }) } as Response
    }
    const body = url.pathname === '/api/listings' ? answer(url) : url.pathname === '/api/search/trending' ? { trending: TRENDING } : {}
    return { ok: true, status: 200, json: async () => body } as Response
  }))
}

// ─── jsdom gaps the explorer touches ─────────────────────────────────────────────────────────
const viewport = { desktop: false }
let io: ReturnType<typeof installFakeIntersectionObserver>
function installDomStubs() {
  io = installFakeIntersectionObserver()
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
  // Every media query answers `false` — i.e. a PHONE (no `min-width: 768px`). `viewport.desktop = true`
  // makes the md-and-up query match instead.
  // `desktop` answers both breakpoints the explorer asks: md (the rail, useMdUp) and sm (where the chips live, useSmUp).
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: viewport.desktop && /min-width: (40rem|768px)/.test(q), media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false }))
  window.scrollTo = (() => {}) as typeof window.scrollTo
  window.scrollBy = (() => {}) as typeof window.scrollBy
  Element.prototype.scrollIntoView = () => {}
}

/** "Scroll to the bottom" — see src/test/fake-intersection-observer.ts for what the reader's being there means. */
function scrollToSentinel() { io.scrollToSentinel() }

const cardIds = () => screen.queryAllByTestId('card').map((c) => c.getAttribute('data-id'))
type FeedKey = readonly [string, { page: number }]
/** The pages `prefetchQuery` was asked to warm. */
const warmedPages = (spy: { mock: { calls: [{ queryKey?: unknown }][] } }) =>
  spy.mock.calls.map(([opts]) => (opts.queryKey as FeedKey)[1].page)
/** How many feed cache entries exist for one page — two means the warm-up and the live query disagree on the key. */
const entriesForPage = (client: QueryClient, page: number) =>
  client.getQueryCache().findAll({ queryKey: ['listings'] }).filter((q) => (q.queryKey as unknown as FeedKey)[1].page === page).length
const newClient = () => new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 30_000, refetchOnWindowFocus: false } } })

function mount(client: QueryClient, props: Partial<React.ComponentProps<typeof ListingsExplorer>> = {}) {
  return render(
    <QueryClientProvider client={client}>
      <ListingsExplorer categories={[]} initialListings={[]} initialTotal={0} {...props} />
    </QueryClientProvider>,
  )
}

beforeEach(() => {
  // Every test is a fresh document: its first mount is the cold path, a re-mount in it is a Back.
  __resetExplorerCommittedForTests()
  requests.length = 0
  gate = null
  repeatFirstPage = false
  failing.clear()
  viewport.desktop = false
  h.facet.props = null
  h.nav.pathname = '/'
  h.restores.length = 0
  h.cardRenders.clear()
  catalogue = Array.from({ length: 30 }, (_, i) => row(`r${i}`))
  sessionStorage.clear()
  installDomStubs()
  stubFetch()
})
afterEach(() => {
  cleanup()
  onlineManager.setOnline(true)
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  window.history.replaceState({}, '', '/')
})

describe('a page append renders only the new cards (Android scroll audit 2026-10-29, rank 4)', () => {
  it('the cards already on screen do not re-render when page 2 lands: the open handler keeps one identity', async () => {
    const client = newClient()
    window.history.replaceState({}, '', '/?q=phone')
    mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    const before = new Map(h.cardRenders)
    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toHaveLength(24))
    const pageOne = cardIds().slice(0, 12) as string[]
    expect(pageOne.filter((id) => h.cardRenders.get(id) !== before.get(id))).toEqual([])
    expect(cardIds().slice(12).every((id) => h.cardRenders.get(id!) === 1)).toBe(true)
  })

  it('a tap on a page-two card snapshots the feed as last committed: both pages, the depth, and the card it names', async () => {
    const client = newClient()
    window.history.replaceState({}, '', '/?q=phone')
    mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toHaveLength(24))
    act(() => { screen.getAllByTestId('card').find((c) => c.getAttribute('data-id') === 'r15')!.click() })
    const snap = JSON.parse(sessionStorage.getItem('eno:feed-snap')!)
    expect(snap.listings.map((l: { id: string }) => l.id)).toEqual(cardIds())
    expect(snap).toMatchObject({ page: 2, totalCount: 30, anchorId: 'r15' })
  })
})

describe('the next-page warm-up shares the live query\'s cache entry', () => {
  it('downloads every feed page ONCE — the warm-up and the live query are one request', async () => {
    // A visual-search feed (?match=any): the hand-copied prefetch key had no `match` at all, so it
    // never equalled the live key and both went out — measured on prod as offsets 12…96 each twice.
    const client = newClient()
    const prefetch = vi.spyOn(client, 'prefetchQuery')
    window.history.replaceState({}, '', '/?q=phone&match=any')
    mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))

    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toHaveLength(24))

    // The warm-up DID run (so "one request" below is a dedupe, not a warm-up that never fired)…
    expect(warmedPages(prefetch)).toContain(2)
    // …it and the live query are ONE cache entry…
    expect(entriesForPage(client, 2)).toBe(1)
    // …and ONE request, which is the LIVE question: the prefetch's own params dropped `match=any`,
    // which would seed the live page with a strict-AND answer now that the two share an entry.
    const page2 = listingsRequests().filter((u) => u.searchParams.get('offset') === '12')
    expect(page2).toHaveLength(1)
    expect(page2[0].searchParams.get('match')).toBe('any')
  })

  it('warms the last, partial page too (maxPage divides by the page size, 12 — not 24)', async () => {
    const client = newClient()
    const prefetch = vi.spyOn(client, 'prefetchQuery')
    window.history.replaceState({}, '', '/?q=phone')
    mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toHaveLength(24))

    scrollToSentinel() // 30 rows = pages of 12, 12, 6: page 3 exists
    await waitFor(() => expect(cardIds()).toHaveLength(30))
    expect(warmedPages(prefetch)).toContain(3)
    expect(entriesForPage(client, 3)).toBe(1) // warmed into the entry the live page 3 then read
  })
})

describe('"Browse everything" reserves the next rows in the tap\'s own frame', () => {
  const skeletons = () => document.querySelectorAll('[data-feed-skeleton]').length
  /** The home feed exactly as the ISR HTML seeds it: 12 rows of 30, behind the "Browse everything" gate. */
  function mountHome(client = newClient()) {
    mount(client, { initialListings: catalogue.slice(0, 12), initialTotal: catalogue.length })
    return client
  }

  it('appends 12 skeleton cells to the same grid in the tap\'s commit, then swaps them for the cards in place', async () => {
    mountHome()
    expect(cardIds()).toHaveLength(12)
    const release = holdAll() // page 2 is slow, as it is on a phone
    act(() => { screen.getByRole('button', { name: 'Browse everything' }).click() })

    // Before the answer: the grid already holds page 2's height. The shelves below moved with the tap
    // (0.514 CLS on production, where they rose into the button's place and were thrown down ~1s later).
    expect(skeletons()).toBe(12)
    expect(document.querySelector('.feed-grid [data-feed-skeleton]')).not.toBeNull()

    release()
    await waitFor(() => expect(cardIds()).toHaveLength(24))
    expect(skeletons()).toBe(0)
  })

  it('reserves only what the last page can hold, and leaves nothing behind once the feed ends', async () => {
    catalogue = catalogue.slice(0, 20) // pages of 12 and 8
    mountHome()
    const release = holdAll()
    act(() => { screen.getByRole('button', { name: 'Browse everything' }).click() })
    expect(skeletons()).toBe(8)
    release()
    await waitFor(() => expect(cardIds()).toHaveLength(20))
    expect(skeletons()).toBe(0)
  })

  it('the list view reserves its own rows the same way (auto-paging a searched feed)', async () => {
    window.history.replaceState({}, '', '/?q=phone&view=compact')
    mount(newClient())
    const rows = () => document.querySelectorAll('[data-feed-card]').length
    await waitFor(() => expect(rows()).toBe(12))
    const release = holdAll()
    scrollToSentinel()
    // The scroll may reach an observer armed a moment after it (see the fake), so wait for the ask —
    // and by the time page 2 has been asked for, its twelve rows must already be held in the list.
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('offset') === '12')).toBe(true))
    expect(skeletons()).toBe(12)
    release()
    await waitFor(() => expect(rows()).toBe(24))
    expect(skeletons()).toBe(0)
  })

  it('a page that brings nothing new (duplicates) does not strand its skeletons', async () => {
    repeatFirstPage = true
    mountHome()
    const release = holdAll()
    act(() => { screen.getByRole('button', { name: 'Browse everything' }).click() })
    expect(skeletons()).toBe(12) // reserved while it was on its way…
    release()
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('offset') === '12')).toBe(true))
    await waitFor(() => expect(skeletons()).toBe(0)) // …and released when it brought nothing new
    expect(cardIds()).toHaveLength(12)
  })
})

describe('a load-more page that fails is not skipped (Emil-skills audit, split out of tier 1 #4)', () => {
  const asked = (offset: number) => listingsRequests().filter((u) => Number(u.searchParams.get('offset') ?? 0) === offset).length

  it('⛔ a reader still at the bottom does not page PAST it — the feed waits on that page, with Try again', async () => {
    catalogue = Array.from({ length: 36 }, (_, i) => row(`r${i}`)) // three pages of 12
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    failing.add(12)
    scrollToSentinel()
    await waitFor(() => expect(asked(12)).toBe(1))
    await waitFor(() => expect(screen.queryByText('Couldn’t load more listings.')).not.toBeNull())
    // The reader is still at the bottom: the next look at the sentinel must not jump to page 3.
    scrollToSentinel()
    await act(async () => { await new Promise((r) => setTimeout(r, 120)) })
    expect(asked(24)).toBe(0)
    expect(cardIds()).toEqual(catalogue.slice(0, 12).map((l) => l.id))
    // Try again re-asks for page 2 — and the feed goes on from there, in order.
    failing.clear()
    act(() => { screen.getByRole('button', { name: /Try again/ }).click() })
    await waitFor(() => expect(cardIds()).toHaveLength(24))
    expect(asked(12)).toBe(2)
    expect(screen.queryByText('Couldn’t load more listings.')).toBeNull()
    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toEqual(catalogue.map((l) => l.id)))
  })

  it('offline, the page waits for the network instead of being skipped — and loads when it is back', async () => {
    catalogue = Array.from({ length: 36 }, (_, i) => row(`r${i}`))
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    onlineManager.setOnline(false)
    scrollToSentinel() // page 2's fetch is paused, not sent
    await act(async () => { await new Promise((r) => setTimeout(r, 80)) })
    scrollToSentinel() // still at the bottom, still offline
    await act(async () => { await new Promise((r) => setTimeout(r, 120)) })
    expect(asked(12)).toBe(0)
    expect(asked(24)).toBe(0)
    expect(screen.queryByText('Couldn’t load more listings.')).toBeNull() // the app-wide offline banner says why
    act(() => { onlineManager.setOnline(true) })
    await waitFor(() => expect(cardIds()).toEqual(catalogue.slice(0, 24).map((l) => l.id)))
  })

  it('a page that HAS its answer and whose refetch fails keeps paging (not `isError` alone)', async () => {
    catalogue = Array.from({ length: 36 }, (_, i) => row(`r${i}`))
    window.history.replaceState({}, '', '/?q=phone')
    const client = newClient()
    mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toHaveLength(24))
    failing.add(12)
    await act(async () => { await client.invalidateQueries({ queryKey: ['listings'] }) }) // page 2 refetches, and fails
    await waitFor(() => expect(asked(12)).toBe(2))
    expect(screen.queryByText('Couldn’t load more listings.')).toBeNull()
    scrollToSentinel()
    await waitFor(() => expect(cardIds()).toEqual(catalogue.map((l) => l.id)))
  })

  it('page 1 failing is asked once — no request loop (the 08-27 "37 requests in 11s")', async () => {
    catalogue = Array.from({ length: 36 }, (_, i) => row(`r${i}`))
    failing.add(0)
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(screen.queryByText('Couldn\'t load listings.')).not.toBeNull())
    scrollToSentinel()
    await act(async () => { await new Promise((r) => setTimeout(r, 400)) })
    expect(asked(0)).toBe(1)
    expect(listingsRequests()).toHaveLength(1)
  })

  it('past the auto-load cap, a page that fails after "Load more" offers Try again, and the feed resumes in order', async () => {
    catalogue = Array.from({ length: 132 }, (_, i) => row(`r${i}`)) // 11 pages; the cap stops auto-paging at 108
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    for (let n = 24; n <= 108; n += 12) {
      scrollToSentinel()
      await waitFor(() => expect(cardIds()).toHaveLength(n))
    }
    const loadMore = await screen.findByRole('button', { name: 'Load more' })
    failing.add(108)
    act(() => { loadMore.click() })
    await waitFor(() => expect(screen.queryByText('Couldn’t load more listings.')).not.toBeNull())
    expect(screen.queryByRole('button', { name: 'Load more' })).toBeNull()
    failing.clear()
    act(() => { screen.getByRole('button', { name: /Try again/ }).click() })
    await waitFor(() => expect(cardIds()).toHaveLength(120))
    expect(cardIds()).toEqual(catalogue.slice(0, 120).map((l) => l.id))
  })

  it('the map view’s list stops at a failed page too, and says so in its own column', async () => {
    viewport.desktop = true
    catalogue = Array.from({ length: 36 }, (_, i) => row(`r${i}`))
    window.history.replaceState({}, '', '/?q=phone&view=map')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    failing.add(12)
    scrollToSentinel()
    await waitFor(() => expect(screen.queryByText('Couldn’t load more listings.')).not.toBeNull())
    scrollToSentinel()
    await act(async () => { await new Promise((r) => setTimeout(r, 120)) })
    expect(asked(24)).toBe(0)
    failing.clear()
    act(() => { screen.getByRole('button', { name: /Try again/ }).click() })
    await waitFor(() => expect(cardIds()).toHaveLength(24))
  })
})

describe('a district typed into search is the Area pill\'s district, and the chips never double up', () => {
  /** The applied-filter chips on the result line, by their ✕'s accessible name. */
  it('keeps the generation visible and lets the reader clear just that filter', async () => {
    window.history.replaceState({}, '', '/?category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26')
    mount(newClient())
    const remove = await screen.findByRole('button', { name: 'Remove Galaxy S26' })
    expect(new URLSearchParams(window.location.search).get('line')).toBe('Galaxy S26')
    act(() => { remove.click() })
    await waitFor(() => expect(new URLSearchParams(window.location.search).get('line')).toBeNull())
    expect(new URLSearchParams(window.location.search).get('brand')).toBe('samsung')
  })

  const chips = () => screen.queryAllByRole('button', { name: /^Remove / }).map((b) => b.getAttribute('aria-label'))
  const facet = () => {
    expect(h.facet.props).not.toBeNull() // the probe must have caught the FacetBar, or nothing below means anything
    return h.facet.props as { district: string; setDistrict: (slug: string) => void }
  }
  async function searchQuan7() {
    mount(newClient())
    act(() => { window.dispatchEvent(new CustomEvent('eno:search', { detail: { query: 'Quận 7' } })) })
    // The server has answered the words with its district reading: the Area pill names it, and — since
    // E-ACTIVE (owner O-14, 2026-09-30) — the result line draws NO chip for it, because the pill already
    // shows that value. Neither a district chip nor a `"Quận 7"` words chip may sit beside the pill.
    await waitFor(() => expect(facet().district).toBe('d7'))
    expect(chips()).toEqual([])
  }

  it('the Area pill names the district the server read out of the words (it read "Area")', async () => {
    await searchQuan7()
    expect(facet().district).toBe('d7')
  })

  it('picking that district in the Area panel never shows the old words beside it, in the same frame', async () => {
    await searchQuan7()
    act(() => { facet().setDistrict('d7') }) // the panel's pick: sets ?district=d7, strips "Quận 7" from the box
    // Same commit, inside the 150ms search debounce: production showed `"Quận 7"` AND "District 7" here.
    // The district itself is on the Area pill (no chip for it since O-14), so the line holds nothing.
    expect(chips()).toEqual([])
    expect(facet().district).toBe('d7')
    // …and the feed asks exactly that, from its first request: the district, without the words it
    // replaced (production also sent one request pairing the new district with the old words).
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('district') === 'd7')).toBe(true))
    await new Promise((r) => setTimeout(r, 300)) // past the search debounce
    const picked = listingsRequests().filter((u) => u.searchParams.get('district') === 'd7')
    expect(picked.length).toBeGreaterThan(0)
    expect(picked.every((u) => !u.searchParams.has('q'))).toBe(true)
    expect(chips()).toEqual([])
    expect(facet().district).toBe('d7')
  })

  it('dropping it in the panel drops the typed district with it, as the chip\'s ✕ does', async () => {
    await searchQuan7()
    const before = listingsRequests().length
    act(() => { facet().setDistrict('all') })
    expect(chips()).toEqual([])
    expect(facet().district).toBe('all')
    // …and the feed follows: nothing asks for the words or a district again. (The unfiltered feed is
    // the server-seeded one here, so it needs no request of its own — the check is that none of the
    // old question goes out, e.g. "Quận 7" re-sent inside the search debounce.)
    await new Promise((r) => setTimeout(r, 300))
    expect(listingsRequests().slice(before).filter((u) => u.searchParams.has('q') || u.searchParams.has('district'))).toEqual([])
    expect(chips()).toEqual([])
  })
})

describe('Back from a listing: the browser\'s own scroll restoration is held off while a snapshot waits', () => {
  // jsdom does not implement `history.scrollRestoration`; the explorer's writes land on a plain
  // property, which is exactly what these assertions read.
  const mode = () => (window.history as { scrollRestoration?: string }).scrollRestoration
  afterEach(() => { (window.history as { scrollRestoration?: string }).scrollRestoration = 'auto' })

  it('tapping a card writes the snapshot AND holds "manual" on the feed\'s entry (the footer flash)', async () => {
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(mode()).not.toBe('manual')
    act(() => { screen.getAllByTestId('card')[5].click() })
    expect(sessionStorage.getItem('eno:feed-snap')).not.toBeNull()
    expect(mode()).toBe('manual')
  })

  it('coming Back, the entry gets "auto" again once the restore has put the card back', async () => {
    const client = newClient()
    window.history.replaceState({}, '', '/?q=phone')
    const first = mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    act(() => { screen.getAllByTestId('card')[5].click() })
    first.unmount()          // → /listings/<id>
    expect(mode()).toBe('manual')
    expect(h.restores).toEqual([]) // a cold mount has nothing to restore
    mount(client)            // ← Back: the snapshot is consumed and the restore runs
    await waitFor(() => expect(sessionStorage.getItem('eno:feed-snap')).toBeNull())
    // ⛔ WAIT FOR THE RESTORE TO FINISH, NEVER FOR THE MODE. The explorer also hands 'auto' back after
    // 1.5 s when a snapshot has not matched the feed (listings-explorer.tsx, `releaseFeedEntry` on a
    // timer), and the 5 s wait outlasts that, so `waitFor(mode() === 'auto')` passed with the restore
    // broken. Only the restore's own `onDone` fills `modeAfterDone`.
    await waitFor(() => expect(h.restores[0]?.modeAfterDone).toBeDefined())
    // One restore, aligned on the tapped card, which it found in the DOM; the entry stayed 'manual'
    // until the restore's `onDone` and was 'auto' as soon as that returned. Not a race with the 1.5 s
    // timer, however slow the frames: it releases only while `pendingSnapRef` is set, and the match
    // clears that inside the Back mount's own commit (the restore has already started when
    // `mount()` returns).
    expect(h.restores).toEqual([{ anchorId: 'r5', found: true, modeAtStart: 'manual', modeBeforeDone: 'manual', modeAfterDone: 'auto' }])
    expect(mode()).toBe('auto')
  })
})

describe('a directed feed folds its category ladder — on a phone into ONE title line and ONE control row (every phone feed one row, owner 2026-11-17), from sm into the compact row', () => {
  const CATS = [
    { id: 'c1', slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử', icon: 'Smartphone' },
    { id: 'c2', slug: 'vehicles', name: 'Vehicles', nameVi: 'Xe cộ', icon: 'Car' },
  ] as unknown as React.ComponentProps<typeof ListingsExplorer>['categories']
  /** The two teacher-door feeds (TEACHER_DOOR_CATEGORIES), named as the real category list names them. */
  const DOOR_CATS = [
    ...CATS,
    { id: 'c3', slug: 'teachers', name: 'Teachers', nameVi: 'Giáo viên', icon: 'GraduationCap' },
    { id: 'c4', slug: 'jobs', name: 'Jobs', nameVi: 'Việc làm', icon: 'Briefcase' },
  ] as unknown as React.ComponentProps<typeof ListingsExplorer>['categories']
  const rails = () => ({ category: !!screen.queryByTestId('category-rail'), brand: !!screen.queryByTestId('brand-rail') })
  const compactRow = () => document.querySelector<HTMLElement>('[data-slot="ladder-compact-row"]')
  /** The phone's scope chip (`oneRow` — the goods search's since owner-approved 2026-11-14, every phone feed's since owner
   *  2026-11-17): in the sticky filter row, right after the view circle. */
  const scopeChip = () => document.querySelector<HTMLButtonElement>('#explorer-toolbar [data-scope-chip]')
  /** The ladder folded, whichever shape: the compact row (from sm, a storefront) or the scope chip (every phone feed). */
  const folded = () => !!compactRow() || !!scopeChip()
  /** The one-row shape: the title line opens the ladder and #results is the sr-only live count. */
  const oneRowDrawn = () => {
    expect(document.querySelector('[data-ladder]')!.firstElementChild!.hasAttribute('data-results-title')).toBe(true)
    const results = document.getElementById('results')!
    expect(results.getAttribute('data-results-hidden')).not.toBeNull()
    expect(results.className).toContain('max-sm:sr-only')
    expect(results.querySelector('p[aria-live="polite"]')).not.toBeNull()
  }
  function mountAt(url: string, categories = CATS) {
    window.history.replaceState({}, '', url)
    return render(
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={categories} initialListings={catalogue.slice(0, 12)} initialTotal={catalogue.length} />
      </QueryClientProvider>,
    )
  }

  it('home without filters is unchanged: the full tile rail, no compact row', async () => {
    mountAt('/')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(rails().category).toBe(true)
    expect(compactRow()).toBeNull()
  })

  it('⛔ a search with no category is ONE title line and ONE control row: the scope chip leads the sticky strip and opens the rails under it', async () => {
    // Owner-approved 2026-11-14, cook r06 goods (`oneRow`): it reverses, for this state, the compact row's "the scope button,
    // then the NEXT RUNG as chips" — the category chips are what the scope chip opens.
    mountAt('/?q=phone')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    expect(rails()).toEqual({ category: false, brand: false }) // ~375px of controls gone from above the results
    expect(scopeChip()!.getAttribute('aria-expanded')).toBe('false')
    expect(scopeChip()!.textContent).toContain('All categories')
    // The strip's row opens on the view circle, then this chip, before Sort (build 7, owner-approved 2026-11-15, cook r07 goods:
    // the view pick left the title line for the control row).
    const row = scopeChip()!.parentElement!
    const view = within(row).getByRole('combobox', { name: /View/ })
    expect(row.firstElementChild!.contains(view)).toBe(true)
    expect(row.firstElementChild!.nextElementSibling).toBe(scopeChip())
    expect(scopeChip()!.compareDocumentPosition(within(row).getByRole('combobox', { name: /Sort by/ })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // No quick category chips anywhere: the chip opens them.
    expect(screen.queryByRole('button', { name: 'Electronics' })).toBeNull()

    act(() => { scopeChip()!.click() })
    expect(scopeChip()!.getAttribute('aria-expanded')).toBe('true')
    // The category rail opens UNDER the strip, in the DOM (no CSS order); the brand rail does NOT come with it on a free-text
    // search over "All" (E-RESULTS): there it is the most-listed-overall directory, which does not read the words.
    expect(rails()).toEqual({ category: true, brand: false })
    const toolbar = document.getElementById('explorer-toolbar')!
    const rail = screen.getByTestId('category-rail')
    expect(toolbar.compareDocumentPosition(rail) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(scopeChip()!.getAttribute('aria-controls')).toBe(rail.closest('[data-slot="collapsible-panel"]')!.id)
    act(() => { scopeChip()!.click() })
    expect(rails()).toEqual({ category: false, brand: false })
  })

  it('⛔ the title line is the ladder\'s first child; #results stays the one live count, sr-only, with no heading or controls', async () => {
    mountAt('/?q=phone')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    const ladder = document.querySelector<HTMLElement>('[data-ladder]')!
    const title = ladder.firstElementChild as HTMLElement
    expect(title.hasAttribute('data-results-title')).toBe(true)
    // The page's one results h2, there; the count beside it is a picture.
    expect(within(title).getByRole('heading', { level: 2 }).textContent).toBe('Results for “phone”')
    await waitFor(() => expect(title.querySelector('p[aria-hidden]')!.textContent).toMatch(/results? for “phone”/))
    // Save search ends it, in its own words (build 7); the view pick is NOT here — it leads the control row.
    expect(title.querySelector('[data-save-search]')).not.toBeNull()
    expect(title.querySelector('[data-save-search]')!.textContent).toBe('Save search')
    expect(title.querySelector('[role="combobox"]')).toBeNull()
    expect(within(document.getElementById('explorer-toolbar')!).getByRole('combobox', { name: /View/ })).toBeTruthy()
    const results = document.getElementById('results')!
    expect(results.getAttribute('data-results-hidden')).not.toBeNull()
    expect(results.className).toContain('max-sm:sr-only')
    expect(results.querySelectorAll('h2')).toHaveLength(0)
    expect(results.querySelector('[data-view-cluster]')).toBeNull()
    expect(results.querySelectorAll('button')).toHaveLength(0)
    // One live count, still in #results.
    expect(document.querySelectorAll('[aria-live="polite"]').length).toBeGreaterThan(0)
    expect(results.querySelector('p[aria-live="polite"]')).not.toBeNull()
    expect(document.querySelectorAll('h2').length).toBe(1)
    // The ladder is the Collapsible root, the same element.
    expect(ladder.getAttribute('data-slot')).toBe('collapsible')
  })

  it('the goods look on a phone: the strip is opaque with no rule in place, the pills in the goods order — and since build 8 pinned, with filled pills', async () => {
    mountAt('/?q=phone')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    const toolbar = document.getElementById('explorer-toolbar')!
    expect(toolbar.className).toContain('max-sm:bg-background')
    expect(toolbar.className).toContain('max-sm:backdrop-blur-none')
    expect(toolbar.querySelector('.border-b')!.className).toContain('max-sm:border-b-transparent')
    expect((h.facet.props as { order?: string }).order).toBe('goods')
    // ⛔ build 8 (owner-approved 2026-11-15, cook r08 goods): the row stays pinned when the header leaves, its pills filled.
    expect(toolbar.getAttribute('data-stay-pinned')).toBe('true')
    expect(toolbar.getAttribute('data-pills')).toBe('filled')
  })

  it('⛔ the goods grid: rows 24px apart once the answer is drawn (build 8, owner-approved 2026-11-15, cook r08 goods; 20 in build 7, 32 in r06); a rentals feed, a desktop and the home keep their own', async () => {
    mountAt('/?q=phone')
    await waitFor(() => expect(document.querySelector('.feed-grid')?.className).toContain('max-sm:gap-y-6'))
    expect(document.querySelector('.feed-grid')!.className).not.toMatch(/max-sm:gap-y-(5|8)\b/)
    // The guest capture row sits on the gutter by its own margin: the grid's padding-back skips the goods panel.
    expect(document.querySelector('.feed-grid')!.className).toContain('max-sm:[&>.col-span-full:not([data-capture-panel])]:px-3')
    cleanup()
    mountAt('/?category=rentals')
    await waitFor(() => expect(cardIds().length).toBeGreaterThan(0))
    await new Promise((r) => setTimeout(r, 50))
    expect(document.querySelector('.feed-grid')!.className).not.toContain('max-sm:gap-y-6')
    expect((h.facet.props as { order?: string }).order).toBeUndefined()
    cleanup()
    mountAt('/')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(document.querySelector('.feed-grid')!.className).not.toContain('max-sm:gap-y-6')
    expect(document.querySelector('.feed-grid')!.className).toContain('max-sm:[&>.col-span-full]:px-3')
    expect(document.querySelector('#explorer-toolbar [data-scope-chip]')).toBeNull()
  })

  it('in a brand category the ladder the strip\'s chip opens carries the brand rail too', async () => {
    mountAt('/?q=phone&category=electronics')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    expect(rails()).toEqual({ category: false, brand: false })
    act(() => { scopeChip()!.click() })
    expect(scopeChip()!.getAttribute('aria-expanded')).toBe('true')
    expect(rails()).toEqual({ category: true, brand: true })
  })

  it('⛔ words inside a category (every phone feed one row, owner 2026-11-17): the chip names it, its ladder holds the subcategories, and one picked there narrows and renames the chip', async () => {
    mountAt('/?q=phone&category=electronics')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    expect(scopeChip()!.textContent).toBe('Electronics')
    // No subcategory chips in the bar: the chip opens them (the rail's plate, under the strip).
    expect(screen.queryByRole('button', { name: 'Phones' })).toBeNull()
    act(() => { scopeChip()!.click() })
    act(() => { screen.getByTestId('tile-subcategory').click() })
    await waitFor(() => expect(window.location.search).toContain('subcategory=phones-tablets'))
    expect(new URLSearchParams(window.location.search).get('q')).toBe('phone')
    // The chip names the deepest rung now; still one row.
    await waitFor(() => expect(scopeChip()!.textContent).toBe('Phones'))
    expect(compactRow()).toBeNull()
  })

  /**
   * ⛔ A CATEGORY FEED OPENS LIKE THE GOODS SEARCH (owner, 2026-11-16, hub Q17: "yes if they are related to visual change"; cook r12
   * R1). It reverses, there, the 09-24 compact row: one title line (the count, Save search), then one control row — the view
   * circle, the category chip, sort and the filters. The chip keeps the row's job: it opens the ladder, where the subcategories
   * are. Every control the compact row offered is still one tap away.
   */
  it('⛔ a bare category feed: the title line, then [view] "Electronics ⌄" Sort … — no compact row; the chip opens the subcategories', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    expect(rails()).toEqual({ category: false, brand: false })
    expect(document.querySelector('[data-ladder]')!.firstElementChild!.hasAttribute('data-results-title')).toBe(true)
    // The chip names the category, in the field grey of the strip (a plain resting pill — not the folded row's ink).
    expect(scopeChip()!.textContent).toBe('Electronics')
    expect(scopeChip()!.className).toContain('pill-rest')
    expect(scopeChip()!.className).not.toContain('bg-foreground')
    // Row order: the view circle, this chip, then Sort.
    const row = scopeChip()!.parentElement!
    const view = within(row).getByRole('combobox', { name: /View/ })
    expect(row.firstElementChild!.contains(view)).toBe(true)
    expect(row.firstElementChild!.nextElementSibling).toBe(scopeChip())
    expect(scopeChip()!.compareDocumentPosition(within(row).getByRole('combobox', { name: /Sort by/ })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // #results: the one live count, sr-only, no view cluster, no heading (the title line carries the h2).
    const results = document.getElementById('results')!
    expect(results.getAttribute('data-results-hidden')).not.toBeNull()
    expect(results.className).toContain('max-sm:sr-only')
    expect(results.querySelector('[data-view-cluster]')).toBeNull()
    expect(document.querySelectorAll('h2').length).toBe(1)
    // Parity: the chip opens the ladder with the category rail AND its brand rail, under the strip; a subcategory narrows there.
    act(() => { scopeChip()!.click() })
    expect(scopeChip()!.getAttribute('aria-expanded')).toBe('true')
    expect(rails()).toEqual({ category: true, brand: true })
    const toolbar = document.getElementById('explorer-toolbar')!
    expect(toolbar.compareDocumentPosition(screen.getByTestId('category-rail')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('⛔ a subcategory picked: the chip names the deepest rung; Teachers and Jobs draw the one row too (every phone feed one row, owner 2026-11-17)', async () => {
    // The taxonomy's own subcategory (src/lib/taxonomy.ts: electronics › phones-tablets, "Phones").
    mountAt('/?category=electronics&subcategory=phones-tablets')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(scopeChip()!.textContent).toBe('Phones')
    for (const [slug, name] of [['jobs', 'Jobs'], ['teachers', 'Teachers']]) {
      cleanup()
      mountAt(`/?category=${slug}`, DOOR_CATS)
      await waitFor(() => expect(scopeChip()).not.toBeNull())
      expect(scopeChip()!.textContent).toBe(name)
      expect(compactRow()).toBeNull()
      oneRowDrawn()
    }
  })

  /** ⛔ (owner, 2026-11-17: "make sure mobile top navigation is consistent") — a brand inside a category is no compact row any more. */
  it('⛔ a brand picked (every phone feed one row, owner 2026-11-17): the title line, then [view] "Apple ⌄" Sort … — no compact row', async () => {
    mountAt('/?category=electronics&brand=apple')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    expect(scopeChip()!.textContent).toBe('Apple')
    oneRowDrawn()
    const row = scopeChip()!.parentElement!
    expect(row.firstElementChild!.contains(within(row).getByRole('combobox', { name: /View/ }))).toBe(true)
    expect(row.firstElementChild!.nextElementSibling).toBe(scopeChip())
    expect(scopeChip()!.compareDocumentPosition(within(row).getByRole('combobox', { name: /Sort by/ })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // The rails wait in the ladder the chip opens.
    expect(rails()).toEqual({ category: false, brand: false })
    act(() => { scopeChip()!.click() })
    expect(rails()).toEqual({ category: true, brand: true })
  })

  /**
   * ⛔ THE TEACHER FORM'S DOOR FOLLOWS THE CHIP (owner, 2026-10-09: "first, so a phone shows it without a swipe"; in the strip
   * since the compact row left the phone, owner 2026-11-17 — ladder-compact-row.tsx TeacherDoorChip). Jobs carries it as
   * Teachers does (TEACHER_DOOR_CATEGORIES); no other feed does.
   */
  it('⛔ Jobs draws the one row with the teacher door right after the scope chip in the strip (owner 2026-11-17)', async () => {
    mountAt('/?category=jobs', DOOR_CATS)
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    oneRowDrawn()
    const toolbar = document.getElementById('explorer-toolbar')!
    const door = toolbar.querySelector<HTMLAnchorElement>('a[data-cross-link="teacher-profile"]')!
    expect(door).not.toBeNull()
    expect(scopeChip()!.nextElementSibling).toBe(door)
    expect(door.textContent).toBe('Create a teacher profile')
    // One door on the page — it is not drawn twice.
    expect(document.querySelectorAll('[data-cross-link^="teacher-profile"]')).toHaveLength(1)
    // …and before Sort, still on the first screen.
    expect(door.compareDocumentPosition(within(toolbar).getByRole('combobox', { name: /Sort by/ })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // It stays while the ladder is open — the row never slides under the thumb — and the rail is told to drop the plate's own
    // door, so one door is on screen (the commit gate, 2026-11-17).
    act(() => { scopeChip()!.click() })
    await waitFor(() => expect(scopeChip()!.getAttribute('aria-expanded')).toBe('true'))
    expect(toolbar.querySelector('[data-cross-link^="teacher-profile"]')).not.toBeNull()
    expect(screen.getByTestId('category-rail').hasAttribute('data-no-teacher-door')).toBe(true)
    // Not on a feed without the door.
    cleanup()
    mountAt('/?category=electronics', DOOR_CATS)
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(document.querySelector('[data-cross-link^="teacher-profile"]')).toBeNull()
  })

  it('⛔ words inside a category draw the one row (every phone feed one row, owner 2026-11-17): the title line for the words, "Electronics ⌄" in the strip', async () => {
    mountAt('/?q=phone&category=electronics')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    expect(compactRow()).toBeNull()
    oneRowDrawn()
    const title = document.querySelector<HTMLElement>('[data-ladder]')!.firstElementChild as HTMLElement
    expect(within(title).getByRole('heading', { level: 2 }).textContent).toBe('Results for “phone”')
    expect(document.querySelectorAll('h2').length).toBe(1)
    expect(scopeChip()!.textContent).toBe('Electronics')
    expect(scopeChip()!.className).toContain('pill-rest')
    const row = scopeChip()!.parentElement!
    expect(row.firstElementChild!.nextElementSibling).toBe(scopeChip())
  })

  /**
   * ⚠️ NOTHING FOCUSABLE IN A ROW NOBODY SEES (WCAG 2.4.7). A category feed's #results is sr-only on a phone (`oneRow`), and its
   * path "Electronics › Phones" used to draw the upper rung as a <Button>: a Tab stop with a clipped, invisible focus ring. The
   * rungs are words there (still read out, in the "Category" nav); the strip's category chip is the visible way up.
   */
  it('⛔ a category feed\'s sr-only results row holds its path as words — no button nobody sees; from sm the rung is a button again', async () => {
    const FOCUSABLE = 'a[href], button, input, select, textarea, [tabindex]:not([tabindex="-1"])'
    mountAt('/?category=electronics&subcategory=phones-tablets')
    await waitFor(() => expect(scopeChip()).not.toBeNull())
    const results = document.getElementById('results')!
    expect(results.className).toContain('max-sm:sr-only')
    const path = await within(results).findByRole('navigation', { name: 'Category' })
    expect(path.textContent).toContain('Electronics')
    expect(path.textContent).toContain('Phones')
    expect(results.querySelectorAll(FOCUSABLE)).toHaveLength(0)
    cleanup()
    viewport.desktop = true
    mountAt('/?category=electronics&subcategory=phones-tablets')
    const desk = document.getElementById('results')!
    await waitFor(() => expect(within(desk).getByRole('button', { name: 'Electronics' })).toBeTruthy())
    expect(desk.className).not.toContain('max-sm:sr-only')
  })

  it('a COLD load of a directed URL is not folded under the reader — the fold waits for their first change', async () => {
    // The ISR HTML is the unfiltered home and the URL's filters land after hydration; folding then
    // would move every result up ~220px with no input (measured: CLS 0.20 → 0.54 on /?category=…).
    window.history.replaceState({}, '', '/?q=phone')
    const el = (
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={CATS} initialListings={catalogue.slice(0, 12)} initialTotal={catalogue.length} />
      </QueryClientProvider>
    )
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = renderToString(el)
    let root: Root | null = null
    await act(async () => { root = hydrateRoot(container, el) })
    try {
      await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('q') === 'phone')).toBe(true))
      await new Promise((r) => setTimeout(r, 50))
      expect(folded()).toBe(false)
      expect(rails().category).toBe(true)
      // The reader narrows the feed (a condition, from the facet bar): now it folds, in that commit.
      act(() => { (h.facet.props as { setConditionFilter: (v: string) => void }).setConditionFilter('new') })
      // No category picked: the folded shape is the scope chip in the strip (`oneRow`).
      expect(folded()).toBe(true)
      expect(rails().category).toBe(false)
    } finally {
      act(() => { root?.unmount() })
      container.remove()
    }
  })

  /** A cold load the way the browser does it: the ISR HTML, the pre-paint script's marks, then hydration. */
  async function coldLoad(url: string, marks: string[], body: (foldLog: string[]) => Promise<void>) {
    window.history.replaceState({}, '', url)
    for (const m of marks) document.documentElement.setAttribute(m, '')
    // Every change of the fold mark, with whether the folded row was already in the DOM at that moment.
    const foldLog: string[] = []
    const mo = new MutationObserver(() => foldLog.push(`fold=${document.documentElement.hasAttribute('data-explorer-fold')} row=${folded()}`))
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['data-explorer-fold'] })
    const el = (
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={CATS} initialListings={catalogue.slice(0, 12)} initialTotal={catalogue.length} />
      </QueryClientProvider>
    )
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = renderToString(el)
    let root: Root | null = null
    await act(async () => { root = hydrateRoot(container, el) })
    try { await body(foldLog) } finally {
      mo.disconnect()
      act(() => { root?.unmount() })
      container.remove()
      for (const m of ['data-explorer-fold', 'data-explorer-directed']) document.documentElement.removeAttribute(m)
    }
  }

  it('⛔ a cold link the pre-paint script PAINTED folded (all21 #1, 2026-11-09): on a phone it folds at once, then drops the mark', async () => {
    await coldLoad('/?q=phone', ['data-explorer-fold', 'data-explorer-directed'], async (foldLog) => {
      // ⛔ The mark never leaves before the fold commits — a word search turns the explorer on one effect after its URL
      // applies, and dropping the mark in that frame showed the rails (review). Watched on every attribute change.
      // A word search with no category folds to the goods title line + the scope chip (`oneRow`), in that same commit.
      await waitFor(() => expect(scopeChip()).not.toBeNull())
      expect(document.querySelector('[data-ladder]')!.firstElementChild!.hasAttribute('data-results-title')).toBe(true)
      await waitFor(() => expect(foldLog).toEqual(['fold=false row=true']))
      expect(rails().category).toBe(false)
      // The space the CSS held is the row's now: the mark goes in the same commit (before paint).
      expect(document.documentElement.hasAttribute('data-explorer-fold')).toBe(false)
    })
  })

  it('⛔ a cold bare category link (owner, 2026-11-16, hub Q17): marked by the pre-paint script, it folds straight to the title line and the chip, and both marks go in that commit', async () => {
    try {
      await coldLoad('/?category=electronics', ['data-explorer-fold', 'data-explorer-directed', 'data-explorer-cat-row'], async (foldLog) => {
        await waitFor(() => expect(scopeChip()).not.toBeNull())
        expect(compactRow()).toBeNull()
        expect(document.querySelector('[data-ladder]')!.firstElementChild!.hasAttribute('data-results-title')).toBe(true)
        await waitFor(() => expect(foldLog).toEqual(['fold=false row=true']))
        expect(document.documentElement.hasAttribute('data-explorer-cat-row')).toBe(false)
      })
    } finally { document.documentElement.removeAttribute('data-explorer-cat-row') }
    // globals.css: under that mark the seed's results row leaves the box tree (as the answer's will) and the strip waits unseen,
    // its box kept, for the chip whose width only the explorer knows.
    const css = readFileSync(join(process.cwd(), 'src/app/globals.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
    expect(css).toMatch(/html\[data-explorer-fold\]\[data-explorer-cat-row\] #explorer-toolbar \{\s*visibility: hidden;\s*\}/)
    expect(css).toMatch(/html\[data-explorer-fold\]\[data-explorer-cat-row\] #results \{\s*position: absolute;/)
  })

  it('a stale link (a category this build does not know) still folds: the explorer keeps the URL\'s category, so the mark holds', async () => {
    await coldLoad('/?category=retired-slug', ['data-explorer-fold', 'data-explorer-directed'], async () => {
      // A bare category feed folds to the title line and the chip (`oneRow`; a category feed since 2026-11-16).
      await waitFor(() => expect(scopeChip()).not.toBeNull())
      expect(rails().category).toBe(false)
      expect(document.documentElement.hasAttribute('data-explorer-fold')).toBe(false)
    })
  })

  it('a mark the explorer does not bear out (the URL reads undirected) goes with the mask, and the rails stay', async () => {
    await coldLoad('/', ['data-explorer-fold', 'data-explorer-directed'], async () => {
      await waitFor(() => expect(document.documentElement.hasAttribute('data-explorer-fold')).toBe(false))
      expect(compactRow()).toBeNull()
      expect(rails().category).toBe(true)
    })
  })

  it('a desktop with the mark keeps the cold rule — nothing was reserved there, so it never folds under the reader', async () => {
    viewport.desktop = true
    const release = holdAll() // no answer lands before the first checks, however slow the machine
    await coldLoad('/?q=phone', ['data-explorer-fold', 'data-explorer-directed'], async () => {
      // Not armed here, so the mark goes in the hydration commit itself — before any answer lands: a window narrowed to
      // phone width then keeps its rails (review r4).
      expect(document.documentElement.hasAttribute('data-explorer-fold')).toBe(false)
      expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(true)
      release()
      await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('q') === 'phone')).toBe(true))
      await new Promise((r) => setTimeout(r, 50))
      expect(compactRow()).toBeNull()
      expect(rails().category).toBe(true)
    })
  })

  it('desktop keeps the full rails when directed', async () => {
    viewport.desktop = true
    mountAt('/?category=electronics')
    await waitFor(() => expect(rails().brand).toBe(true))
    expect(rails().category).toBe(true)
    expect(compactRow()).toBeNull()
  })

  it('a free-text search on "All" draws no brand directory, on desktop too (E-RESULTS)', async () => {
    viewport.desktop = true
    mountAt('/?q=honda')
    // The ladder folds into the strip's "All categories" chip on a desktop word search too (25 Dec 2026): one row, no category chips.
    await waitFor(() => expect(document.querySelector('#explorer-toolbar [data-scope-chip]')).not.toBeNull())
    expect(compactRow()).toBeNull()
    expect(rails().brand).toBe(false)
  })

  it('a desktop browse keeps the full rail: only a word search folds it', async () => {
    viewport.desktop = true
    mountAt('/?category=electronics')
    await waitFor(() => expect(rails().category).toBe(true))
    expect(compactRow()).toBeNull()
  })
})

describe('a client-side mount starts where the URL is (E-BACK)', () => {
  it('never renders the ISR seed under a directed URL — skeleton, then the answer', async () => {
    // The reader was on the feed before (an explorer committed in this document), left it, and came
    // back to a directed URL: the client-side mount the seed is for (see `explorerCommitted`).
    mount(newClient()).unmount()
    const seed = Array.from({ length: 12 }, (_, i) => row(`seed${i}`))
    window.history.replaceState({}, '', '/?q=phone')
    const seen = new Set<string>()
    const record = () => cardIds().forEach((id) => id && seen.add(id))
    const observer = new MutationObserver(record)
    observer.observe(document.body, { childList: true, subtree: true })
    const release = holdAll()
    mount(newClient(), { initialListings: seed, initialTotal: 999 })
    record()
    // Before the answer: no rows at all, twelve placeholders, and no count (not the seed's 999, not 0).
    expect(cardIds()).toHaveLength(0)
    expect(document.querySelectorAll('[data-slot="skeleton"]').length).toBeGreaterThan(0)
    expect(document.querySelector('[data-slot="result-line"] p[aria-live="polite"]')?.textContent ?? '').not.toMatch(/\d/)
    // The first request already carries the URL's words (no request for the unfiltered feed).
    await waitFor(() => expect(listingsRequests().length).toBeGreaterThan(0))
    expect(listingsRequests()[0].searchParams.get('q')).toBe('phone')
    release()
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    observer.disconnect()
    expect([...seen].some((id) => id.startsWith('seed'))).toBe(false)
  })

  it('a mount from router.push does not read the page being LEFT (history is written after render)', async () => {
    // Review, 2026-09-29: Next writes history in its router's useInsertionEffect, AFTER the render that
    // runs useState initialisers — so a pushed mount rendered while `location` was still the previous
    // page, and a storefront's `?q=` seeded (and fetched) the home. This stands in for Next's
    // HistoryUpdater: the target URL lands in the commit, before any layout or passive effect.
    mount(newClient()).unmount()
    window.history.replaceState({}, '', '/s/some-shop?q=foo')
    h.nav.pathname = '/' // the router's target, as usePathname() reads it during the pushed render
    function HistoryUpdater() {
      React.useInsertionEffect(() => { window.history.pushState({}, '', '/?category=rentals') }, [])
      return null
    }
    render(
      <QueryClientProvider client={newClient()}>
        <HistoryUpdater />
        <ListingsExplorer categories={[]} initialListings={[]} initialTotal={0} />
      </QueryClientProvider>,
    )
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('category') === 'rentals')).toBe(true))
    expect(listingsRequests().filter((u) => u.searchParams.get('q') === 'foo')).toEqual([])
  })

  it('the document\'s FIRST explorer, client-rendered (hydration recovery), is not seeded from the URL', async () => {
    // No explorer has committed yet (reset per test), so this plain render stands for React's
    // recovery render of a failed hydration: it must start where the server HTML did — on the seed —
    // and take the URL after mount, exactly like the cold path (the seeded variant measured CLS 1.1).
    const seed = Array.from({ length: 12 }, (_, i) => row(`seed${i}`))
    window.history.replaceState({}, '', '/?q=phone')
    const release = holdAll()
    mount(newClient(), { initialListings: seed, initialTotal: 999 })
    expect(cardIds()).toHaveLength(12)
    expect(cardIds().every((id) => id?.startsWith('seed'))).toBe(true)
    // …and the URL still reaches the fetcher once mounted.
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('q') === 'phone')).toBe(true))
    release()
  })

  it.each([
    ['/?category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26', 'line', 'Galaxy S26'],
    ['/?category=rentals&province=79&homes=1', 'homes', '1'],
    ['/vi?category=electronics&subcategory=phones-tablets&priceMin=150000&priceMax=1500000', 'priceMax', '1500000'],
  ])('sends the requested filters first even when the server feed is stale at %s', async (url, key, value) => {
    window.history.replaceState({}, '', url)
    const seed = catalogue.slice(0, 12)
    const rootEl = (client: QueryClient) => (
      <QueryClientProvider client={client}>
        <ListingsExplorer categories={[]} initialListings={seed} initialTotal={catalogue.length} initialFetchedAt={Date.now() - 120_000} />
      </QueryClientProvider>
    )
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = renderToString(rootEl(newClient()))
    const errors: unknown[] = []
    let root: Root | null = null
    try {
      await act(async () => { root = hydrateRoot(container, rootEl(newClient()), { onRecoverableError: (e) => errors.push(e) }) })
      await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get(key) === value)).toBe(true))
      expect(errors).toEqual([])
      expect(listingsRequests()[0].searchParams.get(key)).toBe(value)
    } finally {
      act(() => root?.unmount())
      container.remove()
    }
  })

  it('a cold load (hydration) still renders the seed and takes the URL after mount', async () => {
    window.history.replaceState({}, '', '/?q=phone')
    const seed = catalogue.slice(0, 12)
    const el = (
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={[]} initialListings={seed} initialTotal={catalogue.length} />
      </QueryClientProvider>
    )
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = renderToString(el)
    // The server HTML is the unfiltered seed — hydrating it must not mismatch.
    expect(container.querySelectorAll('[data-testid="card"]')).toHaveLength(12)
    const errors: unknown[] = []
    let root: Root | null = null
    await act(async () => { root = hydrateRoot(container, el, { onRecoverableError: (e) => errors.push(e) }) })
    try {
      expect(errors).toEqual([])
      await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('q') === 'phone')).toBe(true))
    } finally {
      act(() => root?.unmount())
      container.remove()
    }
  })
})

describe('the tab and the outline name a directed feed (E-TITLE)', () => {
  it('titles a search with its words and count, and hands the base title back on the logo reset', async () => {
    document.title = `${SITE_NAME} - Trusted Expat Marketplace in Vietnam`
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(document.title).toBe(`“phone” · 30 listings | ${SITE_NAME}`))
    expect(screen.getByRole('heading', { level: 2, name: 'Results for “phone”' })).toBeTruthy()
    act(() => { window.dispatchEvent(new Event('eno:reset-home')) })
    await waitFor(() => expect(document.title).toBe(`${SITE_NAME} - Trusted Expat Marketplace in Vietnam`))
  })

  it('never overwrites a title it did not write (the next page\'s, on the way out)', async () => {
    document.title = `${SITE_NAME} - Trusted Expat Marketplace in Vietnam`
    window.history.replaceState({}, '', '/?q=phone')
    const view = mount(newClient())
    await waitFor(() => expect(document.title).toBe(`“phone” · 30 listings | ${SITE_NAME}`))
    document.title = `Some listing | ${SITE_NAME}` // Next titled the destination before our cleanup ran
    await new Promise((r) => setTimeout(r, 0)) // the late-title watch sees it: not the base, so left alone
    expect(document.title).toBe(`Some listing | ${SITE_NAME}`)
    view.unmount()
    expect(document.title).toBe(`Some listing | ${SITE_NAME}`)
  })

  // Sweep 2026-10-22: on a cold deep link React mounts the streamed metadata <title> AFTER the explorer titled the tab,
  // rewriting it to the page's own title. The watch puts ours back — only over exactly that base, once.
  it('puts its title back when React\'s late metadata mount rewrites the tab to the base title', async () => {
    const BASE = `${SITE_NAME} - Trusted Expat Marketplace in Vietnam`
    document.title = BASE
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(document.title).toBe(`“phone” · 30 listings | ${SITE_NAME}`))
    const el = document.head.querySelector('title')!
    el.textContent = BASE // what React's hoisted <title> mount does to the text node
    await waitFor(() => expect(document.title).toBe(`“phone” · 30 listings | ${SITE_NAME}`))
    // Once per mount: a later base title is not fought, even after the effect runs again.
    el.textContent = BASE
    await new Promise((r) => setTimeout(r, 0))
    expect(document.title).toBe(BASE)
  })
})

describe('the home heading names the order the feed is in (E-SORT)', () => {
  it('reads "Recommended" in the default order and "Latest listings" under Newest', async () => {
    mount(newClient(), { initialListings: catalogue.slice(0, 12), initialTotal: catalogue.length })
    expect(screen.getByRole('heading', { level: 2, name: 'Recommended' })).toBeTruthy()
    act(() => { screen.getByRole('tab', { name: 'Newest' }).click() })
    await waitFor(() => expect(screen.getByRole('heading', { level: 2, name: 'Latest listings' })).toBeTruthy())
  })
})

describe('a zero-result search is answered for its likely spelling, and says so (S-RECALL)', () => {
  it('opts in with spell=1, shows "Showing results for", and "Search instead" asks the typed words', async () => {
    window.history.replaceState({}, '', '/?q=iphnoe')
    mount(newClient())
    // The live region is on the page BEFORE the answer, empty: a region inserted already holding its
    // text is not announced on several screen-reader/browser pairs.
    const status = screen.getByRole('status')
    expect(status.textContent).toBe('')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(listingsRequests().every((u) => u.searchParams.get('spell') === '1')).toBe(true)
    expect(screen.getByRole('status')).toBe(status) // the same node: its content changed, it was not re-mounted
    expect(status.textContent).toContain('Showing results for iphone')
    // The outline and the tab name the words the grid answers.
    expect(screen.getByRole('heading', { level: 2, name: 'Results for “iphone”' })).toBeTruthy()

    act(() => { screen.getByRole('button', { name: 'Search instead for “iphnoe”' }).click() })
    await waitFor(() => expect(screen.getByText('No results for “iphnoe”')).toBeTruthy())
    const illustration = document.querySelector('img[src^="/mascots/search.webp?v="]')
    expect(illustration?.getAttribute('alt')).toBe('')
    expect(illustration?.closest('[aria-hidden="true"]')?.classList.contains('h-16')).toBe(true)
    expect(listingsRequests().at(-1)!.searchParams.has('spell')).toBe(false)
    expect(status.isConnected).toBe(true)
    expect(status.textContent).toBe('')
    // Popular searches rescue it — without the typo itself, whatever its case.
    await waitFor(() => expect(screen.getByText('Popular searches')).toBeTruthy())
    expect(screen.getByRole('button', { name: 'iphone' })).toBeTruthy()
    expect(screen.getByRole('button', { name: 'honda' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Iphnoe' })).toBeNull()
  })

  it('the line arrives in the SAME commit as the corrected rows — never rows without it', async () => {
    // A regression guard, not a fix for a seen defect: the line's effect runs in the same flush as the
    // rows' sync effect, so they commit together (and the grid's deferred copy lands after both).
    // Proven able to fail: moving the line one extra effect later makes this red (2026-09-29).
    window.history.replaceState({}, '', '/?q=iphnoe')
    const torn: number[] = []
    const observer = new MutationObserver(() => {
      const said = document.querySelector('[data-slot="spell-correction"]')?.textContent ?? ''
      if (cardIds().length > 0 && !said.includes('Showing results for')) torn.push(cardIds().length)
    })
    observer.observe(document.body, { childList: true, subtree: true, characterData: true })
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('Showing results for iphone'))
    observer.disconnect()
    expect(torn).toEqual([])
  })

  it('"Search instead" keeps the line while the corrected cards are still on screen — it leaves WITH them', async () => {
    // Review, 2026-09-29: the line was gated on the REQUEST (`spellOn`), so the tap dropped it while
    // `placeholderData` kept the corrected cards on screen for the whole literal round trip.
    window.history.replaceState({}, '', '/?q=iphnoe')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('Showing results for iphone'))
    // Every frame on the way: corrected cards never without the line, and the line never over the
    // literal empty state.
    const torn: string[] = []
    const observer = new MutationObserver(() => {
      const said = (document.querySelector('[data-slot="spell-correction"]')?.textContent ?? '').includes('Showing results for iphone')
      if (cardIds().length > 0 && !said) torn.push(`${cardIds().length} cards, no line`)
      if (said && screen.queryByText('No results for “iphnoe”')) torn.push('line over the empty state')
    })
    observer.observe(document.body, { childList: true, subtree: true, characterData: true })
    const release = holdAll()
    act(() => { screen.getByRole('button', { name: 'Search instead for “iphnoe”' }).click() })
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('q') === 'iphnoe' && !u.searchParams.has('spell'))).toBe(true))
    // The literal answer is in flight: the corrected cards are still drawn, so the sentence is too.
    expect(cardIds()).toHaveLength(12)
    expect(screen.getByRole('status').textContent).toContain('Showing results for iphone')
    release()
    await waitFor(() => expect(screen.getByText('No results for “iphnoe”')).toBeTruthy())
    await waitFor(() => expect(screen.getByRole('status').textContent).toBe(''))
    observer.disconnect()
    expect(torn).toEqual([])
  })

  it('the price histogram asks for the word the FEED answered — never a spelling decision of its own', async () => {
    // Review, 2026-09-29: the histogram sent `spell=1` and was corrected from its own zero, which drops
    // the price band and the semantic set — so the slider could describe another word than the grid.
    window.history.replaceState({}, '', '/?q=iphnoe')
    mount(newClient())
    await waitFor(() => expect(screen.getByRole('status').textContent).toContain('Showing results for iphone'))
    const corrected = new URLSearchParams(h.facet.props?.histogramQuery as string)
    expect(corrected.get('q')).toBe('iphone')
    expect(corrected.has('spell')).toBe(false)
    expect(corrected.get('histogram')).toBe('1')
    act(() => { screen.getByRole('button', { name: 'Search instead for “iphnoe”' }).click() })
    await waitFor(() => expect(screen.getByText('No results for “iphnoe”')).toBeTruthy())
    await waitFor(() => expect(new URLSearchParams(h.facet.props?.histogramQuery as string).get('q')).toBe('iphnoe'))
    expect(new URLSearchParams(h.facet.props?.histogramQuery as string).has('spell')).toBe(false)
  })

  it('the literal answer and the corrected one are two cache entries', async () => {
    const client = newClient()
    window.history.replaceState({}, '', '/?q=iphnoe')
    mount(client)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    act(() => { screen.getByRole('button', { name: 'Search instead for “iphnoe”' }).click() })
    await waitFor(() => expect(screen.getByText('No results for “iphnoe”')).toBeTruthy())
    const spells = client.getQueryCache().findAll({ queryKey: ['listings'] }).map((q) => (q.queryKey[1] as { spell: boolean }).spell)
    expect(spells).toEqual(expect.arrayContaining([true, false]))
  })
})

describe('a short, complete answer ends on a recovery rail (E-ZERO)', () => {
  it('1–7 results: the trending rail follows the grid', async () => {
    catalogue = catalogue.slice(0, 3)
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(3))
    expect(screen.getByTestId('for-you-recovery')).toBeTruthy()
  })

  it('8 or more results, or a storefront: no recovery rail', async () => {
    window.history.replaceState({}, '', '/?q=phone')
    const view = mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(screen.queryByTestId('for-you-recovery')).toBeNull()
    view.unmount()

    catalogue = catalogue.slice(0, 3)
    mount(newClient(), { sellerId: 'shop-1' })
    await waitFor(() => expect(cardIds()).toHaveLength(3))
    expect(screen.queryByTestId('for-you-recovery')).toBeNull()
  })
})

describe('the feed holds a screen, so a short answer never pulls the footer into view (UI climb 2026-11-10)', () => {
  const holds = () => document.getElementById('listings')!.className.split(' ').includes('min-h-svh')
  it('a short marketplace answer holds it; the map and a storefront do not', async () => {
    catalogue = catalogue.slice(0, 2)
    window.history.replaceState({}, '', '/?q=phone')
    let view = mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(2))
    expect(holds()).toBe(true)
    // Batch 66: below sm the floor ends at the screen's foot — the section starts 4.5rem down (header + <main>'s top padding).
    expect(document.getElementById('listings')!.className.split(' ')).toContain('max-sm:min-h-[calc(100svh-4.5rem)]')
    view.unmount()

    window.history.replaceState({}, '', '/?q=phone&view=map')
    view = mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(2))
    expect(holds()).toBe(false)
    view.unmount()

    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient(), { sellerId: 'shop-1' })
    await waitFor(() => expect(cardIds()).toHaveLength(2))
    expect(holds()).toBe(false)
  })
})

/**
 * E-SSR phase 1 (2026-09-29): a cold deep link's ISR seed is masked by `html[data-explorer-directed]`
 * (set by the home layout's pre-paint script) until the grid draws the URL's own answer — and while it
 * is, the count announces nothing and the masked cards take no taps.
 */
describe('a cold directed deep link waits for its own answer behind the mask (E-SSR)', () => {
  async function hydrateAt(search: string, masked: boolean) {
    window.history.replaceState({}, '', search)
    if (masked) document.documentElement.setAttribute('data-explorer-directed', '')
    const seed = Array.from({ length: 12 }, (_, i) => row(`seed${i}`))
    const el = (
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={[]} initialListings={seed} initialTotal={999} />
      </QueryClientProvider>
    )
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = renderToString(el)
    const errors: unknown[] = []
    let root: Root | null = null
    await act(async () => { root = hydrateRoot(container, el, { onRecoverableError: (e) => errors.push(e) }) })
    return { container, errors, unmount: () => { act(() => root?.unmount()); container.remove() } }
  }
  const count = (c: Element) => c.querySelector('[data-slot="result-line"] p[aria-live="polite"]')?.textContent ?? ''
  afterEach(() => { document.documentElement.removeAttribute('data-explorer-directed') })

  it.each([
    '/?category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26',
    '/?category=rentals&province=79&homes=1',
    '/vi?category=electronics&subcategory=phones-tablets&priceMin=150000&priceMax=1500000',
  ])('keeps unrelated cards inert on a push to %s until the requested page is drawn', async (url) => {
    window.history.replaceState({}, '', '/guides')
    h.nav.pathname = url.split('?')[0]
    const release = holdAll()
    const seed = Array.from({ length: 12 }, (_, i) => row(`seed${i}`))
    function HistoryUpdater() {
      React.useInsertionEffect(() => { window.history.pushState({}, '', url) }, [])
      return null
    }
    const v = render(
      <QueryClientProvider client={newClient()}>
        <HistoryUpdater />
        <ListingsExplorer categories={[]} initialListings={seed} initialTotal={999} />
      </QueryClientProvider>,
    )
    const grid = () => v.container.querySelector('.feed-grid')!.parentElement!.parentElement!
    try {
      await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.has('category'))).toBe(true))
      expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(true)
      expect(grid().hasAttribute('inert')).toBe(true)
      release()
      await waitFor(() => expect(cardIds().some((id) => id && !id.startsWith('seed'))).toBe(true))
      await waitFor(() => expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(false))
      await waitFor(() => expect(grid().hasAttribute('inert')).toBe(false))
    } finally {
      release()
      v.unmount()
      document.documentElement.removeAttribute('data-explorer-directed')
    }
  })

  it('holds the mask and blocks taps on the seed until the answer lands', async () => {
    // ⛔ THE 12 s "TAKING LONGER" TIMER IS DISARMED HERE: two of this file's 5 s waits in a row can reach it, and it
    // replaces the grid this test looks at. Picked out by its delay AND its callback (the `next/dynamic` probe above
    // reads a function's source the same way); every other timer runs as normal. What it does has its own tests below.
    const realSetTimeout = globalThis.setTimeout
    const ceilings: number[] = []
    const timers = vi.spyOn(globalThis, 'setTimeout').mockImplementation(((fn: (...a: unknown[]) => void, ms?: number, ...rest: unknown[]) => {
      if (ms === 12_000 && String(fn).includes('setLateFor')) { ceilings.push(ms); return realSetTimeout(() => {}, 0) }
      return realSetTimeout(fn, ms, ...rest)
    }) as unknown as typeof setTimeout)
    const release = holdAll()
    const v = await hydrateAt('/?q=phone', true)
    try {
      // The ceiling was armed, and disarmed: if its delay ever changes, this fails rather than letting the timer back in.
      expect(ceilings).toHaveLength(1)
      expect(v.errors).toEqual([])
      await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('q') === 'phone')).toBe(true))
      expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(true)
      // The seed's count stays in place (so its row keeps its height) — the mask's `visibility: hidden`
      // is what takes it off the screen and out of the accessibility tree.
      expect(count(v.container)).toMatch(/999/)
      const grid = v.container.querySelector('.feed-grid')!.parentElement!.parentElement!
      expect(grid.hasAttribute('inert')).toBe(true)
      // The URL's words skipped the 150ms debounce: no request for anything but "phone" was needed.
      expect(listingsRequests().every((u) => u.searchParams.get('q') === 'phone')).toBe(true)
      release()
      await waitFor(() => expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(false))
      expect(count(v.container)).toMatch(/^30\b/)
      // The effect that lifts the mask drops the attribute itself and `inert` through the render its
      // setSeedMasked(false) schedules, so a check landing between the two read a still-inert grid
      // (1 run in 21 under load). Taps come back; that is the assertion, not the frame they come back in.
      await waitFor(() => expect(v.container.querySelector('.feed-grid')!.parentElement!.parentElement!.hasAttribute('inert')).toBe(false))
    } finally {
      v.unmount()
      timers.mockRestore() // (the file's afterEach restores it too, should hydrateAt itself throw)
    }
  })

  /**
   * ⛔ AFTER 12 s WITHOUT AN ANSWER THE READER GETS A WAY ON, NEVER THE SEED (A02, 2026-12-15). The ceiling used to lift
   * the mask whatever had happened, which made twelve unrelated listings tappable under the link's own filters.
   */
  describe('12 s without an answer', () => {
    /** Runs the explorer's own 12 s timer on demand; every other timer is real. */
    function lateTimer() {
      const real = globalThis.setTimeout
      const armed: (() => void)[] = []
      vi.spyOn(globalThis, 'setTimeout').mockImplementation(((fn: (...a: unknown[]) => void, ms?: number, ...rest: unknown[]) => {
        if (ms === 12_000 && String(fn).includes('setLateFor')) { armed.push(() => fn()); return real(() => {}, 0) }
        return real(fn, ms, ...rest)
      }) as unknown as typeof setTimeout)
      return { armed, fire: () => act(() => { armed[armed.length - 1]() }) }
    }
    const lateText = () => screen.queryByText('This is taking longer than usual.')

    it('a cold link: the seed stays masked and gives way to Try again and All listings; a late answer still lands', async () => {
      const late = lateTimer()
      const release = holdAll()
      const v = await hydrateAt('/?category=electronics&subcategory=phones-tablets&brand=samsung&line=Galaxy+S26', true)
      try {
        await waitFor(() => expect(late.armed.length).toBeGreaterThan(0))
        expect(lateText()).toBeNull()
        late.fire()
        expect(lateText()).not.toBeNull()
        expect(lateText()!.closest('[role="status"]')).not.toBeNull()
        // Not one of the seed's cards is on the page, for a finger or a keyboard.
        expect(cardIds()).toEqual([])
        expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(true)
        expect(screen.getByRole('button', { name: 'Try again' })).not.toBeNull()
        expect(screen.getByRole('button', { name: 'All listings' })).not.toBeNull()
        release()
        await waitFor(() => expect(cardIds()[0]).toBe('r0'))
        expect(lateText()).toBeNull()
        await waitFor(() => expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(false))
      } finally { release(); v.unmount() }
    })

    it('"Try again" really asks again while the first request still hangs', async () => {
      const late = lateTimer()
      holdAll() // never released: a request that will not end
      const v = await hydrateAt('/?q=phone', true)
      try {
        await waitFor(() => expect(late.armed.length).toBeGreaterThan(0))
        late.fire()
        const before = listingsRequests().length
        gate = null // the network is back for whatever is asked next
        await act(async () => { screen.getByRole('button', { name: 'Try again' }).click() })
        await waitFor(() => expect(cardIds()[0]).toBe('r0'))
        expect(listingsRequests().length).toBe(before + 1)
        expect(listingsRequests().at(-1)!.searchParams.get('q')).toBe('phone')
        await waitFor(() => expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(false))
      } finally { v.unmount() }
    })

    it('"All listings" clears the filters: the home feed is back, unmasked and tappable', async () => {
      const late = lateTimer()
      holdAll()
      const v = await hydrateAt('/?category=electronics&brand=samsung', true)
      try {
        await waitFor(() => expect(late.armed.length).toBeGreaterThan(0))
        late.fire()
        await act(async () => { screen.getByRole('button', { name: 'All listings' }).click() })
        await waitFor(() => expect(window.location.search).toBe(''))
        await waitFor(() => expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(false))
        await waitFor(() => expect(cardIds()[0]).toBe('seed0'))
        expect(v.container.querySelector('.feed-grid')!.parentElement!.parentElement!.hasAttribute('inert')).toBe(false)
      } finally { v.unmount() }
    })

    it('a filter changed on the page, offline: the old rows give way too, and the answer lands on reconnect', async () => {
      window.history.replaceState({}, '', '/?category=electronics')
      mount(newClient())
      await waitFor(() => expect(cardIds()).toHaveLength(12))
      const late = lateTimer()
      act(() => { onlineManager.setOnline(false) })
      act(() => { window.history.pushState({}, '', '/?category=electronics&brand=samsung'); window.dispatchEvent(new PopStateEvent('popstate')) })
      await waitFor(() => expect(late.armed.length).toBeGreaterThan(0))
      late.fire()
      expect(lateText()).not.toBeNull()
      expect(cardIds()).toEqual([])
      act(() => { onlineManager.setOnline(true) })
      await waitFor(() => expect(cardIds()[0]).toBe('r0'))
      expect(lateText()).toBeNull()
    })
  })

  /** The pre-paint script's own net (15 s, the page never hydrated) also keeps the seed masked: the server's HTML carries the way on. */
  it('the server renders the never-hydrated way on, and hydration takes it away', async () => {
    const html = renderToString(
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={[]} initialListings={[row('seed0')]} initialTotal={999} />
      </QueryClientProvider>,
    )
    const doc = new DOMParser().parseFromString(html, 'text/html')
    const net = doc.querySelector('[data-late-net]')!
    expect(net).not.toBeNull()
    // Plain links: this address again, and the home page. No script runs in this state.
    expect([...net.querySelectorAll('a')].map((a) => a.getAttribute('href'))).toEqual(['', '/'])
    const css = readFileSync('src/app/globals.css', 'utf8')
    expect(css).toMatch(/\[data-late-net\] \{\s*display: none;\s*\}/)
    expect(css).toMatch(/html\[data-explorer-directed="late"\] \[data-late-net\] \{\s*display: block;\s*\}/)
    expect(css).toMatch(/html\[data-explorer-directed="late"\] #listings \.feed-grid \{\s*display: none;\s*\}/)
    // Masked cards take no pointer either: the photo box stays `visible` for its placeholder colour, inside the card's click area.
    expect(css).toMatch(/html\[data-explorer-directed\] #listings \.feed-grid \{\s*pointer-events: none;\s*\}/)
    const v = await hydrateAt('/?q=phone', true)
    try {
      expect(v.errors).toEqual([])
      await waitFor(() => expect(v.container.querySelector('[data-late-net]')).toBeNull())
    } finally { v.unmount() }
  })

  it('an unmarked cold load is untouched: the count is the seed\'s until its own answer', async () => {
    const v = await hydrateAt('/', false)
    try {
      expect(count(v.container)).toMatch(/999/)
      expect(document.documentElement.hasAttribute('data-explorer-directed')).toBe(false)
    } finally {
      v.unmount()
    }
  })

  /**
   * ⛔ ON A PHONE THE SEED'S RESULTS ROW IS THE ANSWER'S ONE LINE UNDER THE MASK (speed wave 3, c1). globals.css takes the
   * seed row's result line out of the box tree while the mask is up (and keeps the row to one line): wrapped onto a second
   * line it made the row 58px, and the directed row's 44 then moved the first screen up 14px (one entry with the query
   * chip: 0.0999 on /?q=iphone at 390×844). That is only safe while the line paints nothing under the mask, and while the
   * row stops being the home row (`data-home-row`, which the rules key on) in the commit that draws the directed one-line row.
   */
  it('⛔ the seed row\'s line that the mask removes holds only the hidden count, and the rule ends with the commit that directs the row', async () => {
    const css = readFileSync('src/app/globals.css', 'utf8')
    const masked = String.raw`html\[data-explorer-directed\] #results\[data-home-row\]`
    expect(css).toMatch(new RegExp(String.raw`@media \(width < 40rem\) \{\s*` +
      String.raw`${masked} \{\s*flex-wrap: nowrap;\s*\}\s*` +
      String.raw`${masked} > \[data-feed-heading\] \{\s*flex-shrink: 1;\s*\}\s*` +
      String.raw`${masked} > \[data-slot="result-line"\] \{\s*display: none;\s*\}\s*\}`))
    window.history.replaceState({}, '', '/?q=phone')
    document.documentElement.setAttribute('data-explorer-directed', '')
    const el = (
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={[]} initialListings={Array.from({ length: 12 }, (_, i) => row(`seed${i}`))} initialTotal={999} />
      </QueryClientProvider>
    )
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = renderToString(el)
    // The ISR row the first paint lays out: the line is the row's own child, and all it holds is the count (masked).
    const line = container.querySelector('#results[data-home-row] > [data-slot="result-line"]')
    expect(line).not.toBeNull()
    const countEl = line!.querySelector('p[aria-live]')
    expect(countEl?.textContent).toMatch(/999/)
    expect([...line!.querySelectorAll('*')].every((e) => e === countEl || e.contains(countEl))).toBe(true)
    // Every change of the row's mark, with what the row held at that moment.
    const results = container.querySelector('#results')!
    const seen: string[] = []
    const mo = new MutationObserver(() => seen.push(
      `home=${results.hasAttribute('data-home-row')} heading=${results.querySelector('[data-feed-heading] h2')?.className} ` +
      `oneLine=${results.querySelector('[data-view-cluster]')!.className.includes('max-sm:order-5')}`,
    ))
    mo.observe(results, { attributes: true, attributeFilter: ['data-home-row'] })
    let root: Root | null = null
    await act(async () => { root = hydrateRoot(container, el) })
    try {
      await waitFor(() => expect(results.hasAttribute('data-home-row')).toBe(false))
      expect(seen).toEqual(['home=false heading=sr-only oneLine=true'])
      expect(results.querySelector(':scope > [data-slot="result-line"]')).not.toBeNull()
    } finally {
      mo.disconnect()
      act(() => { root?.unmount() })
      container.remove()
    }
  })
})

/**
 * ⛔ ROWS THAT ANSWER OTHER FILTERS TAKE NO TAPS (A02, 2026-12-15). They were inert only across a category or subcategory
 * change; a brand, price, area or search change left the previous rows dimmed but live, so a tap inside the wait opened a
 * listing the filters on screen do not match. A new ORDER of the same set keeps its rows live: every one of them still matches.
 */
describe('old rows are inert while the new filters load', () => {
  const grid = () => document.querySelector('.feed-grid')!.parentElement!.parentElement!
  /** The first rows are up AND live: the mask over a cold link's placeholders comes off one commit after the cards are in the grid. */
  const firstRowsLive = async () => {
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await waitFor(() => expect(grid().hasAttribute('inert')).toBe(false))
  }
  it('a narrower filter in the same category: inert until its own rows land', async () => {
    window.history.replaceState({}, '', '/?category=electronics')
    mount(newClient())
    await firstRowsLive()
    const release = holdAll()
    act(() => { window.history.pushState({}, '', '/?category=electronics&brand=samsung&priceMax=5000000'); window.dispatchEvent(new PopStateEvent('popstate')) })
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('brand') === 'samsung')).toBe(true))
    expect(grid().hasAttribute('inert')).toBe(true)
    expect(grid().className).toContain('pointer-events-none')
    expect(grid().className).toContain('opacity-70')
    release()
    await waitFor(() => expect(grid().hasAttribute('inert')).toBe(false))
  })
  it('after a search that found nothing, the next filter loads: it does not say "no listings" before its answer', async () => {
    catalogue = []
    window.history.replaceState({}, '', '/?category=electronics&brand=nokia')
    mount(newClient())
    await screen.findByText(/No listings match/)
    catalogue = Array.from({ length: 30 }, (_, i) => row(`r${i}`))
    const release = holdAll()
    act(() => { window.history.pushState({}, '', '/?category=electronics&brand=samsung'); window.dispatchEvent(new PopStateEvent('popstate')) })
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('brand') === 'samsung')).toBe(true))
    expect(screen.queryByText(/No listings match/)).toBeNull()
    release()
    await waitFor(() => expect(cardIds()).toHaveLength(12))
  })
  it('a new order of the same rows keeps them live', async () => {
    window.history.replaceState({}, '', '/?category=electronics')
    mount(newClient())
    await firstRowsLive()
    const release = holdAll()
    act(() => { window.history.pushState({}, '', '/?category=electronics&sort=price-low'); window.dispatchEvent(new PopStateEvent('popstate')) })
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('sort') === 'price-low')).toBe(true))
    expect(grid().hasAttribute('inert')).toBe(false)
    release()
  })
  it('the next page of one feed never freezes the rows above it, seeded home included', async () => {
    const seed = Array.from({ length: 12 }, (_, i) => row(`r${i}`))
    window.history.replaceState({}, '', '/?category=electronics')
    const v = mount(newClient(), { initialListings: seed, initialTotal: 30 })
    await firstRowsLive()
    const release = holdAll()
    scrollToSentinel()
    await waitFor(() => expect(listingsRequests().some((u) => u.searchParams.get('offset') === '12')).toBe(true))
    expect(grid().hasAttribute('inert')).toBe(false)
    release()
    v.unmount()
  })
})

describe('the view is URL state (E-VIEWS)', () => {
  it('List view writes ?view=compact; Grid, the default, removes it', async () => {
    // The four view toggles are the sm-and-up control (a phone's search picks its view in the title line's circle).
    viewport.desktop = true
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    act(() => { screen.getByRole('button', { name: 'List view' }).click() })
    await waitFor(() => expect(new URLSearchParams(window.location.search).get('view')).toBe('compact'))
    act(() => { screen.getByRole('button', { name: 'Grid view' }).click() })
    await waitFor(() => expect(new URLSearchParams(window.location.search).has('view')).toBe(false))
    expect(new URLSearchParams(window.location.search).get('q')).toBe('phone')
  })

  it('asks for videos in the feed on screen, not the whole site', async () => {
    window.history.replaceState({}, '', '/?category=rentals')
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      mount(newClient())
      await act(async () => { vi.advanceTimersByTime(11_000) })
    } finally {
      vi.useRealTimers()
    }
    await waitFor(() => expect(requests.some((u) => u.searchParams.has('hasVideo'))).toBe(true))
    const probe = requests.find((u) => u.searchParams.has('hasVideo'))!
    expect(probe.searchParams.get('category')).toBe('rentals')
    expect(probe.searchParams.get('facets')).toBe('0')
    // A FIXED plain sort (review, 2026-09-29): with none the route took its default, and a worded feed
    // then ran the relevance ranker's 900-row candidate read to answer limit=1. 'recent' is an ORDER BY.
    expect(probe.searchParams.get('sort')).toBe('recent')
  })
})

describe('an applied custom filter reads as the taxonomy names it (E-ACTIVE)', () => {
  it('"2 BR" and "Size 30–80 m²", never the state keys', async () => {
    window.history.replaceState({}, '', '/?category=rentals&subcategory=apartment-rental&attr_bedrooms=2&range_areaM2=30-80')
    mount(newClient())
    await waitFor(() => expect(cardIds().length).toBeGreaterThan(0))
    // The chips' list, wherever the width puts it: the phone's filter row here (PhoneFilterChips), the result line from sm.
    const chips = await screen.findByRole('list', { name: 'Filters' })
    await waitFor(() => expect(chips.textContent).toContain('Size 30–80 m²'))
    expect(chips.textContent).toContain('2 BR')
    expect(chips.textContent).not.toMatch(/bedrooms:|areaM2/)
  })
})

describe('on a phone the applied chips lead the filter row, and the results row is one line (owner, 2026-11-10)', () => {
  it('phone: the chips sit in the filter row, Clear all first; the result line holds none, and the view pill follows the count', async () => {
    window.history.replaceState({}, '', '/?category=rentals&subcategory=apartment-rental&attr_bedrooms=2&range_areaM2=30-80')
    mount(newClient())
    const chips = await screen.findByRole('list', { name: 'Filters' })
    expect(chips.hasAttribute('data-phone-chips')).toBe(true)
    expect(document.querySelector('[data-slot="result-line"] [role="list"]')).toBeNull()
    // Clear all (two applied filters) comes before the chips, in the same row.
    const clear = screen.getByRole('button', { name: 'Clear all' })
    expect(clear.compareDocumentPosition(chips) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    // ⛔ A bare category feed opens like the goods search (owner, 2026-11-16, hub Q17 — `oneRow`): the view pick is the strip's
    // first chip, so the results row (sr-only) holds no view cluster.
    await waitFor(() => expect(document.querySelector('#explorer-toolbar [data-scope-chip]')).not.toBeNull())
    expect(document.querySelector('[data-view-cluster]')).toBeNull()
    expect(within(document.getElementById('explorer-toolbar')!).getByRole('combobox', { name: /View/ })).toBeTruthy()
  })
  it('⛔ phone, words inside a category (every phone feed one row, owner 2026-11-17): the view circle leads the strip, then the chip, then the applied chips', async () => {
    window.history.replaceState({}, '', '/?q=studio&category=rentals&subcategory=apartment-rental&attr_bedrooms=2&range_areaM2=30-80')
    mount(newClient())
    const chips = await screen.findByRole('list', { name: 'Filters' })
    const scope = await waitFor(() => {
      const el = document.querySelector<HTMLElement>('#explorer-toolbar [data-scope-chip]')
      expect(el).not.toBeNull()
      return el!
    })
    // The deepest rung names the chip (the taxonomy's "Apartment"); the results row (sr-only) holds no view cluster.
    expect(scope.textContent).toBe('Apartment')
    expect(document.querySelector('[data-view-cluster]')).toBeNull()
    expect(document.getElementById('results')!.className).toContain('max-sm:sr-only')
    const row = scope.parentElement!
    expect(row.firstElementChild!.contains(within(row).getByRole('combobox', { name: /View/ }))).toBe(true)
    // Once the listings and their map are in, the floated Map's host follows the circle: `max-sm:contents`, no box of its own on a phone (listings-explorer.tsx
    // ViewChoices), so the chip is still the next thing seen. Whether the listings arrive before this look is timing: CI saw the host twice (2026-12-09).
    let next = row.firstElementChild!.nextElementSibling as HTMLElement | null
    if (next?.classList.contains('group/mapfloat')) { expect(next.classList.contains('max-sm:contents')).toBe(true); next = next.nextElementSibling as HTMLElement | null }
    expect(next).toBe(scope)
    expect(scope.compareDocumentPosition(chips) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })
  it('from sm: the chips stay on the result line, as before', async () => {
    viewport.desktop = true
    window.history.replaceState({}, '', '/?category=rentals&subcategory=apartment-rental&attr_bedrooms=2&range_areaM2=30-80')
    mount(newClient())
    const chips = await screen.findByRole('list', { name: 'Filters' })
    expect(chips.closest('[data-slot="result-line"]')).not.toBeNull()
    expect(document.querySelector('[data-phone-chips]')).toBeNull()
  })
})

describe('the facet bar is handed the feed\'s count and a panel signal (E-FILTER-SHEET)', () => {
  it('passes the deferred result count and a stable onPanelOpenChange', async () => {
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(h.facet.props?.resultCount).toBe(30))
    expect(typeof h.facet.props?.onPanelOpenChange).toBe('function')
    expect(h.facet.props).not.toHaveProperty('setActiveSubcategory')
  })
})

describe('the storefront\'s H1 is the shop\'s, and "Skip to listings" has somewhere to land (ST-HEADER, D-KEYBOARD)', () => {
  it('draws the site-name H1 only when not seller-scoped', async () => {
    const a = mount(newClient())
    expect(document.querySelectorAll('h1')).toHaveLength(1)
    a.unmount()
    mount(newClient(), { sellerId: 'shop-1' })
    expect(document.querySelectorAll('h1')).toHaveLength(0)
  })

  it('the results row is a focus target', () => {
    mount(newClient())
    const target = document.getElementById('results')!
    expect(target.getAttribute('tabindex')).toBe('-1')
    expect(target.closest('#listings')).not.toBeNull()
  })
})

describe('a tile links to the PUBLIC page on both sides of the lang rewrite (E-TILES)', () => {
  /**
   * The home is ISR-prerendered as `/en` / `/vi` and served at `/` (src/proxy.ts), so the build render's
   * `usePathname()` is the internal path while the browser's is public. React keeps a server attribute
   * through hydration, so whatever href the SERVER wrote is the one a ctrl-click or a crawler follows —
   * and the proxy 404s every public `/en…`. Rendered here exactly like that: server string under the
   * internal path, hydrated under the public one.
   */
  async function prerenderThenHydrate(internal: string, publicPath: string) {
    window.history.replaceState({}, '', publicPath)
    const el = (
      <QueryClientProvider client={newClient()}>
        <ListingsExplorer categories={[]} initialListings={[]} initialTotal={0} />
      </QueryClientProvider>
    )
    h.nav.pathname = internal
    const html = renderToString(el)
    h.nav.pathname = publicPath
    const container = document.body.appendChild(document.createElement('div'))
    container.innerHTML = html
    let root: Root | null = null
    await act(async () => { root = hydrateRoot(container, el, { onRecoverableError: () => {} }) })
    const href = (id: string) => container.querySelector(`[data-testid="${id}"]`)!.getAttribute('href')
    return { html, href, unmount: () => { act(() => root?.unmount()); container.remove() } }
  }

  it.each(['/en', '/vi'])('the home prerendered as %s writes /c/… and /?…, never the internal path', async (internal) => {
    const v = await prerenderThenHydrate(internal, '/')
    try {
      expect(v.html).not.toMatch(/href="\/(en|vi)[?/"]/)
      // A bare category on the marketplace home links its hub (Seobility audit, 2026-11-23): `/?category=x` is canonical `/`.
      expect(v.href('tile-category')).toBe('/c/rentals')
      expect(v.href('tile-intent')).toBe('/?type=free')
      // Only a BARE category has a hub: a deeper step keeps the filtered feed's query.
      expect(v.href('tile-sub')).toBe('/?category=rentals&subcategory=apartments')
      expect(v.href('tile-clear')).toBe('/')
    } finally {
      v.unmount()
    }
  })

  /**
   * ⛔ A1-LANG (home-14): the Vietnamese home is `/vi`, whose path is `/` too once the variant is stripped,
   * so its tiles wrote the plain `/?category=…` — the English-pinned home — and a ctrl-click or a crawler
   * left Vietnamese. They write the `/vi` twin now, on both sides of hydration. A storefront's never do:
   * a shop's host has no pilot, and a `/vi` tile there would leave the shop it filters.
   */
  it('the Vietnamese home (/vi) writes /vi/c/… and /vi?…, prerendered and hydrated — a storefront keeps /?…', async () => {
    pilot.on = true
    h.language.lang = 'vi'
    try {
      const v = await prerenderThenHydrate('/vi', '/vi')
      try {
        expect(v.href('tile-category')).toBe('/vi/c/rentals')
        expect(v.href('tile-intent')).toBe('/vi?type=free')
        expect(v.href('tile-clear')).toBe('/vi')
      } finally {
        v.unmount()
      }
      window.history.replaceState({}, '', '/')
      h.nav.pathname = '/'
      mount(newClient(), { sellerId: 'shop-1' })
      expect(screen.getByTestId('tile-category').getAttribute('href')).toBe('/?category=rentals')
      expect(screen.getByTestId('tile-clear').getAttribute('href')).toBe('/')
    } finally {
      pilot.on = false
      h.language.lang = 'en'
    }
  })

  it('a per-request render already reads / — and writes the same hrefs as the prerender', async () => {
    const v = await prerenderThenHydrate('/', '/')
    try {
      expect(v.href('tile-category')).toBe('/c/rentals')
      expect(v.href('tile-clear')).toBe('/')
    } finally {
      v.unmount()
    }
  })
})

describe('a grid cell warms its listing on keyboard focus, not on a tap\'s focus (hydration-06)', () => {
  /**
   * Focus `el` for real, with the browser's answer to `:focus-visible` fixed: true is a keyboard Tab, false a tap
   * (Chromium focuses a tapped link or button; the cell's touchstart has warmed it already). Every other selector gets
   * jsdom's own answer.
   */
  function focusAs(el: HTMLElement, visible: boolean) {
    const real = Element.prototype.matches
    const spy = vi.spyOn(Element.prototype, 'matches').mockImplementation(function (this: Element, selector: string) {
      return selector === ':focus-visible' ? visible : real.call(this, selector)
    })
    try { act(() => { el.focus() }) } finally { spy.mockRestore() }
  }

  it('a tap\'s focus inside the cell does not prefetch the listing; a keyboard Tab does', async () => {
    // Ids of this test's own: warm-listing.ts dedupes a route for five minutes, page-wide.
    catalogue = Array.from({ length: 12 }, (_, i) => row(`fv${i}`))
    const prefetch = vi.spyOn(h.router, 'prefetch')
    window.history.replaceState({}, '', '/?q=phone')
    mount(newClient())
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    const cardOf = (id: string) => screen.getAllByTestId('card').find((c) => c.getAttribute('data-id') === id)!
    expect(cardOf('fv0').closest('[data-feed-card]')?.getAttribute('data-feed-card')).toBe('fv0')
    focusAs(cardOf('fv0'), false)
    focusAs(cardOf('fv1'), true)
    // The harness router's prefetch is typed `() => void`, so its recorded calls are read as plain arrays.
    const warmed = prefetch.mock.calls.map((args: unknown[]) => args[0])
    expect(warmed).not.toContain('/listings/fv0')
    expect(warmed).toContain('/listings/fv1')
  })
})
