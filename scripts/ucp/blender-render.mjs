#!/usr/bin/env node
/**
 * ucp.eno.vn 3D pictures, modelled and rendered in Blender (owner, 2026-12-09: "download blender try again … simple 3d icons").
 * Blender runs headless per job (scripts/ucp/blender/scenes.py builds the scene from lib.py + objects.py) into a scratch PNG; sharp
 * then trims it (or not), writes AVIF + WebP at each width (never upscaling) into public/ucp/3d/ and records the size in
 * manifest.json, which src/components/ucp/renders.tsx reads. The page never loads a 3D library.
 *
 *   node scripts/ucp/blender-render.mjs hero-front pz-cafe …   (or a group: hero | plaza | price | mission | api | buy | all)
 *   flags: --samples N (default 128) · --pct P (preview at P% size, writes nothing to public/) · --capture (re-shoot eno.vn)
 *          · --reuse (re-encode the last scratch PNG, no Blender)
 *
 * Needs Blender 4.5 LTS (BLENDER env, default /Applications/Blender.app/Contents/MacOS/Blender). Cycles on the CPU with
 * OpenImageDenoise (Blender 4.5 has no Metal for the AMD GPU in this Mac). The laptop and phone screens show eno.vn's LAYOUT,
 * shot with Playwright into the scratch folder with every listing photo blanked and its words turned to skeleton bars
 * (SKELETON_CSS below): the renders are published, and sellers' photos and words are not eno's to publish.
 */
import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { mkdir, readFile, writeFile, copyFile } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import sharp from 'sharp'

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..')
const OUT = path.join(ROOT, 'public', 'ucp', '3d')
const SCENES = path.join(ROOT, 'scripts', 'ucp', 'blender', 'scenes.py')
const BLENDER = process.env.BLENDER || '/Applications/Blender.app/Contents/MacOS/Blender'
const SCRATCH = process.env.UCP_BLENDER_OUT || path.join(os.tmpdir(), 'ucp-blender')
const TEX = path.join(SCRATCH, 'tex')

// ⛔ THE SCREENS SHOW ENO'S LAYOUT, NEVER A SELLER'S LISTING (gate review, 2026-12-09): these renders are committed and
// published, and a listing's photos (faces, homes, plates) and words are the seller's, not eno's marketing. Every photo and
// video becomes a blank tinted slot and each listing's text a skeleton bar, before the shot is taken.
const SKELETON_CSS = `
  img:not([src*=".svg"]):not([src*="/icons"]):not([src*="categor"]), video, canvas { opacity: 0 !important; }
  *:has(> img:not([src*=".svg"]):not([src*="/icons"]):not([src*="categor"])), *:has(> video) { background-color: #dbe6f5 !important; }
  [data-card-root] * { color: transparent !important; }
  [data-card-root] :is(p, span, h2, h3, h4, div, a, b, strong):not(:has(*)):not(.sr-only) { background: #e3e8ef !important; border-radius: 4px !important; }
  [data-consent-auto] { display: none !important; }
`

// name → output widths, trimmed or kept on its fixed canvas (stacked layers and the plaza tiles must keep the canvas), opaque or not
const T = (widths, trim = true, opaque = false) => ({ widths, trim, opaque })
const JOBS = {
  'hero-front': T([1200, 2400], false), 'hero-back': T([1200, 2400], false), 'hero-phone': T([600, 1200], false),
  'pz-shop': T([320, 640], false), 'pz-shop-bubble': T([320, 640], false),
  'pz-cafe': T([320, 640], false), 'pz-moto': T([320, 640], false), 'pz-phone': T([320, 640], false), 'pz-lantern': T([320, 640], false),
  'pz-teach': T([320, 640], false), 'pz-home': T([320, 640], false), 'pz-van': T([320, 640], false), 'pz-rent': T([320, 640], false),
  // Pricing and API tiles keep their shared canvas (scenes.py TILE_TARGET): trimmed, each tile came out a different size.
  'price-pay': T([440, 880], false), 'price-steps': T([440, 880], false), 'price-yours': T([440, 880], false),
  'mission-shop': T([640, 1280]), 'mission-b1': T([200, 400]), 'mission-b2': T([200, 400]), 'mission-b3': T([200, 400]),
  'api-search': T([480, 960], false), 'api-listing': T([480, 960], false), 'api-contact': T([480, 960], false), 'api-offer': T([480, 960], false), 'api-sell': T([480, 960], false), 'api-webhook': T([480, 960], false),
  'buy-coffee': T([1040, 2080], false), 'buy-crafts': T([1040, 2080], false), 'buy-moto': T([1040, 2080], false),
  'buy-phones': T([1040, 2080], false), 'buy-home': T([1040, 2080], false), 'buy-fashion': T([1040, 2080], false),
}
const GROUPS = {
  hero: ['hero-front', 'hero-back', 'hero-phone'],
  plaza: Object.keys(JOBS).filter((k) => k.startsWith('pz-')),
  price: ['price-pay', 'price-steps', 'price-yours'],
  mission: ['mission-shop', 'mission-b1', 'mission-b2', 'mission-b3'],
  api: Object.keys(JOBS).filter((k) => k.startsWith('api-')),
  buy: Object.keys(JOBS).filter((k) => k.startsWith('buy-')),
}
GROUPS.all = Object.values(GROUPS).flat()

const args = process.argv.slice(2)
const flag = (k, d) => { const i = args.indexOf(k); return i >= 0 ? args[i + 1] : d }
const samples = Number(flag('--samples', 128))
const pct = Number(flag('--pct', 100))
const names = args.filter((a, i) => !a.startsWith('--') && !['--samples', '--pct'].includes(args[i - 1])).flatMap((a) => GROUPS[a] ?? [a])
const unknown = names.filter((n) => !JOBS[n])
if (!names.length || unknown.length) {
  console.error(`usage: blender-render.mjs <job|group>… [--samples N] [--pct P] [--capture]\nunknown: ${unknown.join(', ')}\njobs: ${Object.keys(JOBS).join(' ')}`)
  process.exit(2)
}

await mkdir(TEX, { recursive: true })
if (args.includes('--capture') || !existsSync(path.join(TEX, 'eno-desktop.png')) || !existsSync(path.join(TEX, 'eno-mobile.png'))) await capture()

// The labels (ROBUSTA, CHO THUÊ, eno, ₫) in eno's own face: Open Runde Bold, woff2 → TTF for Blender (fontTools), once.
const FONT = path.join(TEX, 'open-runde-bold.ttf')
if (!existsSync(FONT)) {
  const py = `from fontTools.ttLib import TTFont\nf = TTFont(${JSON.stringify(path.join(ROOT, 'src', 'fonts', 'open-runde-bold.woff2'))}); f.flavor = None; f.save(${JSON.stringify(FONT)})`
  const c = spawnSync('python3', ['-c', py], { encoding: 'utf8' })
  if (c.status !== 0) console.warn('⚠ Open Runde not converted (pip install fonttools brotli); labels fall back to Arial Bold')
}

const manifestPath = path.join(OUT, 'manifest.json')
const manifest = JSON.parse(await readFile(manifestPath, 'utf8'))
const failed = []
for (const name of names) {
  const job = JOBS[name]
  const png = path.join(SCRATCH, `${name}.png`)
  const t0 = Date.now()
  const reuse = args.includes('--reuse') && existsSync(png)
  const r = reuse ? { status: 0, stdout: '', stderr: '' } : spawnSync(BLENDER, ['-b', '--factory-startup', '-P', SCENES, '--', name, png, String(samples), String(pct)], {
    env: { ...process.env, UCP_TEX: TEX, UCP_FONT: FONT }, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  })
  if (r.status !== 0 || !existsSync(png) || /Traceback|Error:/.test(r.stdout + r.stderr)) {
    failed.push(name)
    console.error(`✗ ${name}\n${(r.stdout + r.stderr).split('\n').filter((l) => /Error|Traceback|line \d+/.test(l)).slice(-12).join('\n')}`)
    continue
  }
  if (pct !== 100) { console.log(`· ${name} preview ${png} (${((Date.now() - t0) / 1000).toFixed(0)} s)`); continue }
  // The shadow catcher leaves a faint alpha haze (a few /255) over the whole canvas: invisible alone, a grey box once nine tiles
  // stack. Alpha under 8/255 is cleared to 0, and the faint band above it (8–48) eases down to 0 with it: the soft shadow's long
  // tail read on the page as a grey cloud round each object (owner 12-09: "not a grey mess"); contact shadows sit above 48.
  const { data, info } = await sharp(png).ensureAlpha().raw().toBuffer({ resolveWithObject: true })
  for (let i = 3; i < data.length; i += 4) {
    const a = data[i]
    if (a < 8) data[i] = 0
    else if (a < 48) { const k = (a - 8) / 40; data[i] = Math.round(a * k * k * (3 - 2 * k)) }
  }
  // The catcher's soft shadow also runs off the canvas, and the cut showed on the page as a straight grey edge. Every picture
  // that floats on the page (not the hero layers, whose objects are cropped by the frame on purpose, nor the opaque stills)
  // fades its alpha to 0 over the outer 7% of the canvas, so a shadow ends softly wherever the canvas does.
  if (!job.opaque && !name.startsWith('hero')) {
    const { width: W, height: H } = info
    const band = Math.max(8, Math.round(0.07 * Math.min(W, H)))
    for (let y = 0; y < H; y++) for (let x = 0; x < W; x++) {
      const d = Math.min(x, W - 1 - x, y, H - 1 - y)
      if (d >= band) continue
      const k = d / band
      const i = (y * W + x) * 4 + 3
      data[i] = Math.round(data[i] * k * k * (3 - 2 * k))
    }
  }
  let img = sharp(await sharp(data, { raw: info }).png().toBuffer())
  if (job.trim) img = sharp(await img.trim({ threshold: 2 }).extend({ top: 10, bottom: 10, left: 10, right: 10, background: { r: 0, g: 0, b: 0, alpha: 0 } }).png().toBuffer())
  else img = sharp(await img.png().toBuffer())
  if (job.opaque) img = sharp(await img.flatten({ background: '#ffffff' }).png().toBuffer())
  const meta = await img.metadata()
  const kb = []
  for (const w of job.widths) {
    const one = img.clone().resize({ width: Math.min(w, meta.width), withoutEnlargement: true })
    const avif = path.join(OUT, `${name}-${w}.avif`)
    await one.clone().avif({ quality: 62, effort: 6 }).toFile(avif)
    await one.clone().webp({ quality: 80, alphaQuality: 90, effort: 6 }).toFile(path.join(OUT, `${name}-${w}.webp`))
    kb.push(`${w}: ${((await readFile(avif)).length / 1024).toFixed(0)} KB`)
  }
  manifest[name] = { w: meta.width, h: meta.height, widths: job.widths, ...(job.trim ? {} : { trim: false }) }
  const side = png.replace(/\.png$/, '.json')
  if (existsSync(side) && name === 'pz-shop') await copyFile(side, path.join(OUT, 'plaza.json'))
  console.log(`✓ ${name} ${meta.width}×${meta.height} · ${kb.join(' · ')} · ${((Date.now() - t0) / 1000).toFixed(0)} s`)
}
await writeFile(manifestPath, JSON.stringify(manifest, null, 1) + '\n')
if (failed.length) { console.error(`failed: ${failed.join(', ')}`); process.exitCode = 1 }

/** eno.vn as a visitor sees it, for the laptop (1440×900, the partner strip left out) and the phone (390×844 @2x). */
async function capture() {
  const { chromium } = await import('playwright')
  const b = await chromium.launch()
  try {
    const d = await b.newPage({ viewport: { width: 1440, height: 1000 }, locale: 'en-US' })
    await d.goto('https://eno.vn/', { waitUntil: 'networkidle', timeout: 60000 }).catch(() => {})
    await d.addStyleTag({ content: SKELETON_CSS })
    await d.waitForTimeout(3000)
    const raw = path.join(TEX, 'eno-desktop-raw.png')
    await d.screenshot({ path: raw })
    const top = await sharp(raw).extract({ left: 0, top: 0, width: 1440, height: 58 }).toBuffer()
    const rest = await sharp(raw).extract({ left: 0, top: 122, width: 1440, height: 842 }).toBuffer()
    await sharp({ create: { width: 1440, height: 900, channels: 3, background: '#ffffff' } }).composite([{ input: top, top: 0, left: 0 }, { input: rest, top: 58, left: 0 }]).png().toFile(path.join(TEX, 'eno-desktop.png'))
    const p = await b.newPage({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true, locale: 'en-US' })
    await p.goto('https://eno.vn/', { waitUntil: 'networkidle', timeout: 60000 }).catch(() => {})
    await p.addStyleTag({ content: SKELETON_CSS })
    await p.waitForTimeout(3500)
    await p.screenshot({ path: path.join(TEX, 'eno-mobile.png') })
  } finally {
    await b.close()
  }
}
