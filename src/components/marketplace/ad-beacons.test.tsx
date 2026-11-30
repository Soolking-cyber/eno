// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render } from '@testing-library/react'
import { AdBeacons } from './ad-beacons'

/**
 * A viewable impression is half the card on screen for one continuous second — and ⛔ never while the old card's dissolving
 * copy still covers it (feed-cell-crossfade.tsx, 2026-11-30): the second starts when the copy has gone.
 */
let beacons: string[]
let observed: Element[]
let fire: (target: Element) => void

beforeEach(() => {
  vi.useFakeTimers()
  beacons = []
  observed = []
  vi.stubGlobal('navigator', { ...navigator, sendBeacon: (url: string) => { beacons.push(url); return true } })
  vi.stubGlobal('requestIdleCallback', undefined)
  vi.stubGlobal('IntersectionObserver', class {
    constructor(cb: (e: Partial<IntersectionObserverEntry>[]) => void) { fire = (target) => cb([{ target, isIntersecting: true, intersectionRatio: 1 }]) }
    observe(el: Element) { observed.push(el) }
    unobserve() {}
    disconnect() {}
  })
})
afterEach(() => { cleanup(); vi.useRealTimers(); vi.unstubAllGlobals(); document.body.innerHTML = '' })

function page(covered: boolean) {
  document.body.innerHTML = `
    <div data-feed-card="AD">
      <div data-ad-id="ad1">the ad</div>
      ${covered ? '<div data-cell-crossfade=""><div data-ad-id="copy-never">the old card</div></div>' : ''}
    </div>`
  render(<AdBeacons />)
}
const impressions = () => beacons.filter((u) => u.includes('/api/ads/'))

describe('AdBeacons', () => {
  it('an uncovered ad on screen for one second is one impression', async () => {
    page(false)
    await act(async () => { vi.advanceTimersByTime(1600) }) // started when idle
    fire(document.querySelector('[data-ad-id="ad1"]')!)
    await act(async () => { vi.advanceTimersByTime(1000) })
    expect(impressions()).toEqual(['/api/ads/ad1/event'])
  })

  it('⛔ under the dissolving copy: no impression until a full second after the copy has gone; the copy is never observed', async () => {
    page(true)
    await act(async () => { vi.advanceTimersByTime(1600) })
    expect(observed.map((e) => (e as HTMLElement).dataset.adId)).toEqual(['ad1'])
    fire(document.querySelector('[data-ad-id="ad1"]')!)
    await act(async () => { vi.advanceTimersByTime(2500) })
    expect(impressions()).toEqual([])
    document.querySelector('[data-cell-crossfade]')!.remove()
    // A full second from the copy's going (≤ one 100 ms check late), never less.
    await act(async () => { vi.advanceTimersByTime(950) })
    expect(impressions()).toEqual([])
    await act(async () => { vi.advanceTimersByTime(200) })
    expect(impressions()).toEqual(['/api/ads/ad1/event'])
  })
})
