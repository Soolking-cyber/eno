import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { WEBP_AVATARS, webAvatarSrc } from './avatar-src'

const file = (p: string) => readFileSync(join(process.cwd(), 'public', p.replace(/^\//, '').replace(/\?.*$/, '')))

/** Width × height of a WebP (VP8 lossy, VP8L lossless, or VP8X extended). */
function webpSize(buf: Buffer): { width: number; height: number } {
  expect(buf.subarray(0, 4).toString('latin1')).toBe('RIFF')
  expect(buf.subarray(8, 12).toString('latin1')).toBe('WEBP')
  const chunk = buf.subarray(12, 16).toString('latin1')
  if (chunk === 'VP8X') return { width: 1 + buf.readUIntLE(24, 3), height: 1 + buf.readUIntLE(27, 3) }
  if (chunk === 'VP8L') {
    const b = buf.readUInt32LE(21)
    return { width: (b & 0x3fff) + 1, height: ((b >> 14) & 0x3fff) + 1 }
  }
  return { width: buf.readUInt16LE(26) & 0x3fff, height: buf.readUInt16LE(28) & 0x3fff }
}

describe('partner avatars as WebP (SEO Site Checkup 2026-11-29)', () => {
  it.each(Object.entries(WEBP_AVATARS))('%s → %s: a square 192–240 px WebP, smaller than the PNG, stamped with its own hash', (png, webp) => {
    const bytes = file(webp)
    const { width, height } = webpSize(bytes)
    expect(width).toBe(height)
    expect(width).toBeGreaterThanOrEqual(192)
    expect(width).toBeLessThanOrEqual(240)
    expect(bytes.length).toBeLessThan(file(png).length)
    expect(webp).toBe(`${png.replace(/\.png$/, '.webp')}?v=${createHash('sha256').update(bytes).digest('hex').slice(0, 8)}`)
  })

  it('the stamped files are in the one-year lane (next.config.ts STAMPABLE_STATIC)', () => {
    const config = readFileSync(join(process.cwd(), 'next.config.ts'), 'utf8')
    const lane = config.match(/const STAMPABLE_STATIC =\s*"([^"]+)"/)?.[1] ?? ''
    for (const webp of Object.values(WEBP_AVATARS)) expect(lane).toContain(webp.slice(1).replace(/\?.*$/, '').replace('.', '\\\\.'))
  })

  it('swaps only the listed files; any other avatar URL is drawn as stored', () => {
    expect(webAvatarSrc('/vietkite-logo.png')).toMatch(/^\/vietkite-logo\.webp\?v=[0-9a-f]{8}$/)
    expect(webAvatarSrc('https://lh3.googleusercontent.com/a/x')).toBe('https://lh3.googleusercontent.com/a/x')
    expect(webAvatarSrc('/storage/v1/object/public/avatars/p1.png')).toBe('/storage/v1/object/public/avatars/p1.png')
  })
})
