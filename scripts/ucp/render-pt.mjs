#!/usr/bin/env node
// Renders ucp.eno.vn's 3D pictures ONCE, offline, with a PATH TRACER (owner, 2026-12-09: "much better 3d renderings … people
// should feel money"): scripts/ucp/render/pt.html (three.js WebGPU + three-gpu-pathtracer) in Google Chrome on this Mac's GPU →
// transparent PNG over CDP → sharp → public/ucp/3d/<name>-<w>.{avif,webp} + manifest.json (each picture's size, so the page
// reserves its box). The page never loads three.js or the tracer: only the finished pictures ship.
//
//   node scripts/ucp/render-pt.mjs              every job
//   node scripts/ucp/render-pt.mjs layer phone  only these
//   SAMPLES=64 node scripts/ucp/render-pt.mjs layer   a quick draft
//
// ⚠️ THE TRACER IS NOT A REPO DEPENDENCY. It lives in ~/eno-render-tools (three 0.187 + three-mesh-bvh + three-gpu-pathtracer,
// installed with --ignore-scripts; the owner approved the download 2026-12-09), served here under /tools/. ENO_RENDER_TOOLS
// points elsewhere. WebGPU needs real Chrome (CHROME=… to override), not chrome-headless-shell.
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { spawn } from 'node:child_process'
import path from 'node:path'
import os from 'node:os'
import sharp from 'sharp'

const ROOT = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..', '..')
const TOOLS = process.env.ENO_RENDER_TOOLS || path.join(os.homedir(), 'eno-render-tools', 'node_modules')
const OUT = path.join(ROOT, 'public', 'ucp', '3d')
const RENDER_DIR = path.join(ROOT, 'scripts', 'ucp', 'render')
const TMP = path.join(os.tmpdir(), 'ucp-render-pt')
const CHROME = process.env.CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'
const SAMPLES = Number(process.env.SAMPLES || 0) // 0 = each job's own

// [name, query, canvas w, h, output widths, samples]
const JOBS = [
  ['layer', 'scene=layer', 1400, 1400, [640, 1280], 1400],
  ['flow-shop', 'scene=shopfront', 900, 900, [240, 480], 900],
  ['flow-layer', 'scene=slab', 900, 900, [240, 480], 900],
  ['flow-agents', 'scene=agents', 900, 900, [240, 480], 900],
  ...['phone', 'coffee', 'lantern', 'scooter', 'laptop', 'qr', 'truck', 'parcel'].map((o) => [o, `obj=${o}`, 900, 900, [220, 440], 900]),
]

if (!existsSync(path.join(TOOLS, 'three-gpu-pathtracer'))) { console.error(`no path tracer at ${TOOLS} (see the header)`); process.exit(1) }
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.json': 'application/json', '.wgsl': 'text/plain' }
const server = createServer(async (req, res) => {
  const url = decodeURIComponent(new URL(req.url, 'http://x').pathname)
  // Only the render page's folder and the tools, even on localhost. Checked on the RESOLVED path: a decoded `..%2f` in the URL
  // would pass a prefix test on the URL itself.
  const [base, rel] = url.startsWith('/tools/') ? [TOOLS, url.slice(7)] : [RENDER_DIR, url.replace(/^\/scripts\/ucp\/render\//, '')]
  const p = path.resolve(base, '.' + path.sep + rel)
  if (!url.startsWith('/tools/') && !url.startsWith('/scripts/ucp/render/')) { res.writeHead(403).end(); return }
  if (!p.startsWith(base + path.sep) || p.slice(base.length).split(path.sep).some((seg) => seg.startsWith('.'))) { res.writeHead(403).end(); return }
  try { const b = await readFile(p); res.writeHead(200, { 'content-type': MIME[path.extname(p)] || 'application/octet-stream' }).end(b) } catch { res.writeHead(404).end() }
})
await new Promise((r) => server.listen(0, '127.0.0.1', r))
const port = server.address().port
await mkdir(TMP, { recursive: true })
await mkdir(OUT, { recursive: true })

const DEBUG_PORT = 9440
const browser = spawn(CHROME, ['--headless=new', `--user-data-dir=${path.join(TMP, 'profile')}`, '--enable-unsafe-webgpu', '--force_high_performance_gpu',
  '--use-angle=metal', '--hide-scrollbars', `--remote-debugging-port=${DEBUG_PORT}`, '--window-size=1600,1200', 'about:blank'], { stdio: 'ignore' })
let target
for (let i = 0; i < 50 && !target; i++) {
  await new Promise((r) => setTimeout(r, 200))
  try { target = (await (await fetch(`http://127.0.0.1:${DEBUG_PORT}/json`)).json()).find((t) => t.type === 'page') } catch { /* not up yet */ }
}
process.on('exit', () => browser.kill())
process.on('uncaughtException', (e) => { console.error(e); process.exit(1) })
process.on('unhandledRejection', (e) => { console.error(e); process.exit(1) })
if (!target) { console.error('chrome did not start'); process.exit(1) }
const ws = new WebSocket(target.webSocketDebuggerUrl)
await new Promise((r) => ws.addEventListener('open', r))
let seq = 0
const pending = new Map()
const logs = []
ws.addEventListener('message', (e) => {
  const m = JSON.parse(e.data)
  if (m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id) }
  if (m.method === 'Runtime.consoleAPICalled') logs.push(m.params.args.map((a) => a.value ?? a.description).join(' '))
  if (m.method === 'Runtime.exceptionThrown') logs.push('EXCEPTION ' + (m.params.exceptionDetails.exception?.description || m.params.exceptionDetails.text))
})
const cdp = (method, params = {}) => new Promise((r) => { const id = ++seq; pending.set(id, r); ws.send(JSON.stringify({ id, method, params })) })
const evaluate = async (expression) => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result?.result?.value
await cdp('Runtime.enable')
await cdp('Page.enable')
await cdp('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } })

const manifestPath = path.join(OUT, 'manifest.json')
const manifest = existsSync(manifestPath) ? JSON.parse(await readFile(manifestPath, 'utf8')) : {}
const only = process.argv.slice(2)
const failed = []
for (const [name, query, w, h, widths, samples] of JOBS) {
  if (only.length && !only.includes(name)) continue
  const n = SAMPLES || samples
  await cdp('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false })
  logs.length = 0
  const t0 = Date.now()
  // The last page's title still reads "done" until the new page replaces it: clear it first, so a poll cannot save the wrong picture.
  await evaluate("document.title = 'loading'")
  await cdp('Page.navigate', { url: `http://127.0.0.1:${port}/scripts/ucp/render/pt.html?${query}&w=${w}&h=${h}&samples=${n}` })
  let state = ''
  for (let i = 0; i < 3600; i++) { // ≤ 30 min a picture
    await new Promise((r) => setTimeout(r, 500))
    state = String(await evaluate('document.title'))
    if (state === 'done' || state.startsWith('error')) break
  }
  if (state !== 'done') { console.error(`${name}: ${state}\n${logs.slice(-8).join('\n')}`); failed.push(name); continue }
  const shot = await cdp('Page.captureScreenshot', { format: 'png', clip: { x: 0, y: 0, width: w, height: h, scale: 1 } })
  const png = path.join(TMP, `${name}.png`)
  await writeFile(png, Buffer.from(shot.result.data, 'base64'))
  const trimmed = await sharp(png).trim({ threshold: 2 }).extend({ top: 10, bottom: 10, left: 10, right: 10, background: { r: 0, g: 0, b: 0, alpha: 0 } }).png().toBuffer()
  const meta = await sharp(trimmed).metadata()
  for (const ow of widths) {
    const img = sharp(trimmed).resize({ width: Math.min(ow, meta.width) })
    await img.clone().avif({ quality: 62, effort: 6 }).toFile(path.join(OUT, `${name}-${ow}.avif`))
    await img.clone().webp({ quality: 82, alphaQuality: 92 }).toFile(path.join(OUT, `${name}-${ow}.webp`))
  }
  manifest[name] = { w: meta.width, h: meta.height, widths }
  console.log(`${name}: ${meta.width}×${meta.height}, ${n} samples, ${Math.round((Date.now() - t0) / 1000)} s  (${png})`)
}
await writeFile(manifestPath, JSON.stringify(manifest, null, 1) + '\n')
ws.close()
browser.kill()
server.close()
if (failed.length) { console.error(`failed: ${failed.join(', ')}`); process.exitCode = 1 }
