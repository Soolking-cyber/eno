// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const h = vi.hoisted(() => ({ path: '/guides/x' }))
vi.mock('next/navigation', () => ({ usePathname: () => h.path }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
const { PageVisitPing } = await import('./page-visit-ping')
const { PageVisitCount } = await import('./page-visit-count')

const sent: string[] = []
beforeEach(() => {
  vi.useFakeTimers()
  sent.length = 0
  h.path = '/guides/x'
  Object.defineProperty(navigator, 'webdriver', { value: false, configurable: true })
  // jsdom's Blob has no text(): the test keeps what was put in.
  vi.stubGlobal('Blob', class { constructor(readonly parts: string[]) {} })
  Object.defineProperty(navigator, 'sendBeacon', { value: (_u: string, b: { parts: string[] }) => { sent.push(b.parts[0]); return true }, configurable: true })
})
afterEach(() => { cleanup(); vi.useRealTimers(); vi.unstubAllGlobals(); document.body.innerHTML = ''; window.history.replaceState(null, '', '/') })
const after = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms) })

describe('the page signal', () => {
  it('is sent once a page, a second after it shows, and again for the next page', async () => {
    const { rerender } = render(<PageVisitPing />)
    await after(900)
    expect(sent).toEqual([])
    await after(5_000)
    expect(sent).toEqual([JSON.stringify({ p: '/guides/x' })])
    h.path = '/vi/c/furniture-appliances'
    rerender(<PageVisitPing />)
    await after(1_500)
    expect(sent[1], 'one name for a page in all its languages').toBe(JSON.stringify({ p: '/c/furniture-appliances' }))
  })
  it('says when an email brought the reader', async () => {
    window.history.replaceState(null, '', '/?ref=mail')
    h.path = '/'
    render(<PageVisitPing />)
    await after(1_500)
    expect(sent).toEqual([JSON.stringify({ p: '/', r: 'mail' })])
  })
  it('is sent when a reader who left within the second comes back, and only once', async () => {
    let state = 'visible'
    Object.defineProperty(document, 'visibilityState', { get: () => state, configurable: true })
    const turn = (s: string) => { state = s; document.dispatchEvent(new Event('visibilitychange')) }
    render(<PageVisitPing />)
    await after(400)
    turn('hidden')
    await after(5_000)
    expect(sent).toEqual([])
    for (const s of ['visible', 'hidden', 'visible']) { turn(s); await after(1_500) }
    expect(sent).toHaveLength(1)
    Reflect.deleteProperty(document, 'visibilityState')
  })
  it('says nothing about a private page, and asks nothing for it', async () => {
    const asked = vi.fn(async () => ({ ok: true, json: async () => ({ n: 5 }) }))
    vi.stubGlobal('fetch', asked)
    h.path = '/messages/abc'
    render(<><PageVisitPing /><PageVisitCount /></>)
    await after(1_500)
    expect(sent).toEqual([])
    expect(asked).not.toHaveBeenCalled()
  })
  it('is not sent from a 404, nor by a test browser, nor for a page left within the second', async () => {
    const { unmount } = render(<><div data-error-page="" /><PageVisitPing /></>)
    await after(1_500)
    unmount()
    const quick = render(<PageVisitPing />)
    await after(500)
    quick.unmount()
    await after(1_500)
    Object.defineProperty(navigator, 'webdriver', { value: true, configurable: true })
    render(<PageVisitPing />)
    await after(1_500)
    expect(sent).toEqual([])
  })
})

describe('the number', () => {
  const answer = (n: number) => vi.stubGlobal('fetch', async () => ({ ok: true, json: async () => ({ n }) }))
  it('shows with its words once it is known', async () => {
    answer(1234)
    render(<PageVisitCount />)
    expect(screen.queryByText(/visits to this page/)).toBeNull()
    await after(10)
    expect(document.body.textContent).toBe('1,234 visits to this page')
  })
  it('a zero or a failed read shows nothing', async () => {
    answer(0)
    render(<PageVisitCount />)
    await after(10)
    expect(document.body.textContent!.trim()).toBe('')
    cleanup()
    vi.stubGlobal('fetch', async () => { throw new Error('offline') })
    render(<PageVisitCount />)
    await after(10)
    expect(document.body.textContent!.trim()).toBe('')
  })
})
