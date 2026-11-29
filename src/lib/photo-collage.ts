/**
 * ── A RENTAL CARD'S PHOTO COLLAGE ON A PHONE (owner, 2026-11-24, hub round 17: "for mobile rentals … instead of 1 large image
 * show this way display available images in best possible position so all image surface will be shown without empty bars max
 * 4 at a time", Facebook's multi-photo posts as the reference; then "collage is not deployed" → build and ship) ──────────────
 *
 * Up to 4 of a listing's photos in a JUSTIFIED layout: every tile takes its photo's own aspect, so nothing is cropped and no
 * tile shows bars. The layouts (all exact-aspect): one photo per row stacked, one row side by side, a big photo on top with a
 * row under it, a big photo on the left with a column beside it, a 2×2 of two rows. The one whose frame is closest to a square
 * wins (the card keeps its size, the owner's 11-14 rule), a tile never narrower than 30% of the card. The frame is clamped to
 * 0.7–1.35 of the width; when the clamp bites, tiles scale on one axis and `object-cover` trims a sliver — never a bar.
 *
 * A photo's aspect comes from the `-<w>x<h>-` eno's uploader writes into every file name (96% of live rental photos, measured
 * 2026-11-24), so the layout is known at render: no load-time jump. A name without one counts as 4:3.
 * ⛔ SHORTER SINCE 2026-11-29 (owner, on a phone: "when open app on rentals i see 1 card only why" → chose "Shorter collage":
 * one big photo plus two small ones beside it, about 60% of the old height). The justified 2×2 above was up to 1.35× the
 * card's width tall (~530–590 px on a 390 px phone), so one listing filled the screen. Now a FIXED frame 0.8× the width:
 * the first photo (the cover) big on the left, two-thirds wide; the next two stacked on the right; "+N" on the last when there
 * are more. Two photos sit side by side in the same frame. Tiles are `object-cover`, so a photo whose shape differs from its tile
 * is trimmed (the owner chose the shorter card over the no-crop rule above). The frame is still known at render: no jump.
 */
export const COLLAGE_MAX = 3
/** The gap between tiles, as a fraction of the card's width (2px at a 390px phone). */
export const COLLAGE_GAP = 2 / 390
/** The frame's height ÷ the card's width (2026-11-29): 312 px on a 390 px phone, against up to ~590 px for the old 2×2. */
export const COLLAGE_HEIGHT = 0.8

export type CollageTile = { i: number; x: number; y: number; w: number; h: number }
export type Collage = { name: string; height: number; tiles: CollageTile[] }

/** A photo's width ÷ height from its file name, clamped to 1:2 … 2.2:1; 4:3 when the name has no size. */
export function photoAspect(url: string | null | undefined): number {
  const m = /-(\d{2,5})x(\d{2,5})-/.exec(url ?? '')
  if (!m) return 4 / 3
  const w = Number(m[1]), h = Number(m[2])
  if (!(w > 0 && h > 0)) return 4 / 3
  return Math.max(0.5, Math.min(2.2, w / h))
}

/**
 * The collage for a wide card's photos, or null for fewer than two (the card keeps its one large photo).
 * Three or more: the cover big on the left (⅔), the next two stacked on the right. Two: side by side.
 */
export function collageLayout(urls: readonly string[]): Collage | null {
  const n = Math.min(COLLAGE_MAX, urls.length)
  if (n < 2) return null
  const H = COLLAGE_HEIGHT
  const g = COLLAGE_GAP
  if (n === 2) {
    const w = (1 - g) / 2
    return { name: 'halves', height: H, tiles: [{ i: 0, x: 0, y: 0, w, h: H }, { i: 1, x: w + g, y: 0, w, h: H }] }
  }
  const wl = ((1 - g) * 2) / 3
  const wr = 1 - wl - g
  const hr = (H - g) / 2
  return {
    name: 'left+col',
    height: H,
    tiles: [
      { i: 0, x: 0, y: 0, w: wl, h: H },
      { i: 1, x: wl + g, y: 0, w: wr, h: hr },
      { i: 2, x: wl + g, y: hr + g, w: wr, h: hr },
    ],
  }
}
