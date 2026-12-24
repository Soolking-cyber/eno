#!/usr/bin/env bun
// Draws the pages of a capture in Chromium, phone and desktop, from the SAVED HTML: no page is loaded from the site again.
//   bun scripts/baseline/shoot.mjs a [--only home] [--device phone] [--out dir] [--jobs 3]
// Files a page needs (CSS, scripts, fonts, pictures) are read once per build and kept in <private dir>/assets. A page is drawn again when its
// HTML, the masks, the clock or the browser has changed. Everything else is refused:
// /api, page prefetches, analytics, ads, beacons, map tiles, video. So the pictures show what the saved HTML carries, and
// anything the browser would fetch later stands as its placeholder.
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { chromium } from '@playwright/test'
import { args } from './args.mjs'
import { buildOf } from './extract.mjs'
import { isLive, PRIVATE_DIR, record, USER_AGENT } from './net.mjs'
import { variants } from './pages.mjs'
import { captureDir, hashOf, loadMasks, readCapture } from './seo-diff.mjs'

export const DEVICES = {
  phone: { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true },
  desktop: { viewport: { width: 1440, height: 900 } },
}
/** Raise this when a change here makes the same page come out as another picture. */
const DRAWING = 1
const TILE = 1500 // px of page per file: one very long picture loses its lower part in Chromium, and is slow to compare
const ASSET_MB = 25

const o = args({ only: '', device: '', out: '', jobs: '3' })
if (!o._[0]) throw new Error('usage: shoot.mjs <capture> [--only id] [--device phone|desktop] [--out dir] [--jobs 3]')
if (o.device && !DEVICES[o.device]) throw new Error(`no device "${o.device}"`)
if (!(Number(o.jobs) >= 1)) throw new Error('--jobs needs a number')
const dir = captureDir(o._[0])
const out = o.out || join(dir, 'shots')
mkdirSync(out, { recursive: true })

/** One picture size for every device: what is compared is the page, not the sharpness of its photos (the address is compared by seo-diff). */
const oneSize = (url) => {
  const u = new URL(url)
  if (u.pathname === '/_next/image' && Number(u.searchParams.get('w')) > 360) u.searchParams.set('w', '360')
  return u.href
}

const pending = new Map()
let line = Promise.resolve() // files are read from a site one at a time, however many pages are being drawn
async function asset(url, accept, store) {
  const id = createHash('sha256').update(url).digest('hex').slice(0, 32)
  const file = join(store, id)
  if (!existsSync(`${file}.json`)) {
    if (!pending.has(id)) pending.set(id, (line = line.catch(() => {}).then(async () => {
      record({ kind: 'asset', live: isLive(url), url })
      const r = await fetch(url, { headers: { 'user-agent': USER_AGENT, accept: accept || '*/*' }, signal: AbortSignal.timeout(60_000) })
      const body = Buffer.from(await r.arrayBuffer())
      if (body.length > ASSET_MB * 1048576) throw new Error('too large')
      if (!r.ok) throw new Error(`status ${r.status}`) // reported as lost, and asked for again next time
      writeFileSync(file, body)
      writeFileSync(`${file}.json`, JSON.stringify({ url, status: r.status, type: r.headers.get('content-type') ?? '' }))
    })).finally(() => pending.delete(id)))
    await pending.get(id)
  }
  const m = JSON.parse(readFileSync(`${file}.json`, 'utf8'))
  return { status: m.status, headers: { 'content-type': m.type, 'access-control-allow-origin': '*' }, body: readFileSync(file) }
}

/** Only files, only GET, only the site's own hosts. */
function wanted(req, origin) {
  const u = new URL(req.url())
  // An icon drawn with <use href="/icons/…svg#name"> is "other" to Chromium.
  const file = ['stylesheet', 'script', 'image', 'font', 'manifest'].includes(req.resourceType()) || (req.resourceType() === 'other' && u.pathname.endsWith('.svg'))
  if (req.method() !== 'GET' || !file) return false
  if (u.origin !== origin && u.hostname !== 'sb.eno.vn') return false
  return !/^\/(api|cdn-cgi)(\/|$)/.test(u.pathname) && !u.searchParams.has('_rsc')
}

const browser = await chromium.launch({ args: ['--font-render-hinting=none', '--disable-lcd-text', '--force-color-profile=srgb', '--disable-gpu', '--disable-gpu-compositing', '--disable-checker-imaging'] })
const masks = loadMasks()
const CLOCK = process.env.BASELINE_CLOCK || '2026-12-24T21:30:00Z'
const setup = hashOf(JSON.stringify([DRAWING, CLOCK, masks, browser.version()]))
let failed = 0
const queue = variants({ only: o.only ? o.only.split(',') : null }).filter((x) => x.shots)
  .flatMap((v) => Object.keys(DEVICES).filter((d) => !o.device || o.device === d).map((device) => ({ v, device, name: `${v.key}.${device}` })))

async function draw({ v, device, name }) {
  const cap = readCapture(dir, v.key)
  if (!cap) { console.error(`${v.key}  not captured`); failed++; return }
  const shape = DEVICES[device]
  const drawn = hashOf(cap.html)
  const done = existsSync(join(out, `${name}.json`)) && JSON.parse(readFileSync(join(out, `${name}.json`), 'utf8'))
  if (done && done.html === drawn && done.setup === setup) return
  // eno.vn is spared a second reading of one build's files. Any other server is asked for its own files after every run of capture.mjs, so one that
  // lacks its CSS cannot be drawn with another's.
  const store = join(PRIVATE_DIR, 'assets', isLive(cap.meta.base) && buildOf(cap.html) ? `eno.vn-${buildOf(cap.html)}` : `capture-${hashOf(`${dir} ${cap.meta.run}`)}`)
  mkdirSync(store, { recursive: true })
  const origin = new URL(cap.meta.url).origin
  const context = await browser.newContext({ ...shape, deviceScaleFactor: 1, userAgent: USER_AGENT, locale: v.lang, timezoneId: 'Asia/Ho_Chi_Minh', colorScheme: 'light', reducedMotion: 'reduce', serviceWorkers: 'block' })
  try {
    const at = new Date(CLOCK)
    const cookie = (name, value) => ({ name, value, url: origin })
    // Consent refused, so its card does not cover the page and no tag would start.
    await context.addCookies([cookie('lang', v.lang), cookie('eno-consent-v2', `v2.000.${at / 1000 - 3600}.eno-baseline`)])
    const page = await context.newPage()
    // The page's clock stands still and is moved by hand, so its timers (2 to 5 seconds, several of them) fire at the same point in every
    // run however busy this machine is, and "3 hours ago" is counted from the same moment.
    await page.clock.install({ time: at })
    await page.clock.pauseAt(at.getTime() + 1000)
    const errors = [], lost = []
    page.on('pageerror', (e) => errors.push(String(e.message).slice(0, 200)))
    await page.route('**/*', async (route) => {
      const req = route.request()
      if (req.isNavigationRequest() && req.frame() === page.mainFrame()) {
        if (req.url() !== cap.meta.url) return route.abort()
        const { 'content-encoding': _e, 'content-length': _l, 'transfer-encoding': _t, 'content-security-policy-report-only': _r, 'speculation-rules': _s, ...headers } = cap.meta.headers
        return route.fulfill({ status: cap.meta.status, headers, body: cap.html })
      }
      // A refused fetch is left unanswered: a page that is told "failed" tries again and gives up at its own pace, so its
      // placeholders would be there in one picture and gone in the next.
      if (['fetch', 'xhr', 'eventsource'].includes(req.resourceType())) return
      if (!wanted(req, origin)) return route.abort()
      try { await route.fulfill(await asset(oneSize(req.url()), req.headers().accept, store)) } catch (e) { lost.push(`${req.url()} ${e.message}`); await route.abort().catch(() => {}) }
    })
    await page.goto(cap.meta.url, { waitUntil: 'load', timeout: 120_000 })
    await page.addStyleTag({ content: '*{will-change:auto!important}*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important;scroll-behavior:auto!important}' })
    // Pictures and shelves start as they come near the screen: walk the page once, then let its timers run out.
    const settle = async (ms) => { await page.clock.runFor(ms); await page.waitForTimeout(80) }
    const tall = () => page.evaluate(() => document.documentElement.scrollHeight)
    await settle(2000)
    for (let y = 0; y < Math.min(await tall(), 60000); y += shape.viewport.height * 0.8) {
      await page.evaluate((to) => scrollTo(0, to), y)
      await settle(200)
    }
    // The event is sent by hand too, or a busy browser delivers it late and a "back to top" button is still there.
    await page.evaluate(() => { scrollTo(0, 0); dispatchEvent(new Event('scroll')) })
    for (let n = 0; n < 5; n++) await settle(4000)
    // A busy machine can walk past a photo before Chromium starts loading it, which leaves its blurred stand-in. Every photo that has a place
    // on the page is asked for again and must be there; slides waiting beside a gallery are left alone.
    const missing = () => page.evaluate(async () => {
      const mine = [...document.images].filter((i) => { const r = i.getBoundingClientRect(); return r.width > 0 && r.height > 0 && r.right > 0 && r.left < innerWidth })
      for (const i of mine) { i.loading = 'eager'; i.decoding = 'sync' }
      await Promise.all(mine.filter((i) => i.complete && i.naturalWidth).map((i) => i.decode().catch(() => {})))
      return mine.filter((i) => !i.complete).length + (document.fonts.status === 'loaded' ? 0 : 1)
    })
    for (let tries = 0; await missing(); tries++) {
      if (tries > 300) throw new Error('pictures or fonts still loading after 30 s')
      await page.waitForTimeout(100)
    }
    // A transform that moves nothing (translateZ(0)) only asks for a layer of its own, and Chromium draws such a layer coarse when it is short
    // of time: photos came out blurred in one picture and sharp in the next. Without the layer they are always sharp.
    await page.evaluate(() => {
      for (const el of document.querySelectorAll('*')) {
        const t = getComputedStyle(el).transform
        if (t !== 'none' && new DOMMatrix(t).isIdentity) el.style.setProperty('transform', 'none', 'important')
      }
    })
    await settle(500)
    const height = await tall()
    // Masked areas are painted flat, and their share of the page is written down: a masked area proves nothing.
    const masked = await page.evaluate((list) => list.map(({ selector, name }) => {
      let px = 0
      for (const el of document.querySelectorAll(selector)) {
        const r = el.getBoundingClientRect()
        px += r.width * r.height
        el.style.setProperty('visibility', 'hidden', 'important')
      }
      return { name, px }
    }), masks.filter((m) => !m.pages || m.pages.includes(v.id)))
    const width = shape.viewport.width
    // The last tile reaches back up to full height: Chromium draws a thin strip of page coarser than a tall one.
    const tiles = [], tops = []
    for (let n = 0; n * TILE < height; n++) {
      const y = Math.max(0, Math.min(n * TILE, height - TILE))
      const file = `${name}.${n}.png`
      const take = () => page.screenshot({ fullPage: true, clip: { x: 0, y, width, height: Math.min(TILE, height - y) }, animations: 'disabled' })
      // Chromium may draw a photo coarse first and sharp a moment later: a picture counts once it comes out twice the same.
      let shot = await take()
      for (let tries = 0; ; tries++) {
        const again = await take()
        if (again.equals(shot)) break
        if (tries === 8) throw new Error('the picture never settles')
        shot = again
        await page.waitForTimeout(150)
      }
      writeFileSync(join(out, file), shot)
      tiles.push(file)
      tops.push(y)
    }
    const broken = (await page.evaluate(() => [...document.images].filter((i) => i.complete && !i.naturalWidth && i.currentSrc).map((i) => i.currentSrc))).filter((src) => new URL(src).origin === origin) // map tiles are refused on purpose
    writeFileSync(join(out, `${name}.json`), JSON.stringify({ name, html: drawn, setup, capture: dir, width, height, tiles, tops, masked: masked.map((m) => ({ ...m, share: m.px / (width * height) })), fonts: await page.evaluate(() => [...document.fonts].filter((f) => f.status === 'loaded').length), errors, lost, broken }, null, 1))
    console.log(`${name}  ${width}x${height}${lost.length ? `  lost ${lost.length}` : ''}${broken.length ? `  broken pictures ${broken.length}` : ''}${errors.length ? `  page errors ${errors.length}` : ''}`)
  } catch (e) {
    failed++
    console.error(`${name}  FAILED  ${String(e.message).split('\n')[0]}`)
  } finally {
    await context.close()
  }
}
// Side by side is safe here: the pages come from disk.
await Promise.all(Array.from({ length: Number(o.jobs) }, async () => { while (queue.length) await draw(queue.shift()) }))
await browser.close()
if (failed) process.exit(1)
