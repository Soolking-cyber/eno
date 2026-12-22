// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { MAX_WARMED, REST_MS, restingCards, warmRestingCards } from './warm-resting'
import { warmListing } from './warm-listing'

let n = 0
function screen(count: number, height = 300) {
  document.body.innerHTML = ''
  const ids = Array.from({ length: count }, () => `card${n++}`)
  ids.forEach((id, i) => {
    const el = document.createElement('div')
    el.setAttribute('data-feed-card', id)
    el.getBoundingClientRect = () => ({ top: i * height, bottom: (i + 1) * height }) as DOMRect
    document.body.append(el)
  })
  return ids
}
const phone = (coarse: boolean, connection?: object) => {
  vi.stubGlobal('matchMedia', () => ({ matches: coarse }))
  Object.defineProperty(navigator, 'connection', { value: connection, configurable: true })
}
const scroll = () => window.dispatchEvent(new Event('scroll'))

describe('warming the card a phone reader has stopped on', () => {
  beforeEach(() => { vi.useFakeTimers(); Object.defineProperty(window, 'innerHeight', { value: 800, configurable: true }); phone(true) })
  afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); document.body.innerHTML = '' })

  it('picks the two cards nearest the middle, never one mostly off screen', () => {
    expect(restingCards([{ id: 'a', top: -200, bottom: 100 }, { id: 'b', top: 100, bottom: 400 }, { id: 'c', top: 400, bottom: 700 }, { id: 'd', top: 700, bottom: 1000 }], 800)).toEqual(['b', 'c'])
    expect(restingCards([{ id: 'hidden', top: 0, bottom: 0 }], 800)).toEqual([])
  })

  it('does nothing before the first scroll or while scrolling, then warms at rest, each card once', () => {
    const ids = screen(3)
    const router = { prefetch: vi.fn() }
    const stop = warmRestingCards(router)
    vi.advanceTimersByTime(5000)
    for (let i = 0; i < 5; i++) { scroll(); vi.advanceTimersByTime(REST_MS - 100) }
    expect(router.prefetch).not.toHaveBeenCalled()
    vi.advanceTimersByTime(REST_MS)
    expect(router.prefetch.mock.calls.every((c) => c[1]?.kind === 'full')).toBe(true) // the plain call fetches an outline only
    expect(router.prefetch.mock.calls.map((c) => c[0]).sort()).toEqual([`/listings/${ids[0]}`, `/listings/${ids[1]}`].sort())
    scroll(); vi.advanceTimersByTime(REST_MS)
    expect(router.prefetch).toHaveBeenCalledTimes(2)
    stop(); screen(3); scroll(); vi.advanceTimersByTime(REST_MS)
    expect(router.prefetch).toHaveBeenCalledTimes(2)
  })

  it('stops at the cap for a page', () => {
    const router = { prefetch: vi.fn() }
    const stop = warmRestingCards(router)
    for (let i = 0; i < 20; i++) { screen(3); scroll(); vi.advanceTimersByTime(REST_MS) }
    expect(router.prefetch).toHaveBeenCalledTimes(MAX_WARMED)
    stop()
  })

  it.each([['a mouse', false, undefined], ['data saver', true, { saveData: true }], ['2G', true, { effectiveType: 'slow-2g' }]] as const)('stays off with %s', (_name, coarse, connection) => {
    phone(coarse, connection)
    screen(3)
    const router = { prefetch: vi.fn() }
    warmRestingCards(router)
    scroll(); vi.advanceTimersByTime(REST_MS)
    if (coarse) warmListing(router, 'hovered') // the check is in warm-listing.ts, for every caller
    expect(router.prefetch).not.toHaveBeenCalled()
  })
})
