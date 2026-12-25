// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest'

vi.stubEnv('NEXT_PUBLIC_SUPABASE_URL', 'https://sb.eno.vn')
const { gutterSides, isShowing } = await import('./listing-gallery')
const { default: loader } = await import('@/lib/image-loader')

const PHOTO = 'https://sb.eno.vn/storage/v1/object/public/listings/affiliate/m/a-500x500.webp'
const el = (src: string, box = {}) => ({ currentSrc: new URL(src, window.location.href).href, src, ...box }) as unknown as HTMLImageElement

describe('the hero knows its own photo by the address the loader really writes', () => {
  it('a listing photo through the loader is this photo; another one is not', () => {
    const src = loader({ src: PHOTO, width: 1080 })
    expect(src).toContain('listing-images')
    expect(isShowing(el(src), PHOTO)).toBe(true)
    expect(isShowing(el(src), PHOTO.replace('a-500', 'b-500'))).toBe(false)
  })
  it('only the edges beside a gutter decide its colour', () => {
    const box = (naturalWidth: number, naturalHeight: number) => gutterSides(el(PHOTO, { naturalWidth, naturalHeight, clientWidth: 735, clientHeight: 596 }))
    expect([box(500, 500), box(1600, 900), box(735, 596), box(0, 0)]).toEqual(['x', 'y', 'all', 'all'])
  })
})
