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
const { FooterStats } = await import('./footer-stats')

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
    const asked: string[] = []
    vi.stubGlobal('fetch', async (u: string) => { asked.push(String(u)); return { ok: true, json: async () => ({}) } })
    h.path = '/messages/abc'
    render(<><PageVisitPing /><FooterStats /></>)
    await after(1_500)
    expect(sent).toEqual([])
    expect(asked.filter((u) => u.includes('/api/page-visits'))).toEqual([])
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
  it('is shown nowhere: the footer neither asks for it nor prints it, and the home page still counts (owner, 2026-12-15)', async () => {
    const asked: string[] = []
    vi.stubGlobal('fetch', async (u: string) => { asked.push(String(u)); return { ok: true, json: async () => ({ visits: 9, now: 2, members: 3, sellers: 4, n: 5 }) } })
    // The live folders' home pages (/ko, /ja…) are the same path once their language is taken off.
    expect(publicPathname('/ko', VI_PILOT_MARKETPLACE)).toBe('/')
    for (const path of ['/', '/vi', '/guides/x']) {
      h.path = path
      render(<><PageVisitPing /><FooterStats /></>)
      await after(1_500)
      expect(document.body.textContent, path).not.toMatch(/visits to this page/)
      expect(document.body.textContent, path).toMatch(/9\s*visits/)
      cleanup()
    }
    expect(asked.some((u) => u.includes('/api/page-visits')), 'nothing reads a page number').toBe(false)
    expect(sent).toEqual([JSON.stringify({ p: '/' }), JSON.stringify({ p: '/' }), JSON.stringify({ p: '/guides/x' })])
  })
})
