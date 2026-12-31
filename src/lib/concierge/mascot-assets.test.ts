import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import sharp from 'sharp'
import { describe, expect, it } from 'vitest'
import * as assets from './mascot-assets'

const bytes = (url: string) => readFileSync('public' + url.split('?')[0])

describe('the shipped Blood guide', () => {
  it('stamps each immutable asset with its own contents', () => {
    for (const url of Object.values(assets)) {
      const stamp = createHash('sha256').update(bytes(url)).digest('hex').slice(0, 8)
      expect(url.endsWith('?v=' + stamp)).toBe(true)
    }
  })

  it.each([
    [assets.GUIDE_MARK, 1, 1],
    [assets.GUIDE_STILL, 1, 1],
    [assets.GUIDE_WALK, 6, 4],
    [assets.GUIDE_VOICE, 6, 4],
  ] as const)('keeps the bird inside every tile of %s', async (url, columns, rows) => {
    const { data, info } = await sharp(bytes(url)).extractChannel(3).raw().toBuffer({ resolveWithObject: true })
    const size = info.width / columns
    expect(size).toBe(info.height / rows)
    expect(Number.isInteger(size)).toBe(true)
    // Interpolation can sample the neighbouring tile when the page zooms.
    // Allow faint compression noise but no clipped feathers or empty poses.
    for (let i = 0; i < columns * rows; i++) {
      const at = (i % columns) * size + Math.floor(i / columns) * size * info.width
      let rim = 0
      for (let j = 0; j < size; j++) {
        const y = at + j * info.width
        rim = Math.max(rim, data[y], data[y + size - 1], data[at + j], data[at + j + (size - 1) * info.width])
      }
      expect(rim).toBeLessThan(16)
      const center = Math.floor(size / 2)
      expect(data[at + center * (info.width + 1)]).toBeGreaterThan(240)
    }
  })

  it('keeps the first walk and the voice window within their asset budgets', () => {
    const shared = bytes(assets.GUIDE_STILL).length + bytes(assets.GUIDE_MOTION).length
    expect(shared + bytes(assets.GUIDE_MARK).length + bytes(assets.GUIDE_WALK).length).toBeLessThan(56_000)
    expect(shared + bytes(assets.GUIDE_VOICE).length).toBeLessThan(125_000)
  })

  it('runs without imports, stays on the right sheet and comes to rest', () => {
    const wasm = new WebAssembly.Module(Uint8Array.from(bytes(assets.GUIDE_MOTION)))
    expect(WebAssembly.Module.imports(wasm)).toEqual([])
    const engine = new WebAssembly.Instance(wasm).exports as Record<string, (...args: number[]) => number>
    engine.__wasm_call_ctors?.()
    for (const dir of [0, 1]) {
      let ms = 0
      let count = 0
      while (ms < 5000) {
        const code = engine.roam(ms, 140, dir)
        const delay = (code >>> 8) & 65535
        expect(code & 255).toBeLessThan(36)
        expect(code >>> 24).toBeLessThanOrEqual(140)
        if (!delay) break
        ms += delay
        count++
      }
      expect(count).toBeGreaterThan(60)
      expect(ms).toBeLessThan(5000)
      expect(engine.roam(ms, 140, dir) >>> 24).toBe(dir ? 140 : 0)
    }
    for (const state of [0, 1, 4, 5, 6]) {
      for (let ms = 0; ms < 9500; ms += 83) {
        const frame = engine.sample(state, ms) & 255
        expect(frame < 12 || (frame >= 36 && frame < 48)).toBe(true)
      }
    }
    expect(engine.speech(0, 0) & 255).toBe(40)
    expect(engine.speech(0, 100) & 255).toBe(43)
    expect(engine.speech(3000, 0) & 255).toBe(46)
    expect(engine.speech(3000, 100) & 255).toBe(47)
  })
})
