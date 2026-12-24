// @vitest-environment jsdom
import { cleanup, fireEvent, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { LanguageProvider } from '@/context/language-context'
import { ListingGallery } from './listing-gallery'

// The framed gallery's thumbnail strip (embla) observes its slides.
vi.stubGlobal('IntersectionObserver', class { observe() {} unobserve() {} disconnect() {} })
vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} })

/** Five photos at once on a home to rent, on a computer (owner-approved 2026-12-24, hub question 75). */
const pics = (n: number) => Array.from({ length: n }, (_, i) => `/p/${i}.jpg`)
const draw = (n: number, props: Partial<Parameters<typeof ListingGallery>[0]> = {}) =>
  render(<LanguageProvider initialLang="en"><ListingGallery variant="desktop" images={pics(n)} title="Flat" mosaic {...props} /></LanguageProvider>).container

afterEach(cleanup)

describe('ListingGallery mosaic', () => {
  it('one wide photo and up to four under it, filled, with the count', () => {
    for (const [n, tiles] of [[3, 2], [4, 3], [5, 4], [9, 4]]) {
      const box = draw(n).querySelector('[data-mosaic]')!
      expect(box.querySelectorAll('.grid > button > img')).toHaveLength(tiles)
      // A tile says its own width: two across are twice as wide as four (a photo asked too small is drawn soft).
      expect(box.querySelector('.grid > button > img')!.getAttribute('sizes')).toContain({ 2: '30vw', 3: '20vw', 4: '15vw' }[tiles]!)
      expect(box.textContent).toContain(`All ${n} photos`)
      expect([...box.querySelectorAll('img')].every((i) => i.className.includes('object-cover'))).toBe(true)
    }
  })

  it('one or two photos, another page or a phone keep the gallery they had', () => {
    expect(draw(2).querySelector('[data-mosaic]')).toBeNull()
    expect(draw(5, { mosaic: false }).querySelector('[data-mosaic]')).toBeNull()
    expect(draw(5, { variant: 'mobile' }).querySelector('[data-mosaic]')).toBeNull()
  })

  it('with a video the wide place is the video\'s, and the tiles still open their own photo', () => {
    const c = draw(6, { video: '/v.mp4' })
    expect(c.querySelector('[data-mosaic] video')).not.toBeNull()
    fireEvent.click(c.querySelectorAll('[data-mosaic] .grid > button')[0])
    expect(document.querySelector('[role="dialog"] img')!.getAttribute('src')).toContain('1.jpg')
  })

  it('a photo opens the lightbox at itself', () => {
    const c = draw(6)
    fireEvent.click(c.querySelectorAll('[data-mosaic] .grid > button')[2])
    expect(document.querySelector('[role="dialog"] img')!.getAttribute('src')).toContain('3.jpg')
  })
})
