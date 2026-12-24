#!/usr/bin/env bun
// Compares two sets of pictures, pixel by pixel. Exit 0 = the same, 1 = differences, 2 = nothing was compared.
//   bun scripts/baseline/pixel-diff.mjs <captureA>/shots <captureB>/shots [--only id] [--device phone] [--once]
// For every page that differs a file <name>.diff.png beside the second set shows the changed pixels in red. --once: never draw a page again.
import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import sharp from 'sharp'
import { args } from './args.mjs'
import { variants } from './pages.mjs'
import { captureDir, hashOf } from './seo-diff.mjs'

// The same browser draws the same page to the same pixels, so the limit is nought. LEVEL only absorbs a last-digit rounding of a colour.
export const LEVEL = 2
const REDRAWS = 3

const raw = async (file) => sharp(file).removeAlpha().raw().toBuffer({ resolveWithObject: true })

/** Pixels that differ, and the box around them in page coordinates. */
export async function comparePictures(fileA, fileB, diffFile, offset = 0) {
  const [a, b] = await Promise.all([raw(fileA), raw(fileB)])
  const { width, channels } = a.info
  if (width !== b.info.width || channels !== b.info.channels) return { pixels: Infinity, box: null }
  const height = Math.min(a.info.height, b.info.height)
  const mark = diffFile && Buffer.alloc(width * height * 3, 255)
  let pixels = 0, box = null
  for (let p = 0; p < width * height; p++) {
    const i = p * channels
    if (Math.abs(a.data[i] - b.data[i]) <= LEVEL && Math.abs(a.data[i + 1] - b.data[i + 1]) <= LEVEL && Math.abs(a.data[i + 2] - b.data[i + 2]) <= LEVEL) continue
    pixels++
    const x = p % width, y = ((p / width) | 0) + offset
    box = box ? [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)] : [x, y, x, y]
    if (mark) { mark[p * 3 + 1] = 0; mark[p * 3 + 2] = 0 }
  }
  if (pixels && mark) await sharp(mark, { raw: { width, height, channels: 3 } }).png().toFile(diffFile)
  return { pixels, box }
}

const readShot = (dir, name) => JSON.parse(readFileSync(join(dir, `${name}.json`), 'utf8'))

/** A picture of an older capture, or one drawn under other conditions, says nothing about this page. */
function stale(A, B, key, name) {
  const [a, b] = [readShot(A, name), readShot(B, name)]
  for (const [d, s] of [[A, a], [B, b]]) {
    const file = join(s.capture ?? dirname(d), `${key}.html`)
    if (!existsSync(file) || s.html !== hashOf(readFileSync(file, 'utf8'))) return `${basename(dirname(d))}: the picture is not of the captured HTML; run shoot.mjs`
  }
  return a.setup && a.setup === b.setup ? null : 'drawn with another browser, clock or mask list; run shoot.mjs for both'
}

const path = (s) => s.replace(/^https?:\/\/[^/]+/, '')
/** Entries of b that a does not have, counting repeats; two servers may differ in their own address. */
const added = (x, y) => { const left = x.map(path), b = y.map(path); return b.filter((x) => { const i = left.indexOf(x); if (i >= 0) left.splice(i, 1); return i < 0 }) }

/** Everything that differs between two pictures of one page, in words. */
async function comparePage(A, B, name) {
  const [a, b] = [readShot(A, name), readShot(B, name)]
  const found = []
  if (a.height !== b.height) found.push(`height ${a.height} → ${b.height}`)
  // React repairs a page whose HTML disagrees with its data, so the picture looks right; error #418 is what remains of the fault.
  for (const e of added(a.errors, b.errors)) found.push(`new page error: ${e.slice(0, 90)}`)
  const lost = added([...a.lost, ...a.broken], [...b.lost, ...b.broken])
  if (lost.length) found.push(`files not loaded: ${lost.slice(0, 3).join(' ')}`)
  const photosOnly = !found.length
  for (let n = 0; n < Math.min(a.tiles.length, b.tiles.length); n++) {
    const r = await comparePictures(join(A, a.tiles[n]), join(B, b.tiles[n]), join(B, `${name}.${n}.diff.png`), a.tops[n])
    if (r.pixels) found.push(`${r.pixels} pixels, box ${r.box?.join(',') ?? 'whole picture'}`)
  }
  return { found, photosOnly }
}

const SHOOT = fileURLToPath(new URL('./shoot.mjs', import.meta.url))
function redraw(capture, key, device, to) {
  const r = spawnSync('bun', [SHOOT, capture, '--only', key, '--device', device, '--out', to, '--jobs', '1'], { encoding: 'utf8' })
  if (r.status !== 0) throw new Error(`redraw of ${key} failed: ${r.stderr.trim().split('\n')[0]}`)
}

async function main() {
  const o = args({ only: '', device: '', once: false })
  if (o._.length !== 2) throw new Error('usage: pixel-diff.mjs <shotsA> <shotsB> [--only id] [--device phone|desktop] [--once]')
  if (o.device && !['phone', 'desktop'].includes(o.device)) throw new Error(`no device "${o.device}"`)
  const [A, B] = o._.map(captureDir)
  let compared = 0, changed = 0
  const missing = [], drawnAgain = []
  for (const v of variants({ only: o.only ? o.only.split(',') : null }).filter((x) => x.shots)) {
    for (const device of ['phone', 'desktop']) {
      if (o.device && o.device !== device) continue
      const name = `${v.key}.${device}`
      if (![A, B].every((d) => existsSync(join(d, `${name}.json`)))) { missing.push(name); continue }
      compared++
      const old = stale(A, B, v.key, name)
      if (old) { changed++; console.log(`✗ ${name}  ${old}`); continue }
      let { found, photosOnly } = await comparePage(A, B, name)
      // Chromium sometimes draws photos coarse on a busy machine. Both sides are then drawn again from their saved HTML, alone. A fault
      // that is always there survives that; one that comes and goes may not, so every page cleared this way is named below. Another height, a page
      // error or a lost file is never drawn again.
      for (let n = 1; found.length && photosOnly && !o.once && n <= REDRAWS; n++) {
        const tmp = mkdtempSync(join(tmpdir(), 'baseline-redraw-'))
        try {
          redraw(readShot(A, name).capture ?? dirname(A), v.key, device, join(tmp, 'a'))
          redraw(readShot(B, name).capture ?? dirname(B), v.key, device, join(tmp, 'b'))
          const again = await comparePage(join(tmp, 'a'), join(tmp, 'b'), name)
          if (!again.found.length) { drawnAgain.push(name); found = [] }
        } catch (e) { found.push(e.message) } finally { rmSync(tmp, { recursive: true, force: true }) }
      }
      const masked = Math.max(...[A, B].flatMap((d) => readShot(d, name).masked.map((x) => x.share)), 0)
      if (masked > 0.05) console.log(`  note ${name}: ${(masked * 100).toFixed(1)} % is masked and proves nothing`)
      if (found.length) { changed++; console.log(`✗ ${name}  ${found.join(' · ')}`) }
    }
  }
  console.log(`\n${compared} pictures compared, ${changed} differ, ${missing.length} missing${missing.length ? `: ${missing.join(', ')}` : ''}`)
  if (drawnAgain.length) console.log(`   ${drawnAgain.length} differed at first and were the same when drawn again: ${drawnAgain.join(', ')}`)
  if (!compared) process.exit(2)
  if (changed || missing.length) process.exit(1)
}
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) await main()
