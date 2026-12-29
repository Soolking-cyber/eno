/**
 * Search by photo and the post form's "Autofill from photo" take JPEG, PNG and WebP BYTES only, like the upload routes
 * (core/media.sniff.test.ts): the file is named by its first bytes before sharp is called, whatever its label says.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { NextRequest } from 'next/server'
import { jpegWithScans } from '@/test/jpeg-with-scans'

const h = vi.hoisted(() => ({ sharpCalls: 0, modelCalls: 0 }))
vi.mock('server-only', () => ({}))
vi.mock('sharp', async (original) => {
  const real = (await original<typeof import('sharp')>()).default
  return { default: Object.assign((...a: Parameters<typeof real>) => { h.sharpCalls++; return real(...a) }, real) }
})
vi.mock('@/lib/ai-guard', () => ({ aiGuard: async () => ({ ok: true, profileId: 'p1' }), aiGuardOrGuest: async () => ({ ok: true }) }))
vi.mock('@/lib/gemini', () => ({
  GEMINI_MODEL: 'test-model',
  getGemini: () => ({ models: { generateContent: async () => { h.modelCalls++; return { text: '{}' } } } }),
}))

const real = (await vi.importActual<typeof import('sharp')>('sharp')).default
const photo = () => real({ create: { width: 48, height: 32, channels: 3, background: { r: 200, g: 120, b: 40 } } })
const SVG = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="48" height="32"><rect width="48" height="32" fill="red"/></svg>')

/** An iPhone photo's first bytes. */
const HEIC = Buffer.concat([Buffer.from([0, 0, 0, 0x18]), Buffer.from('ftypheic'), Buffer.alloc(64)])

const ROUTES = {
  classify: (await import('./classify/route')).POST,
  'visual-search': (await import('./visual-search/route')).POST,
}
const send = (route: keyof typeof ROUTES, bytes: Buffer, type: string) => {
  const body = new FormData()
  body.append('file', new File([new Uint8Array(bytes)], 'photo', { type }))
  return ROUTES[route](new NextRequest(`https://eno.vn/api/ai/${route}`, { method: 'POST', body }))
}

beforeEach(() => {
  h.sharpCalls = 0; h.modelCalls = 0
  vi.spyOn(console, 'warn').mockImplementation(() => {})
})

describe.each(Object.keys(ROUTES) as (keyof typeof ROUTES)[])('/api/ai/%s', (route) => {
  it('reads a JPEG, a PNG and a WebP, whatever the label says', async () => {
    for (const bytes of [await photo().jpeg().toBuffer(), await photo().png().toBuffer(), await photo().webp().toBuffer()]) {
      const before = h.modelCalls
      const res = await send(route, bytes, 'application/octet-stream')
      expect(h.modelCalls).toBe(before + 1)
      expect((await res.json()).error).not.toBe('decode_failed')
    }
  })

  it('⛔ refuses SVG, GIF, TIFF, AVIF and HEIC labelled image/jpeg: sharp and the model are never called', async () => {
    const others = { svg: SVG, gif: await photo().gif().toBuffer(), tiff: await photo().tiff().toBuffer(), avif: await photo().avif().toBuffer(), heic: HEIC }
    for (const [name, bytes] of Object.entries(others)) {
      const res = await send(route, bytes, 'image/jpeg')
      expect(res.status, name).toBe(400)
      expect((await res.json()).error, name).toBe('decode_failed')
    }
    expect(h.sharpCalls).toBe(0)
    expect(h.modelCalls).toBe(0)
  })

  it('refuses a JPEG with more scans than a photo has, before sharp', async () => {
    const res = await send(route, jpegWithScans(await photo().jpeg().toBuffer(), 300), 'image/jpeg')
    expect([res.status, (await res.json()).error]).toEqual([400, 'decode_failed'])
    expect(h.sharpCalls).toBe(0)
  })
})
