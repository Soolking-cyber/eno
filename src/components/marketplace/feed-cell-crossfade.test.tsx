// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, cleanup, render } from '@testing-library/react'
import { FeedCellCrossfade, CROSSFADE_MS, CROSSFADE_PHOTO_WAIT_MS } from './feed-cell-crossfade'

/** ⛔ The old card stays fully drawn until the new card's photo is in — the reader never sees an empty photo box (owner 2026-11-30). */
const REAL_COMPLETE = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'complete')
/** Every image reads as still loading (jsdom loads none) until the test fires its `load`. */
const photosLoading = () => Object.defineProperty(HTMLImageElement.prototype, 'complete', { get: () => false, configurable: true })
afterEach(() => {
  cleanup(); vi.useRealTimers(); vi.unstubAllGlobals()
  if (REAL_COMPLETE) Object.defineProperty(HTMLImageElement.prototype, 'complete', REAL_COMPLETE)
})

function cell(onDone: () => void) {
  const { container } = render(
    <div data-cell="">
      <img alt="" data-new="" className="card-img" src="https://eno.vn/new.webp" />
      <FeedCellCrossfade onDone={onDone}><img alt="" data-old="" src="https://eno.vn/old.webp" /></FeedCellCrossfade>
    </div>,
  )
  const img = container.querySelector('img[data-new]') as HTMLImageElement
  return { copy: () => container.querySelector('[data-cell-crossfade]') as HTMLElement, img }
}

describe('FeedCellCrossfade', () => {
  it('holds the old card opaque while the new photo loads, fades it on load, then lets go', async () => {
    vi.useFakeTimers()
    const onDone = vi.fn()
    photosLoading()
    const { copy, img } = cell(onDone)
    expect(copy().getAttribute('aria-hidden')).toBe('true')
    expect(copy().hasAttribute('inert')).toBe(true)
    await act(async () => { vi.advanceTimersByTime(CROSSFADE_PHOTO_WAIT_MS - 100) })
    expect(copy().className).not.toContain('opacity-0')
    await act(async () => { img.dispatchEvent(new Event('load')) })
    expect(copy().className).toContain('opacity-0')
    expect(onDone).not.toHaveBeenCalled()
    await act(async () => { vi.advanceTimersByTime(CROSSFADE_MS + 200) })
    expect(onDone).toHaveBeenCalled()
  })

  it('a photo that never comes: lets go after the wait anyway', async () => {
    vi.useFakeTimers()
    const onDone = vi.fn()
    photosLoading()
    const { copy } = cell(onDone)
    expect(copy().className).not.toContain('opacity-0')
    await act(async () => { vi.advanceTimersByTime(CROSSFADE_PHOTO_WAIT_MS + 10) })
    expect(copy().className).toContain('opacity-0')
  })

  it('reduced motion: no fade, the copy goes as soon as the photo is in', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('reduce'), media: q, addEventListener() {}, removeEventListener() {} }))
    const onDone = vi.fn()
    photosLoading()
    const { img } = cell(onDone)
    await act(async () => { img.dispatchEvent(new Event('load')) })
    expect(onDone).toHaveBeenCalledTimes(1)
  })
})
