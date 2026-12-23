// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, fireEvent, render } from '@testing-library/react'
import { LanguageProvider } from '@/context/language-context'
import { ListingGallery } from './listing-gallery'
import { resetVisitorEngagedForTests } from '@/lib/visitor-engaged'

/** A rental's clip is 7.6 MB on average (2026-12-23): the listing page asks for it only once the visitor stays, or taps it. */
const watchers: { cb: IntersectionObserverCallback; el?: Element }[] = []
let play: ReturnType<typeof vi.spyOn>
let paused = true

const see = (visible: boolean) => act(() => {
  for (const w of watchers.filter((w) => w.el?.tagName === 'VIDEO')) {
    w.cb([{ isIntersecting: visible, intersectionRatio: visible ? 1 : 0 } as IntersectionObserverEntry], {} as IntersectionObserver)
  }
})
const scroll = () => act(() => { window.dispatchEvent(new Event('scroll')); vi.advanceTimersByTime(200) })
const mount = () => {
  const { container } = render(<LanguageProvider><ListingGallery variant="mobile" title="Room" images={['/a.webp', '/b.webp']} video="/clip.mp4" /></LanguageProvider>)
  return container.querySelector('video')!
}

beforeEach(() => {
  vi.useFakeTimers()
  resetVisitorEngagedForTests()
  watchers.length = 0
  paused = true
  vi.stubGlobal('IntersectionObserver', class {
    w: (typeof watchers)[number]
    constructor(cb: IntersectionObserverCallback) { this.w = { cb }; watchers.push(this.w) }
    observe(el: Element) { this.w.el = el }
    unobserve() {}
    disconnect() { this.w.el = undefined }
  })
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }))
  play = vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(async () => { paused = false })
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => { paused = true })
  vi.spyOn(HTMLMediaElement.prototype, 'paused', 'get').mockImplementation(() => paused)
})
afterEach(() => {
  cleanup()
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  resetVisitorEngagedForTests()
})

describe("a listing page's clip waits for the visitor", () => {
  it('asks for no video bytes before the visitor does anything', () => {
    const v = mount()
    see(true)
    act(() => { vi.advanceTimersByTime(9_000) })
    expect(play).not.toHaveBeenCalled()
    expect(v.getAttribute('preload')).toBe('none')
  })

  it('plays after the first scroll', () => {
    const v = mount()
    see(true)
    scroll()
    expect(play).toHaveBeenCalledTimes(1)
    expect(v.getAttribute('preload')).toBe('auto')
  })

  it('plays by itself for someone who stays on the first screen', () => {
    mount()
    see(true)
    act(() => { vi.advanceTimersByTime(10_200) })
    expect(play).toHaveBeenCalledTimes(1)
  })

  it('a tap does not wait', () => {
    const v = mount()
    fireEvent.click(v)
    expect(play).toHaveBeenCalledTimes(1)
    expect(v.getAttribute('preload')).toBe('auto')
  })

  it('a clip out of view does not start when the visitor scrolls', () => {
    mount()
    see(false)
    scroll()
    expect(play).not.toHaveBeenCalled()
  })

  it('a clip started by a tap, half off the screen, is not stopped when the visitor is known to stay', () => {
    const v = mount()
    see(false)
    fireEvent.click(v)
    scroll()
    expect(paused).toBe(false)
  })

  it('a tap while the clip is still loading behind the photo does not cancel it', () => {
    const v = mount()
    see(true)
    scroll()
    fireEvent.click(v)
    expect(paused).toBe(false)
  })

  it('a clip the visitor paused stays paused when they scroll', () => {
    const v = mount()
    see(true)
    fireEvent.click(v)
    fireEvent.playing(v)
    act(() => { vi.advanceTimersByTime(800) })
    fireEvent.click(v)
    expect(paused).toBe(true)
    scroll()
    expect(play).toHaveBeenCalledTimes(1)
  })
})
