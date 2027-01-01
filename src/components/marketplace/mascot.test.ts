import { readdirSync, readFileSync } from 'node:fs'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import sharp from 'sharp'
import { describe, expect, it } from 'vitest'
import { Mascot, MASCOT_NAMES } from './mascot'

const dir = 'public/mascots'
const formats = ['avif', 'webp', 'svg'] as const

describe('the nine marketplace illustrations', () => {
  it('keeps both color encodings and the outline for HTML still using CSS masks', () => {
    const files = readdirSync(dir).filter(f => /\.(avif|webp|svg)$/.test(f))
    expect(files.sort()).toEqual(MASCOT_NAMES.flatMap(name => formats.map(ext => `${name}.${ext}`)).sort())
  })

  it.each(MASCOT_NAMES)('%s is decorative, retains the caller’s sizing and offers a single choice of format', name => {
    const html = renderToStaticMarkup(createElement(Mascot, { name, className: 'h-20 w-20 sm:h-60 sm:w-60' }))
    expect(html).toContain('h-20 w-20 sm:h-60 sm:w-60')
    expect(html).toContain('alt=""')
    expect(html).toMatch(/^<span aria-hidden="true"[^>]*><picture[\s\S]+<\/picture><\/span>$/)
    expect(html).toContain('block size-full object-contain')
    expect(html).toContain('loading="lazy"')
    expect(html).toContain('<source type="image/avif"')
    expect(html).toContain(`/mascots/${name}.avif?v=`)
    expect(html).toContain(`/mascots/${name}.webp?v=`)
    expect(html).not.toMatch(/mask-image|\.svg|<button|<canvas/)
  })

  // Compare painted pixels instead of guessing bounds from path coordinates.
  // In a half-size proof the crest has room to move, feet land on y=208,
  // and the blank strip under them absorbs the saved/inbox negative margin.
  it.each(MASCOT_NAMES)('%s stays on the shared baseline in every format', async name => {
    for (const ext of formats) {
      const bytes = readFileSync(`${dir}/${name}.${ext}`)
      const meta = await sharp(bytes).metadata()
      expect(meta.width).toBe(meta.height)
      expect(meta.width).toBeGreaterThanOrEqual(name === 'cookie' ? 240 : 384)
      if (ext === 'svg') {
        expect(bytes.toString()).toContain('viewBox="0 0 512 512"')
        expect(bytes.length).toBeLessThan(2048)
      } else {
        expect(meta.hasAlpha).toBe(true)
        expect(bytes.length).toBeLessThan(ext === 'avif' ? 16 * 1024 : 24 * 1024)
      }
      const data = await sharp(bytes).resize(256).ensureAlpha().raw().toBuffer()
      let top = 256, bottom = 0, edge = 256, blue = 0, honey = 0, ivory = 0
      for (let i = 0; i < 256 * 256; i++) {
        const at = 4 * i
        if (data[at + 3] < 180) continue
        const x = i % 256, y = Math.floor(i / 256)
        top = Math.min(y, top)
        bottom = Math.max(y, bottom)
        edge = Math.min(edge, x, 255 - x)
        const r = data[at], g = data[at + 1], b = data[at + 2]
        if (b - r > 70 && b - g > 28) blue++
        if (r > 200 && g > 90 && b < 110 && y > 188) honey++
        if (Math.min(r, g, b) > 184) ivory++
      }
      expect(top).toBeGreaterThan(12)
      expect(top).toBeLessThan(36)
      expect(edge).toBeGreaterThan(8)
      expect(Math.abs(bottom - 208)).toBeLessThanOrEqual(2)
      expect(blue).toBeGreaterThan(5000)
      expect(honey).toBeGreaterThan(250)
      if (ext !== 'svg') expect(ivory).toBeGreaterThan(3600)
    }
  })
})
