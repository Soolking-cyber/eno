// @vitest-environment jsdom
import * as React from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render, screen } from '@testing-library/react'
import type { SerializedListingCard } from '@/lib/types'

/**
 * Consent v2 (`p`, Personalization) and the home rails: Trending renders from the server seed whatever the consent and
 * never sends the visitor's on-device history anywhere; the separate For you rail and the Recently viewed rail render
 * nothing at all (no empty section) without `p`. With `p` on, the history reaches /api/recommendations from For you only.
 */

// The first test pays the cold import of the rails + LanguageProvider. It failed once under the full
// suite's parallel load (2026-10-01) while passing in isolation every time, so it gets the same kind of
// headroom privacy/page.test.tsx gives its re-imports.
vi.setConfig({ testTimeout: 30_000 })

vi.mock('next/navigation', () => ({ useRouter: () => ({ push: vi.fn() }), usePathname: () => '/' }))
// The card is a landmine-grade component with its own suites; the rails only need a stand-in.
vi.mock('./listing-card', () => ({ ListingCard: ({ listing }: { listing: { title: string } }) => <div data-testid="card">{listing.title}</div> }))

function memoryStorage(seed: Record<string, string> = {}): Storage {
  const map = new Map(Object.entries(seed))
  return {
    get length() { return map.size },
    key: (i: number) => [...map.keys()][i] ?? null,
    getItem: (k: string) => (map.has(k) ? map.get(k)! : null),
    setItem: (k: string, v: string) => { map.set(k, String(v)) },
    removeItem: (k: string) => { map.delete(k) },
    clear: () => { map.clear() },
  } as Storage
}

const card = (id: string) => ({ id, title: `Listing ${id}` }) as unknown as SerializedListingCard
const SEED = ['a', 'b', 'c', 'd'].map(card)
const HISTORY = {
  'eno:viewed': JSON.stringify([{ c: 'phones', b: 'apple' }]),
  'eno:viewed_ids': JSON.stringify(['x1', 'x2', 'x3']),
  'eno:recent_searches': JSON.stringify(['iphone 15']),
}

let fetchMock: ReturnType<typeof vi.fn>

beforeEach(() => {
  // The Shelf's scroll arrows measure their scroller; jsdom has no ResizeObserver.
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
  fetchMock = vi.fn(async () => ({ ok: true, json: async () => ({ listings: ['p', 'q', 'r'].map(card), personalized: true }) }))
  vi.stubGlobal('fetch', fetchMock)
  document.cookie.split(';').forEach((c) => { document.cookie = `${c.split('=')[0].trim()}=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/` })
})
afterEach(() => { cleanup(); vi.unstubAllGlobals() })

async function mount(node: React.ReactNode) {
  const { LanguageProvider } = await import('@/context/language-context')
  render(<LanguageProvider>{node}</LanguageProvider>)
  await act(async () => { await Promise.resolve() })
}

describe('Trending with Personalization OFF', () => {
  it('⛔ shows the seeded Trending rail and sends no history (no fetch at all for a seeded, signal-less visitor)', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY)) // a history left on the device from before
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail initial={SEED} />)
    expect(screen.getByText('Trending now')).toBeTruthy()
    expect(screen.getAllByTestId('card')).toHaveLength(4)
    expect(fetchMock).not.toHaveBeenCalled()
  })
})

const TRENDING = ['t1', 't2', 't3'].map(card)
const PERSONAL = ['p1', 'p2', 'p3'].map(card)
const recoCalls = () => fetchMock.mock.calls.map((c) => String(c[0])).filter((u) => u.startsWith('/api/recommendations'))
const grant = async () => (await import('@/lib/consent')).setConsent({ p: true, a: false, d: false }, { surface: 'banner', action: 'save', locale: 'en' })
const withdraw = async () => {
  const { setConsent } = await import('@/lib/consent')
  await act(async () => { setConsent({ p: false, a: false, d: false }, { surface: 'settings', action: 'save', locale: 'en' }) })
  await act(async () => { await Promise.resolve() })
}
const titles = () => screen.getAllByTestId('card').map((n) => n.textContent)
const settle = async () => { await act(async () => { for (let i = 0; i < 6; i++) await Promise.resolve() }) }

/**
 * ⛔ TRENDING NEVER CHANGES ON THE CLIENT (owner, 2026-11-30: "the trending jump still annoying make it trending and for you
 * page move below so it appears only for one who have info of prev website interaction", "desktop and mobile i dont need any
 * gittery swap actions on home page all smooth"). It used to become "For you" in place after load — the jump.
 */
describe('Trending (the default rail) — never swapped', () => {
  it('⛔ seeded, Personalization ON and a history on the device: still "Trending now", the seed, and no request at all', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    await grant()
    fetchMock.mockClear()
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail initial={SEED} />)
    await settle()
    expect(screen.getByText('Trending now')).toBeTruthy()
    expect(screen.queryByText('For you')).toBeNull()
    expect(titles()).toEqual(SEED.map((l) => l.title))
    expect(recoCalls()).toHaveLength(0)
    // …and a consent change later moves nothing either.
    await withdraw()
    await grant()
    await settle()
    expect(titles()).toEqual(SEED.map((l) => l.title))
    expect(recoCalls()).toHaveLength(0)
  })

  it('unseeded: asks once for the history-free Trending answer — no history in the request, even with Personalization on', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    await grant()
    fetchMock.mockClear()
    fetchMock.mockImplementation(async () => ({ ok: true, json: async () => ({ listings: TRENDING, personalized: false }) }))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail />)
    await settle()
    expect(recoCalls()).toEqual(['/api/recommendations?'])
    expect(screen.getByText('Trending now')).toBeTruthy()
    expect(titles()).toEqual(TRENDING.map((l) => l.title))
  })
})

/** ⛔ PERSONALIZE ONLY WHERE THE COPY IS SHOWN (2026-11-14): an unseeded Trending asks only while its `liveMedia` matches. */
describe('Trending `liveMedia`', () => {
  const at = (matches: boolean) => vi.stubGlobal('matchMedia', (q: string) => ({ matches, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }))
  it('an unseeded copy whose media does not match asks nothing', async () => {
    vi.stubGlobal('localStorage', memoryStorage())
    at(false)
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail liveMedia="(max-width: 39.99rem)" />)
    expect(recoCalls()).toHaveLength(0)
  })
  it('the unseeded copy on screen asks once', async () => {
    vi.stubGlobal('localStorage', memoryStorage())
    at(true)
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail liveMedia="(max-width: 39.99rem)" />)
    expect(recoCalls()).toHaveLength(1)
  })
})

/**
 * ⛔ FOR YOU — ITS OWN RAIL, BELOW THE FEED, ONLY WITH A HISTORY (owner, 2026-11-30, above). Nothing at all — no section, no
 * heading, no skeleton — until a history-ranked answer exists.
 */
describe('For you (`forYou`) — only for a visitor with a history here', () => {
  const section = () => document.querySelector('section[data-shelf]')

  it('⛔ Personalization OFF (a history left on the device): nothing drawn, nothing sent', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    await settle()
    expect(section()).toBeNull()
    expect(recoCalls()).toHaveLength(0)
  })

  it('⛔ Personalization ON but no history (a first visit): nothing drawn, nothing sent', async () => {
    vi.stubGlobal('localStorage', memoryStorage())
    await grant()
    fetchMock.mockClear()
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    await settle()
    expect(section()).toBeNull()
    expect(recoCalls()).toHaveLength(0)
  })

  it('with a history: nothing while it waits (no box, no skeleton), then "For you" with the history-ranked cards', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    await grant()
    fetchMock.mockClear()
    let answer!: (v: unknown) => void
    fetchMock.mockImplementation((url: string) => String(url).startsWith('/api/recommendations')
      ? new Promise((resolve) => { answer = resolve })
      : Promise.resolve({ ok: true, json: async () => ({}) }))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    const urls = recoCalls()
    expect(urls).toHaveLength(1)
    expect(urls[0]).toContain('cats=phones')
    expect(new URL(urls[0], 'http://x').searchParams.get('terms')).toContain('iphone 15')
    expect(section()).toBeNull()
    expect(screen.queryByText('Trending now')).toBeNull()
    await act(async () => { answer({ ok: true, json: async () => ({ listings: PERSONAL, personalized: true }) }); for (let i = 0; i < 6; i++) await Promise.resolve() })
    expect(screen.getByText('For you')).toBeTruthy()
    expect(titles()).toEqual(PERSONAL.map((l) => l.title))
  })

  it('a "not personalized" or sub-floor answer draws nothing', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    await grant()
    fetchMock.mockImplementation(async () => ({ ok: true, json: async () => ({ listings: TRENDING, personalized: false }) }))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    await settle()
    expect(section()).toBeNull()
    cleanup()
    fetchMock.mockImplementation(async () => ({ ok: true, json: async () => ({ listings: PERSONAL.slice(0, 2), personalized: true }) }))
    await mount(<ForYouRail forYou />)
    await settle()
    expect(section()).toBeNull()
  })

  it('⛔ withdrawing Personalization removes it at once, with no new request', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    await grant()
    fetchMock.mockImplementation(async () => ({ ok: true, json: async () => ({ listings: PERSONAL, personalized: true }) }))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    await settle()
    expect(screen.getByText('For you')).toBeTruthy()
    fetchMock.mockClear()
    await withdraw()
    expect(section()).toBeNull()
    expect(recoCalls()).toHaveLength(0)
  })

  it('⛔ a history request still in flight at the withdrawal cannot put it back', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    await grant()
    let release: (v: unknown) => void = () => {}
    fetchMock.mockImplementation((url: string) => String(url).startsWith('/api/recommendations')
      ? new Promise((resolve) => { release = resolve })
      : Promise.resolve({ ok: true, json: async () => ({}) }))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    expect(recoCalls()).toHaveLength(1)
    await withdraw()
    await act(async () => { release({ ok: true, json: async () => ({ listings: PERSONAL, personalized: true }) }) })
    await settle()
    expect(section()).toBeNull()
  })

  it('granting Personalization later (with a history) brings it in', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    fetchMock.mockImplementation(async () => ({ ok: true, json: async () => ({ listings: PERSONAL, personalized: true }) }))
    const { ForYouRail } = await import('./for-you-rail')
    await mount(<ForYouRail forYou />)
    await settle()
    expect(section()).toBeNull()
    await act(async () => { await grant() })
    await settle()
    expect(screen.getByText('For you')).toBeTruthy()
  })
})

describe('RecentlyViewedRail with Personalization OFF', () => {
  it('⛔ renders no section and fetches nothing, even with ids left on the device', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    vi.stubGlobal('IntersectionObserver', class { constructor(private cb: (e: { isIntersecting: boolean }[]) => void) {} observe() { this.cb([{ isIntersecting: true }]) } disconnect() {} unobserve() {} })
    const { RecentlyViewedRail } = await import('./recently-viewed-rail')
    await mount(<RecentlyViewedRail />)
    expect(screen.queryByText('Recently viewed')).toBeNull()
    expect(fetchMock).not.toHaveBeenCalled()
  })
})

describe('RecentlyViewedRail — withdrawing Personalization hides it at once', () => {
  it('⛔ shows the history with `p`, and removes the section the moment `p` is switched off', async () => {
    vi.stubGlobal('localStorage', memoryStorage(HISTORY))
    vi.stubGlobal('IntersectionObserver', class { constructor(private cb: (e: { isIntersecting: boolean }[]) => void) {} observe() { this.cb([{ isIntersecting: true }]) } disconnect() {} unobserve() {} })
    fetchMock.mockImplementation(async () => ({ ok: true, json: async () => ({ listings: ['x1', 'x2', 'x3'].map(card) }) }))
    await grant()
    fetchMock.mockClear()
    const { RecentlyViewedRail } = await import('./recently-viewed-rail')
    await mount(<RecentlyViewedRail />)
    await act(async () => { await Promise.resolve() })
    expect(fetchMock.mock.calls.map((c) => String(c[0]))).toEqual(['/api/listings?ids=x1,x2,x3'])
    expect(screen.getByText('Recently viewed')).toBeTruthy()
    expect(screen.getAllByTestId('card')).toHaveLength(3)
    await withdraw()
    expect(screen.queryByText('Recently viewed')).toBeNull()
    expect(screen.queryAllByTestId('card')).toHaveLength(0)
  })
})
