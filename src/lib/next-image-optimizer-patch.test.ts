import { describe, it, expect, vi } from 'vitest'
import Module, { createRequire } from 'node:module'
import { EventEmitter } from 'node:events'
import { existsSync, promises as fsPromises, mkdirSync, mkdtempSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { ANIM_NATIVE, FIXED_IN, HIT_AFTER, HIT_BEFORE, SCAN_AFTER, SCAN_BEFORE, SET_AFTER, SET_BEFORE, WRITE_AFTER, WRITE_BEFORE, checkIsAnimated, classifyAnim, classifyScan, hasDroppedRequestFix, patchImageOptimizer } from '../../scripts/patch-next-image-optimizer.mjs'

/**
 * ⛔ THE NEXT 16.3.x `/_next/image` WEDGE (vercel/next.js#98168): one dropped request for a local file hung its variant
 * until the server restarted. Next fixed it in 16.4 and the backport this repo carried was deleted on 2026-12-20. This
 * runs the INSTALLED Next's own `fetchInternalImage` + `serveStatic` against a requester whose socket is already dead.
 * The module is compiled AT the real file's path, so its relative requires resolve to the real Next beside it. That
 * keeps this independent of whether `npm run build` has patched node_modules yet: CI's unit job restores node_modules
 * from a cache and never builds.
 */
const require = createRequire(import.meta.url)
const FILE = require.resolve('next/dist/server/image-optimizer.js')
const { resetDiskLRU } = require('next/dist/server/lib/disk-lru-cache.external') as { resetDiskLRU: () => void }
const { serveStatic } = require('next/dist/server/serve-static') as {
  serveStatic: (req: unknown, res: unknown, file: string, opts: { root: string }) => Promise<void>
}
type Optimizer = {
  fetchInternalImage: (href: string, req: unknown, res: unknown, handle: (req: unknown, res: unknown) => Promise<void>, config: { maximumResponseBody: number, maximumRedirects: number }) => Promise<{ buffer: Buffer }>
}

function compile(source: string): Optimizer {
  const M = Module as unknown as { _nodeModulePaths(dir: string): string[] }
  const m = new Module(FILE) as Module & { _compile(src: string, file: string): void }
  m.filename = FILE
  m.paths = M._nodeModulePaths(path.dirname(FILE))
  m._compile(source, FILE)
  return m.exports as Optimizer
}

const installed = readFileSync(FILE, 'utf8')
const { version: NEXT_VERSION } = require('next/package.json') as { version: string }

const root = mkdtempSync(path.join(tmpdir(), 'eno-img-wedge-'))
const PNG = Buffer.from('89504e470d0a1a0a0000000d4948445200000001000000010806000000', 'hex')
writeFileSync(path.join(root, 'icon.png'), PNG)

/** One internal read of `/icon.png`, raced against `ms`. `writable:false` = the browser has gone. Next >= 16.4's signature. */
function read(opt: Optimizer, writable: boolean, ms: number) {
  const socket = Object.assign(new EventEmitter(), { writable, destroyed: !writable, encrypted: false, remoteAddress: '127.0.0.1' })
  return Promise.race([
    opt.fetchInternalImage('/icon.png', { method: 'GET', socket }, {}, (req, res) => serveStatic(req, res, 'icon.png', { root }), { maximumResponseBody: 50_000_000, maximumRedirects: 3 })
      .then((r) => ({ settled: true as const, bytes: r.buffer.length })),
    new Promise<{ settled: false }>((resolve) => setTimeout(() => resolve({ settled: false }), ms)),
  ])
}

/** The runner stage's guard, as the Dockerfile writes it: true when the file may ship. */
const RUNNER_GUARD_BAD = /socket: _req\.socket,\s*maximumResponseBody/
const RUNNER_GUARD_GOOD = /MockedResponse\(\{\s*maximumResponseBody(?::\s*[\w.]+)?\s*\}\)/
const runnerAccepts = (s: string) => !RUNNER_GUARD_BAD.test(s) && RUNNER_GUARD_GOOD.test(s)

describe('a dropped request no longer wedges a /_next/image variant (vercel/next.js#98168, in Next since 16.4)', () => {
  it('the installed Next has the fix, and the build refuses one older than 16.4', () => {
    expect(hasDroppedRequestFix(NEXT_VERSION), `next ${NEXT_VERSION}`).toBe(true)
    expect(FIXED_IN).toEqual([16, 4])
    expect(hasDroppedRequestFix('16.3.8')).toBe(false)
    expect(hasDroppedRequestFix('16.4.0')).toBe(true)
    expect(hasDroppedRequestFix('16.5.3')).toBe(true)
    expect(hasDroppedRequestFix('17.0.0')).toBe(true)
    expect(hasDroppedRequestFix('15.9.9')).toBe(false)
  })

  it('a dropped read settles with the whole file, and a live one too', async () => {
    const opt = compile(installed)
    expect(await read(opt, false, 3_000)).toEqual({ settled: true, bytes: PNG.length })
    expect(await read(opt, true, 3_000)).toEqual({ settled: true, bytes: PNG.length })
  })

  it('runs first in every build, and the runner image refuses the vulnerable shape', () => {
    const pkg = JSON.parse(readFileSync('package.json', 'utf8')) as { scripts: Record<string, string> }
    expect(pkg.scripts.build.startsWith('node scripts/patch-next-image-optimizer.mjs && ')).toBe(true)
    const dockerfile = readFileSync('Dockerfile', 'utf8')
    const runner = dockerfile.slice(dockerfile.indexOf('AS runner'))
    expect(runner).toContain("node_modules/next/dist/server/image-optimizer.js")
    // The Dockerfile carries these two regexes verbatim; the installed Next passes, 16.3.x as shipped does not,
    // and neither does a response mock that is handed the socket.
    expect(runner).toContain(RUNNER_GUARD_BAD.source)
    expect(runner).toContain(RUNNER_GUARD_GOOD.source)
    expect(runnerAccepts(installed)).toBe(true)
    expect(runnerAccepts('const mocked = (0, _mockrequest.createRequestResponseMocks)({\n url: href,\n method,\n socket: _req.socket,\n maximumResponseBody\n });')).toBe(false)
    expect(runnerAccepts('res: new _mockrequest.MockedResponse({\n maximumResponseBody: imagesConfig.maximumResponseBody,\n socket: _req.socket\n })')).toBe(false)
    expect(runnerAccepts('res: new _mockrequest.MockedResponse({\n maximumResponseBody\n })')).toBe(true)
    expect(runner).toContain('eno-patch: image cache scan')
  })
})

/**
 * ⛔ EVERY PHOTO WAITED FOR A SCAN OF THE WHOLE IMAGE CACHE AFTER A RESTART. Same method as above: the installed
 * Next's own ImageOptimizerCache, compiled as shipped and patched, with an LRU promise that never settles standing
 * in for a scan still running.
 */
describe('the image cache scan after a restart', () => {
  type Cache = {
    cacheDiskLRU: Promise<unknown>
    get(key: string): Promise<{ value: { buffer: Buffer } } | null>
    set(key: string, value: unknown, opts: { cacheControl: { revalidate: number } }): Promise<void>
  }
  type Compiled = { ImageOptimizerCache: new (o: unknown) => Cache }
  const shippedScan = [[SCAN_AFTER, SCAN_BEFORE], [HIT_AFTER, HIT_BEFORE], [SET_AFTER, SET_BEFORE], [WRITE_AFTER, WRITE_BEFORE]].reduce((s, [a, b]) => s.replace(a, () => b), installed)
  const patchedScan = patchImageOptimizer(shippedScan).source
  const BODY = Buffer.from('fake image bytes')
  const config = { images: { minimumCacheTTL: 60, maximumDiskCacheSize: undefined }, experimental: { isrFlushToDisk: true } }
  const seeded = (keys: string[]) => {
    const distDir = mkdtempSync(path.join(tmpdir(), 'eno-img-scan-'))
    for (const k of keys) {
      const dir = path.join(distDir, 'cache', 'images', k)
      mkdirSync(dir, { recursive: true })
      writeFileSync(path.join(dir, `60.${Date.now() + 60_000}.etag.up.webp`), BODY)
    }
    return distDir
  }
  const cacheFrom = (source: string, distDir: string) => {
    resetDiskLRU()
    return new (compile(source) as unknown as Compiled).ImageOptimizerCache({ distDir, nextConfig: config })
  }
  const stuck = (c: Cache) => { c.cacheDiskLRU = new Promise(() => {}) }
  const race = <T,>(p: Promise<T>) => Promise.race([p.then((v) => ({ settled: true as const, v })), new Promise<{ settled: false }>((r) => setTimeout(() => r({ settled: false }), 400))])
  const entry = { kind: 'IMAGE', etag: 'e', buffer: BODY, extension: 'webp', upstreamEtag: 'u' }

  it('recognises the installed Next', () => {
    expect(classifyScan(shippedScan)).toBe('unpatched')
    expect(classifyScan(patchedScan)).toBe('patched')
    expect(patchImageOptimizer(patchedScan).source).toBe(patchedScan)
  })

  it('CONTROL: as shipped, a cached photo and a new one both wait for the scan', async () => {
    const c = cacheFrom(shippedScan, seeded(['hit']))
    stuck(c)
    expect((await race(c.get('hit'))).settled).toBe(false)
    expect((await race(c.set('new', entry, { cacheControl: { revalidate: 60 } }))).settled).toBe(false)
  })

  it('patched, neither waits, and the new photo is on disk', async () => {
    const distDir = seeded(['hit'])
    const c = cacheFrom(patchedScan, distDir)
    stuck(c)
    const hit = await race(c.get('hit'))
    expect(hit.settled && hit.v?.value.buffer.equals(BODY)).toBe(true)
    expect((await race(c.set('new', entry, { cacheControl: { revalidate: 60 } }))).settled).toBe(true)
    expect(readdirSync(path.join(distDir, 'cache', 'images', 'new'))).toHaveLength(1)
  })

  it('when a slow scan ends, a promotion and a new photo reach the LRU', async () => {
    const c = cacheFrom(patchedScan, seeded(['hit']))
    let finish!: (lru: unknown) => void
    c.cacheDiskLRU = new Promise((r) => { finish = r })
    await c.get('hit')
    await c.set('new', entry, { cacheControl: { revalidate: 60 } })
    const lru = { get: vi.fn(), set: vi.fn(() => true) }
    finish(lru)
    await new Promise((r) => setTimeout(r, 0))
    expect(lru.get).toHaveBeenCalledWith('hit')
    expect(lru.set).toHaveBeenCalledWith('new', BODY.byteLength)
  })

  it('a photo the LRU refuses when the scan ends is taken off the disk', async () => {
    const distDir = seeded([])
    const c = cacheFrom(patchedScan, distDir)
    let finish!: (lru: unknown) => void
    c.cacheDiskLRU = new Promise((r) => { finish = r })
    await c.set('big', entry, { cacheControl: { revalidate: 60 } })
    expect(existsSync(path.join(distDir, 'cache', 'images', 'big'))).toBe(true)
    finish({ get: vi.fn(), set: vi.fn(() => false) })
    await vi.waitFor(() => expect(existsSync(path.join(distDir, 'cache', 'images', 'big'))).toBe(false))
  })

  it('a scan that ends in the middle of the write: the refused photo still comes off the disk', async () => {
    const distDir = seeded([])
    const c = cacheFrom(patchedScan, distDir)
    let finish!: (lru: unknown) => void
    c.cacheDiskLRU = new Promise((r) => { finish = r })
    const real = fsPromises.writeFile
    const write = vi.spyOn(fsPromises, 'writeFile').mockImplementation(async (...args: Parameters<typeof real>) => {
      finish({ get: vi.fn(), set: vi.fn(() => false) })
      await new Promise((r) => setTimeout(r, 20))
      return real(...args)
    })
    await c.set('big', entry, { cacheControl: { revalidate: 60 } })
    write.mockRestore()
    await vi.waitFor(() => expect(existsSync(path.join(distDir, 'cache', 'images', 'big'))).toBe(false))
  })

  it('once the scan is done Next still refuses what the LRU cannot hold, and an empty image', async () => {
    const distDir = seeded([])
    resetDiskLRU()
    const c = new (compile(patchedScan) as unknown as Compiled).ImageOptimizerCache({ distDir, nextConfig: { ...config, images: { ...config.images, maximumDiskCacheSize: 4 } } })
    await c.cacheDiskLRU
    await c.set('big', entry, { cacheControl: { revalidate: 60 } })
    expect(existsSync(path.join(distDir, 'cache', 'images', 'big'))).toBe(false)
    await c.set('empty', { ...entry, buffer: Buffer.alloc(0) }, { cacheControl: { revalidate: 60 } })
    expect(existsSync(path.join(distDir, 'cache', 'images', 'empty'))).toBe(false)
  })

  it('the scan reads past its first batch of 64', async () => {
    const keys = Array.from({ length: 130 }, (_, i) => `k${i}`)
    const lru = (await cacheFrom(patchedScan, seeded(keys)).cacheDiskLRU) as { has(k: string): boolean; size: number }
    for (const k of keys) expect(lru.has(k), k).toBe(true)
  })

  it('the scan learns the same entries from sizes alone, and reads no image', async () => {
    const distDir = seeded(['a', 'b', 'c'])
    const empty = path.join(distDir, 'cache', 'images', 'empty')
    mkdirSync(empty)
    writeFileSync(path.join(empty, `60.${Date.now() + 60_000}.etag.up.webp`), '')
    mkdirSync(path.join(distDir, 'cache', 'images', 'no-file'))
    const reads = vi.spyOn(fsPromises, 'readFile')
    const lru = (await cacheFrom(patchedScan, distDir).cacheDiskLRU) as { has(k: string): boolean; currentSize: number; size: number }
    expect(reads).not.toHaveBeenCalled()
    reads.mockRestore()
    for (const k of ['a', 'b', 'c']) expect(lru.has(k), k).toBe(true)
    for (const k of ['empty', 'no-file']) expect(lru.has(k), k).toBe(false)
    expect(lru.currentSize).toBe(3 * BODY.byteLength)
  })
})

/**
 * The WebP animation check (2026-11-29): up to Next 16.3, Next read any "ANIM" byte run as an animated WebP and sent the
 * original for every width, and scripts/patch-next-image-optimizer.mjs patched it. Next 16.5 reads the VP8X header's animation
 * flag itself (2026-12-20), so the patch is gone and this runs NEXT'S OWN installed module against the same cases: a Next
 * upgrade that brings the old behaviour back fails here, not in production.
 */
describe('the webp ANIM check reads the VP8X header, not the whole file', () => {
  const installedFile = require.resolve('next/dist/compiled/is-animated/index.js')
  const installed = readFileSync(installedFile, 'utf8')
  const isAnimated = createRequire(installedFile)(installedFile) as (b: Buffer) => boolean
  const riff = (chunks: Buffer) => Buffer.concat([Buffer.from('RIFF'), Buffer.alloc(4), Buffer.from('WEBP'), chunks])
  /** A still lossy WebP whose compressed data happens to hold "ANIM" (the measured Saigon Cribs photo had it at 82,491). */
  const stillWithAnimBytes = riff(Buffer.concat([Buffer.from('VP8 '), Buffer.alloc(4), Buffer.alloc(40, 7), Buffer.from('ANIM'), Buffer.alloc(40, 9)]))
  const vp8x = (flags: number) => {
    const head = Buffer.alloc(14); head.write('VP8X', 0); head[8] = flags
    return riff(Buffer.concat([head, Buffer.from('ANIM'), Buffer.alloc(16)]))
  }
  it("the installed Next reads the VP8X flag itself, and the build's check knows it", () => {
    expect(classifyAnim(installed)).toBe('native')
    expect(installed.split(ANIM_NATIVE).length).toBe(2)
    expect(() => checkIsAnimated(installed)).not.toThrow()
  })
  it('only a VP8X file with the animation flag is animated', () => {
    expect(isAnimated(stillWithAnimBytes)).toBe(false)
    expect(isAnimated(vp8x(0x02))).toBe(true)
    expect(isAnimated(vp8x(0x12))).toBe(true)
    expect(isAnimated(vp8x(0x10))).toBe(false) // alpha only
  })
  it('an APNG is still animated, a plain PNG is not', () => {
    const chunk = (type: string, data: Buffer = Buffer.alloc(0)) => {
      const len = Buffer.alloc(4); len.writeUInt32BE(data.length)
      return Buffer.concat([len, Buffer.from(type), data, Buffer.alloc(4)]) // CRC unread by the check
    }
    const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
    const ihdr = chunk('IHDR', Buffer.alloc(13))
    const apng = Buffer.concat([sig, ihdr, chunk('acTL', Buffer.alloc(8)), chunk('fcTL', Buffer.alloc(26)), chunk('IDAT', Buffer.alloc(4)), chunk('fcTL', Buffer.alloc(26)), chunk('fdAT', Buffer.alloc(8)), chunk('IEND')])
    const png = Buffer.concat([sig, ihdr, chunk('IDAT', Buffer.alloc(4)), chunk('IEND')])
    expect(isAnimated(apng)).toBe(true)
    expect(isAnimated(png)).toBe(false)
  })
  it("the build stops on a Next whose WebP check no longer reads the flag (the pre-16.5 'ANIM anywhere' scan)", () => {
    const old = 'r.isAnimated=function(e){var r=[65,78,73,77];for(var t=0;t<e.length;t++){for(var a=0;a<r.length;a++){if(e[t+a]!==r[a]){break}}if(a===r.length){return true}}return false}'
    expect(classifyAnim(old)).toBe('unknown')
    expect(() => checkIsAnimated(old)).toThrow(/no longer reads the VP8X animation flag/)
  })
})
