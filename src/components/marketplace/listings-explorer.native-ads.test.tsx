// @vitest-environment jsdom
/**
 * ⛔ GOOGLE'S IN-FEED ADS IN THE FEED (owner, 2026-11-30: "like in feed ad where user scrolls ads look like normal product in grid
 * view adapt ads for each view type and no more than 1 ad per 10 products scrolled" → a 2-card-wide native ad card;
 * src/lib/adsense.ts feedNativeLayout, listings-explorer.tsx `gridGoogleAds`), through the REAL explorer
 * (listings-explorer.rentals-wide.test.tsx's harness). The slot itself is a marker here (adsense-slot.test.tsx pins it):
 * what is pinned is WHERE the explorer puts it, and which products wait for the next page.
 *   · grid: page one unchanged, one native ROW after it, then from product 24 blocks of a native CARD and ten products,
 *     only complete blocks while more pages come (E-ORPHAN), everything at the feed's end;
 *   · list: a native row after every ten rows;
 *   · map, video, storefronts, the Services feed, the licence aisles, visa searches: none.
 */
import React from 'react'
import { act, cleanup, configure, render, screen, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { SerializedCategory, SerializedListingCard } from '@/lib/types'
import { installFakeIntersectionObserver } from '@/test/fake-intersection-observer'
import { __resetBackToCloseForTests } from '@/lib/back-to-close'
import { __resetAreaCachesForTests } from '@/lib/vn-areas'

configure({ asyncUtilTimeout: 5_000 })
vi.setConfig({ testTimeout: 60_000 })

const h = vi.hoisted(() => {
  const router = { push: () => {}, prefetch: () => {}, replace: () => {}, refresh: () => {}, back: () => {} }
  const tr = (en: string) => en
  const language = { lang: 'en', t: (k: string) => k, tr, setLang: () => {} }
  const auth = { user: null, profile: null, loading: false, openSignIn: () => {} }
  /** useGoogleAdCells' answer (false: an app web view that never registered with Google). */
  const ads = { on: true }
  return { router, language, auth, ads }
})

vi.mock('next/navigation', () => ({
  useRouter: () => h.router,
  usePathname: () => '/',
  useSearchParams: () => new URLSearchParams(window.location.search),
}))
vi.mock('next/dynamic', () => ({
  default: () => function Dyn({ listing }: { listing?: SerializedListingCard }) {
    return listing ? <div data-testid="row" data-id={listing.id} /> : null
  },
}))
vi.mock('@/context/language-context', () => ({
  useLanguage: () => h.language,
  useTr: (s: string) => s,
  Tr: ({ text }: { text?: string | null }) => <>{text}</>,
}))
vi.mock('@/context/auth-context', () => ({ useAuth: () => h.auth }))
vi.mock('@/hooks/use-dashboard', () => ({ useDashboard: () => ({ dash: null, refresh: () => {}, loading: false, error: null, fresh: true }) }))
vi.mock('@/lib/analytics', () => ({ trackSearch: () => {} }))
vi.mock('./listing-card', () => ({
  ListingCard: function ListingCard({ listing }: { listing: SerializedListingCard }) {
    return <button type="button" data-testid="card" data-id={listing.id}>{listing.title}</button>
  },
}))
vi.mock('./adsense-slot', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./adsense-slot')>()),
  AdSenseSlot: ({ kind, shape, className }: { kind: string; shape?: string; className?: string }) => (
    <aside data-testid="gad" data-kind={kind} data-shape={shape} className={className} />
  ),
  useGoogleAdCells: () => h.ads.on,
}))
vi.mock('./compact-listing-row', () => ({ CompactListingRow: () => null }))
vi.mock('./category-rail', () => ({ CategoryRail: () => null }))
vi.mock('./capture-card', () => ({ CaptureCard: () => <div data-testid="capture" className="col-span-full" /> }))
vi.mock('./brand-rail', () => ({ BrandRail: () => null }))
vi.mock('./for-you-rail', () => ({ ForYouRail: () => null }))
vi.mock('./recently-viewed-rail', () => ({ RecentlyViewedRail: () => null }))
vi.mock('./business-rail', () => ({ BusinessRail: () => null }))
vi.mock('./trending-searches', () => ({ TrendingSearches: () => null }))
vi.mock('./ai-concierge', () => ({ AISearchButton: () => null }))

import { ListingsExplorer, __resetExplorerCommittedForTests } from './listings-explorer'
import { NATIVE_CARD_SLOT, NATIVE_ROW_SLOT } from './adsense-slot'

// ─── A fake /api/listings ────────────────────────────────────────────────────────────────────────
const row = (id: string, category: string, extra: Record<string, unknown> = {}): SerializedListingCard =>
  ({
    id, title: `${category} #${id}`, titleVi: null, price: 1_000_000, location: 'Ho Chi Minh City', district: 'District 1',
    postedAt: '2026-09-01T00:00:00.000Z', contactCount: 0, category: { slug: category, name: category }, sellerId: `s-${id}`, ...extra,
  } as unknown as SerializedListingCard)

/** 90 products: pages of 12, the last one 6 (offset 84). */
const TOTAL = 90
const SETS: Record<string, SerializedListingCard[]> = {
  electronics: Array.from({ length: TOTAL }, (_, i) => row(`el-${i}`, 'electronics')),
  services: Array.from({ length: TOTAL }, (_, i) => row(`sv-${i}`, 'services')),
  /** What a visa search answers (any category): ids `vq-`. */
  visa: Array.from({ length: TOTAL }, (_, i) => row(`vq-${i}`, 'services', { subcategory: 'visa-legal', subcategorySlug: 'visa-legal' })),
}

function answer(url: URL) {
  const set = url.searchParams.get('q') ? SETS.visa : SETS[url.searchParams.get('category') ?? 'electronics'] ?? SETS.electronics
  const offset = Number(url.searchParams.get('offset') ?? 0)
  const limit = Number(url.searchParams.get('limit') ?? 12)
  return { listings: set.slice(offset, offset + limit), total: set.length, offset, limit, subcategoryCounts: {}, categoryTotal: set.length, facets: {} }
}
/** While set, every /api/listings answer waits for `release()` — the rows on screen stay the previous answer's. */
let hold: Promise<void> | null = null
function holdAnswers(): () => Promise<void> {
  let release!: () => void
  hold = new Promise<void>((r) => { release = r })
  return async () => { hold = null; await act(async () => { release() }) }
}
function stubFetch() {
  vi.stubGlobal('fetch', vi.fn(async (u: string) => {
    const url = new URL(u, 'https://eno.vn')
    if (hold && url.pathname === '/api/listings') await hold
    const body = url.pathname === '/api/listings' ? answer(url) : {}
    return { ok: true, status: 200, json: async () => body } as Response
  }))
}

let io: ReturnType<typeof installFakeIntersectionObserver>
function installDomStubs() {
  io = installFakeIntersectionObserver()
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false }))
  window.scrollTo = (() => {}) as typeof window.scrollTo
  window.scrollBy = (() => {}) as typeof window.scrollBy
  Element.prototype.scrollIntoView = () => {}
}

const CATEGORIES = [
  { id: 'c3', slug: 'electronics', name: 'Electronics', nameVi: 'Điện tử', icon: 'Smartphone' },
  { id: 'c4', slug: 'services', name: 'Services', nameVi: 'Dịch vụ', icon: 'Wrench' },
] as unknown as SerializedCategory[]

const client = () => new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 30_000, refetchOnWindowFocus: false } } })
function mountAt(url: string, props: Record<string, unknown> = {}) {
  window.history.pushState({ __NA: true }, '', url)
  return render(
    <QueryClientProvider client={client()}>
      <ListingsExplorer categories={CATEGORIES} initialListings={[]} initialTotal={0} initialFetchedAt={Date.now()} {...props} />
    </QueryClientProvider>,
  )
}
const cardIds = () => screen.queryAllByTestId('card').map((c) => c.getAttribute('data-id'))
const rowIds = () => screen.queryAllByTestId('row').map((c) => c.getAttribute('data-id'))

/**
 * The grid's children as a word: P a product cell, C a native card, R a native row, X another full-width row (the guest
 * row), S a reserved cell. The grid is the parent of the first card's cell.
 */
function gridWord(): string {
  const grid = screen.getAllByTestId('card')[0].closest('[data-feed-card]')!.parentElement!
  return [...grid.children].map((el) => {
    if (el.hasAttribute('data-feed-card')) return 'P'
    if (el.hasAttribute('data-feed-skeleton')) return 'S'
    if (el.hasAttribute('data-feed-skeleton-ad')) return 'A'
    if (el.getAttribute('data-testid') === 'gad') return el.getAttribute('data-shape') === 'card' ? 'C' : 'R'
    if (el.getAttribute('data-testid') === 'capture') return 'X'
    return el.className.includes('sr-only') ? '' : '?'
  }).join('')
}
const P = (n: number) => 'P'.repeat(n)
/** Scroll to the bottom once and wait for the page that brings the products to `loaded` rows (drawn: `drawn`). */
async function nextPage(drawn: number) {
  io.scrollToSentinel()
  await waitFor(() => expect(cardIds()).toHaveLength(drawn))
  await waitFor(() => expect(document.querySelector('[data-feed-skeleton]')).toBeNull())
}

/** Another address in the same document (a category tap, Back): the explorer re-reads it on popstate. */
const go = (url: string) => act(() => { window.history.replaceState(window.history.state, '', url); window.dispatchEvent(new PopStateEvent('popstate')) })

beforeEach(() => {
  hold = null
  h.ads.on = true
  __resetExplorerCommittedForTests()
  __resetBackToCloseForTests()
  __resetAreaCachesForTests()
  sessionStorage.clear()
  installDomStubs()
  stubFetch()
})
afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  window.history.replaceState({}, '', '/')
})

describe('the grid (owner 2026-11-30: a 2-card-wide native card, no more than 1 ad per 10 products)', () => {
  it('page one as before + the native row; page two no ad; then card + ten products, holding the rest until the next page', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(gridWord()).toBe(`${P(12)}XR`)
    const rowAd = screen.getAllByTestId('gad')[0]
    expect([rowAd.getAttribute('data-kind'), rowAd.getAttribute('data-shape')]).toEqual(['native', 'row'])
    expect(rowAd.className).toContain('col-span-full')

    await nextPage(24) // page 2: products 12–23, no ad
    expect(gridWord()).toBe(`${P(12)}XR${P(12)}`)

    await nextPage(34) // page 3 (36 loaded): the first block — card + 24..33; 34 and 35 wait
    expect(gridWord()).toBe(`${P(12)}XR${P(12)}C${P(10)}`)
    expect(cardIds().at(-1)).toBe('el-33')
    const card = screen.getAllByTestId('gad')[1]
    expect([card.getAttribute('data-kind'), card.getAttribute('data-shape')]).toEqual(['native', 'card'])
    expect(card.className.split(' ')).toEqual(expect.arrayContaining(['col-span-full', 'sm:col-span-2']))
    // The card sits right before product 24.
    expect(card.nextElementSibling?.getAttribute('data-feed-card')).toBe('el-24')

    await nextPage(44) // page 4 (48 loaded): 4 wait
    expect(gridWord()).toBe(`${P(12)}XR${P(12)}C${P(10)}C${P(10)}`)
    expect(cardIds()).toEqual(SETS.electronics.slice(0, 44).map((l) => l.id)) // in order, none skipped
  })

  it('the cards keep their elements as pages arrive (keyed by block, never by a card)', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await nextPage(24)
    await nextPage(34)
    const first = screen.getAllByTestId('gad')[1]
    await nextPage(44)
    expect(screen.getAllByTestId('gad')[1]).toBe(first)
  })

  it('⛔ while the next page is on its way, its reserve is the block it will draw: ONE card placeholder of the card\'s size, then ten cells', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await nextPage(24)
    await nextPage(34)
    const release = holdAnswers()
    io.scrollToSentinel()
    await waitFor(() => expect(document.querySelector('[data-feed-skeleton]')).not.toBeNull())
    // 34 drawn + 2 held; the 12 rows on their way complete one more block (card + 10, 4 held): its card is reserved as one
    // placeholder at the block's start, never as two product cells (the rentals phone grid: two tall square cells).
    const reserved = gridWord()
    expect(reserved).toBe(`${P(12)}XR${P(12)}C${P(10)}A${'S'.repeat(10)}`)
    const placeholder = document.querySelector('[data-feed-skeleton-ad]')!
    const realCard = screen.getAllByTestId('gad').find((el) => el.getAttribute('data-shape') === 'card')!
    // The real card's grid classes (the slot adds NATIVE_CARD_SLOT itself — adsense-slot.test pins it), and its height classes.
    expect(placeholder.className.split(' ')).toEqual(expect.arrayContaining([...realCard.className.split(' '), ...NATIVE_CARD_SLOT.split(' ')]))
    expect(realCard.className).toBe('col-span-full sm:col-span-2')
    await release()
    await waitFor(() => expect(cardIds()).toHaveLength(44))
    // Every placeholder became what it stood for, in its place: the card where the card placeholder was.
    expect(gridWord()).toBe(reserved.replace('A', 'C').replace(/S/g, 'P'))
  })

  it('a page that completes two blocks reserves both cards (24 cells), each at its block\'s start', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    for (const n of [24, 34, 44, 54, 64]) await nextPage(n) // 72 loaded, 8 held
    const release = holdAnswers()
    io.scrollToSentinel()
    await waitFor(() => expect(document.querySelector('[data-feed-skeleton]')).not.toBeNull())
    const reserved = gridWord()
    expect(reserved.slice(reserved.indexOf('A'))).toBe(`A${'S'.repeat(10)}A${'S'.repeat(10)}`)
    await release()
    await waitFor(() => expect(cardIds()).toHaveLength(84))
    expect(gridWord()).toBe(reserved.replace(/A/g, 'C').replace(/S/g, 'P'))
  })

  it('at the end of the feed every product is drawn; the last six get no card of their own', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    for (const n of [24, 34, 44, 54, 64, 84]) await nextPage(n) // 36→34, 48→44, 60→54, 72→64, 84→84
    await nextPage(TOTAL) // the last page (6): everything
    expect(gridWord()).toBe(`${P(12)}XR${P(12)}${`C${P(10)}`.repeat(6)}${P(6)}`)
    expect(cardIds()).toEqual(SETS.electronics.map((l) => l.id))
  })

  it('without Google here (an app that never registered with it): no ad cells, every product drawn as before', async () => {
    h.ads.on = false
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await nextPage(24)
    await nextPage(36)
    expect(gridWord()).toBe(`${P(12)}X${P(24)}`)
  })
})

describe('the list view: a native row after every ten rows', () => {
  it('after rows 10, 20, 30…', async () => {
    mountAt('/?category=electronics&view=compact')
    await waitFor(() => expect(rowIds()).toHaveLength(12))
    io.scrollToSentinel()
    await waitFor(() => expect(rowIds()).toHaveLength(24))
    io.scrollToSentinel()
    await waitFor(() => expect(rowIds()).toHaveLength(36))
    const list = screen.getAllByTestId('row')[0].closest('[data-feed-card]')!.parentElement!
    const word = [...list.children].map((el) => (el.hasAttribute('data-feed-card') ? 'r' : el.getAttribute('data-testid') === 'gad' ? 'R' : el.hasAttribute('data-feed-skeleton') ? 'S' : '?')).join('')
    expect(word.replace(/S+$/, '')).toBe(`${'r'.repeat(10)}R${'r'.repeat(10)}R${'r'.repeat(10)}R${'r'.repeat(6)}`)
    for (const ad of screen.getAllByTestId('gad')) {
      expect([ad.getAttribute('data-kind'), ad.getAttribute('data-shape')]).toEqual(['native', 'row'])
      expect(ad.className).toContain('col-span-full')
    }
    expect(screen.queryAllByTestId('card')).toHaveLength(0)
  })
})

describe('⛔ the list\'s reserve holds the native rows the next page brings (commit gate 2026-11-30: no CLS when it lands)', () => {
  const listWord = () => {
    const list = screen.getAllByTestId('row')[0].closest('[data-feed-card]')!.parentElement!
    return [...list.children].map((el) => (el.hasAttribute('data-feed-card') ? 'r' : el.getAttribute('data-testid') === 'gad' ? 'R'
      : el.hasAttribute('data-feed-skeleton') ? 's' : el.hasAttribute('data-feed-skeleton-ad') ? 'A' : '?')).join('')
  }
  it('rows 24→36: the reserve is 12 rows with a native-row reserve after its sixth, exactly where the ad lands', async () => {
    mountAt('/?category=electronics&view=compact')
    await waitFor(() => expect(rowIds()).toHaveLength(12))
    io.scrollToSentinel()
    await waitFor(() => expect(rowIds()).toHaveLength(24))
    await waitFor(() => expect(document.querySelector('[data-feed-skeleton]')).toBeNull())
    const release = holdAnswers()
    io.scrollToSentinel()
    await waitFor(() => expect(document.querySelector('[data-feed-skeleton]')).not.toBeNull())
    const reserved = listWord()
    expect(reserved).toBe(`${'r'.repeat(10)}R${'r'.repeat(10)}R${'r'.repeat(4)}${'s'.repeat(6)}A${'s'.repeat(6)}`)
    // The reserved ad row is the native row's own height.
    const reserve = document.querySelector('[data-feed-skeleton-ad]')!
    expect(reserve.className.split(' ')).toEqual(expect.arrayContaining(['col-span-full', ...NATIVE_ROW_SLOT.split(' ')]))
    await release()
    await waitFor(() => expect(rowIds()).toHaveLength(36))
    const landed = listWord()
    // Every reserved cell became a row, every reserved ad row became an ad row, in the same places.
    expect(landed).toBe(reserved.replace(/s/g, 'r').replace(/A/g, 'R'))
  })
  it('no reserved ad rows where the list has no ads', async () => {
    mountAt('/?category=services&view=compact')
    await waitFor(() => expect(rowIds()).toHaveLength(12))
    const release = holdAnswers()
    io.scrollToSentinel()
    await waitFor(() => expect(document.querySelector('[data-feed-skeleton]')).not.toBeNull())
    expect(document.querySelector('[data-feed-skeleton-ad]')).toBeNull()
    await release()
  })
})

describe('⛔ the exclusions follow the rows ON SCREEN, not the feed asked for (commit gate 2026-11-30)', () => {
  /** Every moment the document shows a Google ad beside rows of an excluded feed, caught as it is drawn. */
  function watchAdsBeside(prefix: string) {
    const seen: string[] = []
    const scan = () => {
      if (!document.querySelector('[data-testid="gad"]')) return
      const bad = cardIds().find((id) => id?.startsWith(prefix))
      if (bad) seen.push(bad)
    }
    const mo = new MutationObserver(scan)
    mo.observe(document.body, { childList: true, subtree: true, attributes: true })
    return { seen, stop: () => mo.disconnect() }
  }

  it.each([
    ['out of Services', '/?category=services', 'sv-', '/?category=electronics'],
    ['out of the e-Visa aisle', '/?category=services&subcategory=visa-legal', 'sv-', '/?category=electronics'],
    ['out of a visa search', '/?category=electronics&q=visa', 'vq-', '/?category=electronics'],
  ])('%s: no ad while its rows are still drawn; the next feed\'s ads once its answer is', async (_name, from, prefix, to) => {
    mountAt(from)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(cardIds()[0]?.startsWith(prefix)).toBe(true)
    const watch = watchAdsBeside(prefix)
    const release = holdAnswers()
    await go(to)
    // The asked feed is allowed now, but the excluded feed's rows are what is on screen.
    await act(async () => { await new Promise((r) => setTimeout(r, 400)) })
    expect(cardIds()[0]?.startsWith(prefix)).toBe(true)
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
    await release()
    await waitFor(() => expect(cardIds()[0]).toBe('el-0'))
    await waitFor(() => expect(screen.queryAllByTestId('gad')).toHaveLength(1)) // the native row after page one
    watch.stop()
    expect(watch.seen).toEqual([])
  })

  it('into an excluded feed: the ads go at once, before its answer is drawn', async () => {
    mountAt('/?category=electronics')
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(screen.queryAllByTestId('gad')).toHaveLength(1)
    const release = holdAnswers()
    await go('/?category=services')
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
    await release()
    await waitFor(() => expect(cardIds()[0]).toBe('sv-0'))
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
  })
})

describe('never there', () => {
  it.each([['the map', '/?category=electronics&view=map'], ['the video feed', '/?category=electronics&view=video']])('in %s view', async (_name, url) => {
    mountAt(url)
    await act(async () => { await new Promise((r) => setTimeout(r, 300)) })
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
  })

  it.each([
    ['the Services feed', '/?category=services'],
    ['the e-Visa aisle', '/?category=services&subcategory=visa-legal'],
    ['a visa search', '/?q=visa'],
    ['a Vietnamese permit search', '/?q=gi%E1%BA%A5y%20ph%C3%A9p'],
    // Article 14 (Quy chế v11): no ads on searches for legal services either (commit gate 2026-11-30).
    ['a legal-services search', '/?q=legal%20services'],
    ['a Vietnamese legal search', '/?q=d%E1%BB%8Bch%20v%E1%BB%A5%20ph%C3%A1p%20l%C3%BD'],
    ['a residence-card search', '/?q=th%E1%BA%BB%20t%E1%BA%A1m%20tr%C3%BA'],
    // Any search whose answer holds an e-Visa / Legal & permits row (the fixture answers every `q` with visa-legal rows).
    ['a search no word list knows', '/?q=attorney'],
  ])('in %s', async (_name, url) => {
    mountAt(url)
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    await nextPage(24)
    await nextPage(36)
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
    expect(gridWord()).toBe(`${P(12)}X${P(24)}`)
  })

  it('on a storefront', async () => {
    mountAt('/?category=electronics', { sellerId: 'shop-1', categories: [] })
    await waitFor(() => expect(cardIds()).toHaveLength(12))
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
  })

  it('in the list view of an excluded feed', async () => {
    mountAt('/?category=services&view=compact')
    await waitFor(() => expect(rowIds()).toHaveLength(12))
    expect(screen.queryAllByTestId('gad')).toHaveLength(0)
  })
})
