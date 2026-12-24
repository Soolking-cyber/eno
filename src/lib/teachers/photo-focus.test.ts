import { describe, expect, it } from 'vitest'
import { photoFocusAttributes, photoFocusY, storedPhotoFocusY } from './photo-focus'

const URL = 'https://x.supabase.co/storage/v1/object/public/listings/u1/a.webp'

describe('photoFocusY: the square a tall photo is cut to keeps the head whole', () => {
  it('nothing to cut in a square or wide photo, or without a head', () => {
    expect(photoFocusY({ top: 10, chin: 40 }, 800, 800)).toBeNull()
    expect(photoFocusY({ top: 10, chin: 40 }, 1200, 800)).toBeNull()
    expect(photoFocusY(null, 600, 800)).toBeNull()
    expect(photoFocusY({ top: 40, chin: 10 }, 600, 800)).toBeNull()
  })
  it('for every head that fits the square, top and chin are inside it', () => {
    const cut: string[] = []
    for (const [w, h] of [[3, 4], [9, 16], [4, 5], [10, 11]]) for (let top = 0; top < 100; top += 3) for (let chin = top + 3; chin <= 100; chin += 3) {
      const tall = h / w
      const y = photoFocusY({ top, chin }, w, h)!
      expect(y).toBeGreaterThanOrEqual(0)
      expect(y).toBeLessThanOrEqual(100)
      if (((chin - top) / 100) * tall > 1) continue
      const from = (y / 100) * (tall - 1)
      if (from > (top / 100) * tall + 0.01 || from + 1 < (chin / 100) * tall - 0.01) cut.push(`${w}:${h} ${top}-${chin} → ${y}`)
    }
    expect(cut).toEqual([])
  })
})

describe('the stored value names its photo', () => {
  it('round-trips for that photo, and is nothing for another, a bad value or no value', () => {
    const a = photoFocusAttributes('u1/a.webp', 33)
    expect(storedPhotoFocusY(a, URL)).toBe(33)
    expect(storedPhotoFocusY(a, URL.replace('a.webp', 'b.webp'))).toBeNull()
    expect(storedPhotoFocusY(photoFocusAttributes('u1/a.webp', 0), URL)).toBe(0)
    for (const bad of [null, '', '{', '[]', 'null', '{"photoFocus":{"of":"","y":3}}', '{"photoFocus":{"of":"u1/a.webp","y":"3"}}', '{"photoFocus":{"of":"u1/a.webp","y":120}}']) expect(storedPhotoFocusY(bad, URL), String(bad)).toBeNull()
    expect(photoFocusAttributes('u1/a.webp', null)).toBeNull()
    expect(photoFocusAttributes(null, 3)).toBeNull()
  })
})
