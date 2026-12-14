// @vitest-environment jsdom
import { act, cleanup, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { VI_PILOT_MARKETPLACE } from '@/lib/lang-pinned'
import { publicPathname } from '@/lib/lang-variant'

const h = vi.hoisted(() => ({ path: '/guides/x', apex: true }))
vi.mock('next/navigation', () => ({ usePathname: () => h.path }))
vi.mock('@/context/language-context', () => ({ useLanguage: () => ({ lang: 'en', tr: (en: string) => en }) }))
vi.mock('@/lib/consent-value', async (original) => ({ ...(await original<typeof import('@/lib/consent-value')>()), isCanonicalEnoHost: () => h.apex }))
const { PageVisitPing } = await import('./page-visit-ping')
const { PageVisitCount } = await import('./page-visit-count')

const sent: string[] = []
beforeEach(() => {
  vi.useFakeTimers()
  sent.length = 0
  h.path = '/guides/x'
  h.apex = true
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
  it('is neither asked for nor shown on the home page, which still counts; a shop\'s own "/" shows it', async () => {
    const asked = vi.fn(async () => ({ ok: true, json: async () => ({ n: 5 }) }))
    vi.stubGlobal('fetch', asked)
    // The live folders' home pages (/ko, /ja…) are the same path once their language is taken off.
    expect(publicPathname('/ko', VI_PILOT_MARKETPLACE)).toBe('/')
    for (const path of ['/', '/vi']) {
      h.path = path
      render(<><PageVisitPing /><PageVisitCount /></>)
      await after(1_500)
      expect(document.body.textContent!.trim(), path).toBe('')
      cleanup()
    }
    expect(asked).not.toHaveBeenCalled()
    expect(sent).toEqual(Array(2).fill(JSON.stringify({ p: '/' })))
    h.path = '/'
    h.apex = false
    render(<PageVisitCount />)
    await after(10)
    expect(document.body.textContent).toBe('5 visits to this page')
  })
  it('goes when the reader moves on to the home page', async () => {
    answer(5)
    const { rerender } = render(<PageVisitCount />)
    await after(10)
    expect(document.body.textContent).toBe('5 visits to this page')
    h.path = '/'
    rerender(<PageVisitCount />)
    await after(10)
    expect(document.body.textContent!.trim()).toBe('')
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
