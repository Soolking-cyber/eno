import { describe, expect, it, vi } from 'vitest'
import { NextRequest } from 'next/server'
import sharp from 'sharp'

const h = vi.hoisted(() => ({ brand: null as { logoPath: string; iconSlug: null } | null }))
vi.mock('@/lib/db', () => ({ db: { brand: { findUnique: async () => h.brand } } }))
const { GET } = await import('./route')

// Original geometric fixtures only. No remote images or actual brand rows.
const svg = (body: string) => '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">' + body + '</svg>'
const logo = (logoPath: string | null, width: number) => {
  h.brand = logoPath === null ? null : { logoPath, iconSlug: null }
  return GET(new NextRequest('https://example.invalid/logo?w=' + width), { params: Promise.resolve({ slug: 'fixture' }) })
}

describe('brand logo rendering for native clients', () => {
  it.each([
    ['path', 'M1 1H23V23H1Z'],
    ['document', svg('<title>Test shape</title><g><rect x="2" y="2" width="20" height="20"/></g>')],
    ['local gradient', svg('<defs><linearGradient id="a"><stop offset="0" stop-color="#246"/></linearGradient></defs><circle cx="12" cy="12" r="10" style="fill:url(#a)"/>')],
  ])('renders a %s as a nonempty square PNG', async (_, fixture) => {
    const res = await logo(fixture, 48)
    expect(res.status).toBe(200)
    expect(res.headers.get('content-type')).toBe('image/png')
    const image = sharp(Buffer.from(await res.arrayBuffer()))
    expect(await image.metadata()).toMatchObject({ format: 'png', width: 48, height: 48 })
    const { data, info } = await image.ensureAlpha().raw().toBuffer({ resolveWithObject: true })
    expect(data.some((value, i) => i % info.channels === info.channels - 1 && value > 0)).toBe(true)
  })

  it('keeps the existing 256 pixel size cap', async () => {
    const res = await logo('M1 1H23V23H1Z', 300)
    expect(await sharp(Buffer.from(await res.arrayBuffer())).metadata()).toMatchObject({ width: 256, height: 256 })
  })

  it.each([null, '', svg('<text>Unsupported lettering</text>')])('uses the native fallback for missing or unsupported artwork %#', async (fixture) => {
    const res = await logo(fixture, 48)
    expect(res.status).toBe(404)
    expect(await res.text()).toBe('')
  })
})
