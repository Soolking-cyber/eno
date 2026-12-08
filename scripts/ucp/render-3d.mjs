#!/usr/bin/env node
// Renders ucp.eno.vn's 3D pictures ONCE, offline: scripts/ucp/render/index.html (three.js) in headless Chrome → transparent
// PNGs → sharp → public/ucp/3d/<name>.{avif,webp} (trimmed, two widths) + public/ucp/3d/manifest.json (each picture's size,
// so the page reserves its box: no layout shift). The page never loads three.js (plan review, 2026-12-09).
//   node scripts/ucp/render-3d.mjs            all of them
//   node scripts/ucp/render-3d.mjs phone hat  only these
// Needs a chrome-headless-shell (puppeteer's cache, or CHROME=/path). Not part of the build: the outputs are committed.
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile, readdir } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import path from 'node:path'
import os from 'node:os'
import sharp from 'sharp'

const run = promisify(execFile)
const ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..', '..')
const OUT = path.join(ROOT, 'public', 'ucp', '3d')
const TMP = await (async () => { const d = path.join(os.tmpdir(), 'ucp-render'); await mkdir(d, { recursive: true }); return d })()

async function chrome() {
  if (process.env.CHROME) return process.env.CHROME
  const base = path.join(os.homedir(), '.cache', 'puppeteer', 'chrome-headless-shell')
  for (const v of (await readdir(base)).sort().reverse()) {
    for (const sub of await readdir(path.join(base, v))) { const p = path.join(base, v, sub, 'chrome-headless-shell'); if (existsSync(p)) return p }
  }
  throw new Error('no chrome-headless-shell: npx puppeteer browsers install chrome-headless-shell, or CHROME=…')
}

// What to render: [name, query, width, height, output widths]
const OBJECTS = ['phone', 'laptop', 'hat', 'coffee', 'lantern', 'helmet', 'bag', 'chair', 'keys', 'scooter']
const JOBS = [
  ...OBJECTS.map((o) => [o, `obj=${o}`, 900, 900, [220, 440]]),
  ...Array.from({ length: 8 }, (_, i) => [`tile-${i}`, `tile=${i}`, 900, 900, [260, 520]]),
  ['shophouse', 'scene=shophouse&pad=1.05', 900, 1100, [360, 720]],
]

const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.json': 'application/json' }
const server = createServer(async (req, res) => {
  const p = path.join(ROOT, decodeURIComponent(new URL(req.url, 'http://x').pathname))
  if (!p.startsWith(ROOT)) { res.writeHead(403).end(); return }
  try { const b = await readFile(p); res.writeHead(200, { 'content-type': MIME[path.extname(p)] || 'application/octet-stream' }).end(b) } catch { res.writeHead(404).end() }
})
await new Promise((r) => server.listen(0, '127.0.0.1', r))
const port = server.address().port
const bin = await chrome()
const only = process.argv.slice(2)
await mkdir(OUT, { recursive: true })
const manifestPath = path.join(OUT, 'manifest.json')
const manifest = existsSync(manifestPath) ? JSON.parse(await readFile(manifestPath, 'utf8')) : {}

for (const [name, query, w, h, widths] of JOBS) {
  if (only.length && !only.includes(name)) continue
  const png = path.join(TMP, `${name}.png`)
  await run(bin, ['--headless', '--disable-gpu-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--hide-scrollbars', `--window-size=${w},${h}`,
    '--default-background-color=00000000', '--virtual-time-budget=10000', `--screenshot=${png}`, `http://127.0.0.1:${port}/scripts/ucp/render/index.html?${query}&w=${w}&h=${h}`], { timeout: 120_000 })
  // Trimmed to the object (a little air kept), then each width as AVIF and WebP.
  const trimmed = await sharp(png).trim({ threshold: 1 }).extend({ top: 8, bottom: 8, left: 8, right: 8, background: { r: 0, g: 0, b: 0, alpha: 0 } }).png().toBuffer()
  const meta = await sharp(trimmed).metadata()
  for (const ow of widths) {
    const img = sharp(trimmed).resize({ width: Math.min(ow, meta.width) })
    await img.clone().avif({ quality: 58, effort: 6 }).toFile(path.join(OUT, `${name}-${ow}.avif`))
    await img.clone().webp({ quality: 78, alphaQuality: 90 }).toFile(path.join(OUT, `${name}-${ow}.webp`))
  }
  manifest[name] = { w: meta.width, h: meta.height, widths }
  console.log(`${name}: ${meta.width}×${meta.height}`)
}
await writeFile(manifestPath, JSON.stringify(manifest, null, 1) + '\n')
server.close()
