import { describe, expect, it } from 'vitest'
import { COLLAGE_GAP, COLLAGE_HEIGHT, COLLAGE_MAX, collageLayout, photoAspect } from './photo-collage'

const u = (w: number, h: number, n = 0) => `https://sb.eno.vn/storage/v1/object/public/listings/17951-x${n}-ild-${w}x${h}-habc.webp`

/** Every tile inside the frame and no two overlapping. */
function sane(urls: string[]) {
  const c = collageLayout(urls)!
  for (const t of c.tiles) {
    expect(t.x).toBeGreaterThanOrEqual(-1e-9)
    expect(t.x + t.w).toBeLessThanOrEqual(1 + 1e-9)
    expect(t.y + t.h).toBeLessThanOrEqual(c.height + 1e-9)
  }
  for (let a = 0; a < c.tiles.length; a++) for (let b = a + 1; b < c.tiles.length; b++) {
    const p = c.tiles[a], q = c.tiles[b]
    const overlap = p.x < q.x + q.w - 1e-9 && q.x < p.x + p.w - 1e-9 && p.y < q.y + q.h - 1e-9 && q.y < p.y + p.h - 1e-9
    expect(overlap, `${c.name}: tiles ${p.i} and ${q.i}`).toBe(false)
  }
  return c
}

describe('photoAspect', () => {
  it('reads the -WxH- in an eno file name, clamped to 1:2 … 2.2:1; 4:3 without one', () => {
    expect(photoAspect(u(1600, 1200))).toBeCloseTo(4 / 3)
    expect(photoAspect(u(387, 516))).toBeCloseTo(387 / 516)
    expect(photoAspect(u(4000, 1000))).toBe(2.2)
    expect(photoAspect(u(100, 400))).toBe(0.5)
    expect(photoAspect('https://x/y.jpg')).toBeCloseTo(4 / 3)
    expect(photoAspect(null)).toBeCloseTo(4 / 3)
  })
})

describe('collageLayout (2026-11-29, owner: "Shorter collage" — one big photo plus two small ones, ~60% of the old height)', () => {
  it('no collage for one photo (the card keeps its one large photo)', () => {
    expect(collageLayout([u(1600, 1200)])).toBeNull()
    expect(collageLayout([])).toBeNull()
  })
  it('three or more photos: the cover big on the left (two-thirds), the next two stacked on the right, the first three only', () => {
    const c = sane([u(1600, 1200, 1), u(900, 1600, 2), u(1600, 900, 3), u(1600, 1200, 4), u(1600, 1200, 5)])
    expect(c.name).toBe('left+col')
    expect(c.tiles.map((t) => t.i)).toEqual([0, 1, 2])
    const [big, a, b] = c.tiles
    expect(big.h).toBeCloseTo(COLLAGE_HEIGHT, 9)
    expect(big.w).toBeCloseTo(((1 - COLLAGE_GAP) * 2) / 3, 9)
    expect(a.x).toBeCloseTo(big.w + COLLAGE_GAP, 9)
    expect(b.y + b.h).toBeCloseTo(COLLAGE_HEIGHT, 9)
    expect(a.h).toBeCloseTo(b.h, 9)
  })
  it('two photos sit side by side in the same frame', () => {
    const c = sane([u(1600, 900, 1), u(600, 900, 2)])
    expect(c.name).toBe('halves')
    expect(c.tiles.map((t) => t.w)).toEqual([c.tiles[0].w, c.tiles[0].w])
  })
  it('the frame is 0.8 of the width whatever the photos: at most ~60% of the old 2×2 (up to 1.35), known at render', () => {
    expect(COLLAGE_MAX).toBe(3)
    for (const set of [[u(4000, 1000, 1), u(4000, 1000, 2)], [u(100, 400, 1), u(100, 400, 2), u(100, 400, 3)], [u(1000, 1000, 1), u(1000, 1000, 2), u(1000, 1000, 3), u(1000, 1000, 4)]]) {
      expect(sane(set).height).toBeCloseTo(0.8, 9)
    }
    expect(COLLAGE_HEIGHT / 1.35).toBeLessThan(0.6)
  })
})
